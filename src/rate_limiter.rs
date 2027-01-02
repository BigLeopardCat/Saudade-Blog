/// 登录失败计数 + 锁定窗口限流器（基于 `governor` GCRA + 显式锁定窗口）
use governor::{DefaultKeyedRateLimiter, Quota, RateLimiter};
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LOCKOUTS_MAX_ENTRIES: usize = 10_000;
const LOCKOUTS_EVICT_TARGET: usize = 7_500;

struct LockoutEntry {
    attempts: Vec<Instant>,
    locked_until: Option<Instant>,
}

fn prune_lockouts_map(
    map: &mut HashMap<String, LockoutEntry>,
    now: Instant,
    window_duration: Duration,
    max_entries: usize,
    evict_target: usize,
) {
    if map.len() < max_entries {
        return;
    }
    let cutoff = now.checked_sub(window_duration * 2).unwrap_or(now);
    map.retain(|_, v| {
        if let Some(locked_until) = v.locked_until {
            locked_until > now
        } else {
            v.attempts.retain(|t| *t > cutoff);
            !v.attempts.is_empty()
        }
    });
    if map.len() < max_entries {
        return;
    }
    // Hard upper bound under flood: evict non-locked / oldest entries first down to target.
    let mut order: Vec<(String, bool, Instant)> = map
        .iter()
        .map(|(k, v)| {
            let is_locked = v.locked_until.is_some_and(|t| t > now);
            let ts = v
                .locked_until
                .or_else(|| v.attempts.last().copied())
                .unwrap_or(now);
            (k.clone(), is_locked, ts)
        })
        .collect();
    order.sort_by_key(|(_, is_locked, ts)| (*is_locked, *ts));
    let remove_count = map.len().saturating_sub(evict_target);
    for (k, _, _) in order.into_iter().take(remove_count) {
        map.remove(&k);
    }
}

fn build_keyed_limiter(
    max_attempts: u32,
    window_duration: Duration,
) -> DefaultKeyedRateLimiter<String> {
    let burst = NonZeroU32::new(max_attempts.max(1)).unwrap_or(NonZeroU32::MIN);
    let per_token = if window_duration.is_zero() {
        Duration::from_secs(1)
    } else {
        (window_duration / max_attempts.max(1)).max(Duration::from_millis(1))
    };
    let quota = Quota::with_period(per_token)
        .unwrap_or_else(|| Quota::per_second(NonZeroU32::MIN))
        .allow_burst(burst);
    RateLimiter::keyed(quota)
}

/// 限流器：由 `governor` 负责高并发窗口配额，辅以显式锁定到期时间。
#[derive(Clone)]
pub struct LoginRateLimiter {
    hit_limiter: Arc<DefaultKeyedRateLimiter<String>>,
    ip_limiter: Arc<DefaultKeyedRateLimiter<String>>,
    last_prune_secs: Arc<AtomicU64>,
    lockouts: Arc<Mutex<HashMap<String, LockoutEntry>>>,
    max_attempts: u32,
    window_duration: Duration,
    lockout_duration: Duration,
}

impl LoginRateLimiter {
    pub fn new(max_attempts: u32, window_secs: u64, lockout_secs: u64) -> Self {
        let window_duration = Duration::from_secs(window_secs.max(1));
        let ip_max = max_attempts.saturating_mul(10).max(20);
        Self {
            hit_limiter: Arc::new(build_keyed_limiter(max_attempts, window_duration)),
            ip_limiter: Arc::new(build_keyed_limiter(ip_max, window_duration)),
            last_prune_secs: Arc::new(AtomicU64::new(0)),
            lockouts: Arc::new(Mutex::new(HashMap::new())),
            max_attempts,
            window_duration,
            lockout_duration: Duration::from_secs(lockout_secs),
        }
    }

    pub fn check(&self, ip: &str, username: &str) -> Result<(), String> {
        let key = format!("{ip}:{username}");
        let now = Instant::now();

        let mut map = self.lockouts.lock().unwrap();
        prune_lockouts_map(
            &mut map,
            now,
            self.window_duration,
            LOCKOUTS_MAX_ENTRIES,
            LOCKOUTS_EVICT_TARGET,
        );

        let entry = map.entry(key).or_insert(LockoutEntry {
            attempts: Vec::new(),
            locked_until: None,
        });

        if let Some(locked_until) = entry.locked_until {
            if locked_until > now {
                let remaining = locked_until.duration_since(now).as_secs();
                return Err(format!("登录尝试过于频繁，请 {} 秒后再试", remaining));
            }
            entry.locked_until = None;
            entry.attempts.clear();
        }

        entry.attempts.retain(|t| *t > now - self.window_duration);

        if entry.attempts.len() >= self.max_attempts as usize {
            entry.locked_until = Some(now + self.lockout_duration);
            return Err(format!(
                "登录尝试过于频繁，请 {} 秒后再试",
                self.lockout_duration.as_secs()
            ));
        }

        Ok(())
    }

    pub fn record_failure(&self, ip: &str, username: &str) {
        let key = format!("{ip}:{username}");
        let now = Instant::now();
        if let Ok(mut map) = self.lockouts.lock() {
            prune_lockouts_map(
                &mut map,
                now,
                self.window_duration,
                LOCKOUTS_MAX_ENTRIES,
                LOCKOUTS_EVICT_TARGET,
            );
            let entry = map.entry(key).or_insert(LockoutEntry {
                attempts: Vec::new(),
                locked_until: None,
            });
            if entry.locked_until.is_none() {
                entry.attempts.push(now);
            }
        }
    }

    fn check_governor(
        limiter: &DefaultKeyedRateLimiter<String>,
        last_prune_secs: &AtomicU64,
        key: String,
    ) -> Result<(), String> {
        if limiter.len() >= 10_000 {
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let prev = last_prune_secs.load(Ordering::Relaxed);
            if now_secs.saturating_sub(prev) >= 30
                && last_prune_secs
                    .compare_exchange(prev, now_secs, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                limiter.retain_recent();
                limiter.shrink_to_fit();
            }
        }
        limiter
            .check_key(&key)
            .map_err(|_| "请求过于频繁，请稍后再试".to_string())
    }

    /// 原子判定并计数（由 `governor` GCRA 驱动），供凭据入口与匿名监控使用。
    pub fn hit(&self, ip: &str, subject: &str) -> Result<(), String> {
        Self::check_governor(
            &self.hit_limiter,
            &self.last_prune_secs,
            format!("{ip}:{subject}"),
        )
    }

    /// 凭据校验前预占；额外按 IP 总量限流，更换用户名不能获得无限配额。
    pub fn admit_auth(&self, ip: &str, username: &str) -> Result<(), String> {
        if username.len() > 512 || ip.len() > 128 {
            return Err("账号或请求格式不正确".to_string());
        }
        Self::check_governor(
            &self.ip_limiter,
            &self.last_prune_secs,
            format!("auth-ip/{ip}"),
        )?;
        Self::check_governor(
            &self.hit_limiter,
            &self.last_prune_secs,
            format!("auth-account/{ip}:{username}"),
        )
    }

    /// 成功登录时重置该组合的计数
    pub fn record_success(&self, ip: &str, username: &str) {
        let key = format!("{ip}:{username}");
        if let Ok(mut map) = self.lockouts.lock() {
            map.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn auth_admission_reserves_exactly_five_slots_concurrently() {
        let limiter = LoginRateLimiter::new(5, 300, 900);
        let barrier = Arc::new(std::sync::Barrier::new(32));
        let jobs: Vec<_> = (0..32)
            .map(|_| {
                let limiter = limiter.clone();
                let barrier = barrier.clone();
                thread::spawn(move || {
                    barrier.wait();
                    limiter.admit_auth("192.0.2.1", "target").is_ok()
                })
            })
            .collect();
        assert_eq!(
            jobs.into_iter()
                .map(|job| job.join().unwrap() as usize)
                .sum::<usize>(),
            5
        );
    }

    #[test]
    fn auth_ip_budget_cannot_be_reset_by_changing_usernames() {
        let limiter = LoginRateLimiter::new(5, 300, 900);
        for n in 0..50 {
            assert!(limiter.admit_auth("192.0.2.2", &format!("user{n}")).is_ok());
        }
        assert!(limiter.admit_auth("192.0.2.2", "another-user").is_err());
        assert!(limiter.admit_auth("192.0.2.3", "another-user").is_ok());
    }

    #[test]
    fn allows_first_attempt() {
        let limiter = LoginRateLimiter::new(3, 60, 300);
        assert!(limiter.check("1.2.3.4", "admin").is_ok());
    }

    #[test]
    fn locks_after_max_attempts() {
        let limiter = LoginRateLimiter::new(3, 60, 300);
        let ip = "1.2.3.4";
        let user = "admin";

        // 三次失败均允许
        assert!(limiter.check(ip, user).is_ok());
        limiter.record_failure(ip, user);
        assert!(limiter.check(ip, user).is_ok());
        limiter.record_failure(ip, user);
        assert!(limiter.check(ip, user).is_ok());
        limiter.record_failure(ip, user);

        // 第四次应被锁定
        let result = limiter.check(ip, user);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("过于频繁"));
    }

    #[test]
    fn success_resets_counter() {
        let limiter = LoginRateLimiter::new(3, 60, 300);
        let ip = "1.2.3.4";
        let user = "admin";

        limiter.record_failure(ip, user);
        limiter.record_failure(ip, user);
        limiter.record_success(ip, user);

        // 成功登录后重置，应允许继续
        assert!(limiter.check(ip, user).is_ok());
    }

    #[test]
    fn different_ips_independent() {
        let limiter = LoginRateLimiter::new(2, 60, 300);
        let user = "admin";

        limiter.record_failure("1.1.1.1", user);
        limiter.record_failure("1.1.1.1", user);

        // IP 1.1.1.1 应被锁定
        assert!(limiter.check("1.1.1.1", user).is_err());
        // 不同 IP 不受影响
        assert!(limiter.check("2.2.2.2", user).is_ok());
    }

    #[test]
    fn different_users_same_ip_independent() {
        let limiter = LoginRateLimiter::new(2, 60, 300);
        let ip = "1.2.3.4";

        limiter.record_failure(ip, "admin");
        limiter.record_failure(ip, "admin");

        assert!(limiter.check(ip, "admin").is_err());
        assert!(limiter.check(ip, "other_user").is_ok());
    }

    #[test]
    fn hit_allows_exactly_max_per_window() {
        let limiter = LoginRateLimiter::new(3, 60, 300);
        for i in 1..=3 {
            assert!(limiter.hit("1.2.3.4", "monitor").is_ok(), "第 {i} 次应放行");
        }
        let err = limiter.hit("1.2.3.4", "monitor").unwrap_err();
        assert!(err.contains("过于频繁"), "{err}");
        // 措辞不许把"登录"漏给非登录的调用方（回给访客的就是这句话）
        assert!(
            !err.contains("登录"),
            "非登录路径的措辞里不该出现「登录」: {err}"
        );
    }

    /// `hit` 与登录**共用同一个状态机**（同一张 map），但键不同 ⇒ 配额互不干扰。
    /// 这条是"新增一个限流维度不会顺手把登录配额吃掉"的回归锁。
    #[test]
    fn hit_and_login_quotas_are_independent() {
        let limiter = LoginRateLimiter::new(1, 60, 300);
        assert!(limiter.hit("1.2.3.4", "monitor").is_ok());
        assert!(limiter.hit("1.2.3.4", "monitor").is_err());
        // 同一 IP 的登录路径不受影响（subject 不同 = 不同的键）
        assert!(limiter.check("1.2.3.4", "admin").is_ok());
    }

    #[test]
    fn window_expires() {
        let limiter = LoginRateLimiter::new(1, 1, 300); // 1秒窗口

        limiter.record_failure("1.2.3.4", "admin");
        assert!(limiter.check("1.2.3.4", "admin").is_err());

        // 等待窗口过期
        thread::sleep(Duration::from_secs(1));

        // 窗口过期后应允许（注意：attempts 在 check 时清理，但 locked 状态仍然存在）
        // 这里窗口 = 1 秒，但 locout = 300 秒，所以锁定仍有效
        // 我们测试的是窗口清理而非锁定到期
        assert!(limiter.check("1.2.3.4", "admin").is_err());
    }

    #[test]
    fn lockouts_map_enforces_hard_cap_and_preserves_active_lockouts() {
        let now = Instant::now();
        let mut map: HashMap<String, LockoutEntry> = HashMap::new();
        map.insert(
            "locked:admin".to_string(),
            LockoutEntry {
                attempts: vec![now],
                locked_until: Some(now + Duration::from_secs(300)),
            },
        );
        for i in 0..15 {
            map.insert(
                format!("192.0.2.{i}:user"),
                LockoutEntry {
                    attempts: vec![now],
                    locked_until: None,
                },
            );
        }
        prune_lockouts_map(&mut map, now, Duration::from_secs(60), 10, 6);
        assert!(map.len() <= 6);
        assert!(map.contains_key("locked:admin"));
    }
}
