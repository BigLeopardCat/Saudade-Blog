//! Server-authoritative fishing mini-game API (anti-cheat, append-only ledger, daily bait, and cached leaderboard).

use axum::{
    Json,
    body::Bytes,
    extract::{ConnectInfo, Extension, OriginalUri, Query, State},
    http::{HeaderMap, Method, StatusCode},
    response::Response,
};
use governor::{DefaultKeyedRateLimiter, Quota, RateLimiter};
use sea_orm::{ConnectionTrait, DatabaseBackend, FromQueryResult, Statement, TransactionTrait};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    net::SocketAddr,
    num::NonZeroU32,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use crate::routes::{AppState, auth::client_ip_from_connect};

use super::{
    auth::require_user,
    envelope,
    idempotency::{IdempotencyContext, hash_payload, parse_key, run_idempotent},
    rag_webhook,
};

const FISH_IDS: &[&str] = &["sardine", "mackerel", "salmon", "koi", "golden_tuna"];
const TRASH_IDS: &[&str] = &["boot", "can", "sign_404"];
const CRAB_ID: &str = "crab";
const EMPTY_ID: &str = "empty";
const DIRECTIONS: &[&str] = &["up", "down", "left", "right"];

const DAILY_BAIT_REFRESH: i32 = 20;
const MAX_BAIT_CAP: i32 = 25;
const MAX_DAILY_CATCHES: i32 = 200;
const MAX_PENDING_CASTS: usize = 4096;
const CAST_TTL_SECS: u64 = 30;
const MIN_REEL_EARLY_GRACE_MS: u64 = 250;
const MAX_REEL_LATE_GRACE_MS: u64 = 2400;
const LEADERBOARD_CACHE_TTL_SECS: u64 = 10;

/// Weighted catch table matching frontend catalog (base total = 100).
/// Crab base weight (5) is tuned slightly above legendary golden_tuna (4).
const CATCH_WEIGHTS: &[(&str, u32)] = &[
    ("sardine", 24),
    ("mackerel", 19),
    ("salmon", 14),
    ("koi", 9),
    ("golden_tuna", 4),
    ("crab", 5),
    ("empty", 12),
    ("boot", 5),
    ("can", 5),
    ("sign_404", 3),
];

/// Window duration (ms) derived strictly from ring count (reduced by 2s for higher tension),
/// so timing never leaks catch rarity.
fn ring_window_ms(ring_count: usize) -> u64 {
    match ring_count {
        ..=3 => 5000,
        4 => 6400,
        _ => 7800,
    }
}

/// Anti-spoiling ring count roller:
/// - High-value catches (epic/legendary) are guaranteed 5-ring difficulty;
/// - Normal / trash / empty catches randomize across 3–5 rings so ring count never spoils rarity.
fn roll_ring_count(catch_id: &str) -> usize {
    let r = rand_below(100);
    match catch_id {
        "golden_tuna" | "koi" => 5,
        "crab" => {
            if r < 45 {
                4
            } else {
                5
            }
        }
        "salmon" => {
            if r < 55 {
                4
            } else {
                5
            }
        }
        "mackerel" => {
            if r < 30 {
                3
            } else if r < 75 {
                4
            } else {
                5
            }
        }
        _ => {
            if r < 45 {
                3
            } else if r < 80 {
                4
            } else {
                5
            }
        }
    }
}

#[derive(Debug, Clone)]
struct PendingCast {
    cast_id: String,
    issued_at: Instant,
    wait_ms: u64,
    qte_window_ms: u64,
    sequence: Vec<String>,
    catch_id: String,
    outcome: String,
    crab_drop_roll: usize,
}

fn pending_casts() -> &'static Mutex<HashMap<i32, PendingCast>> {
    static STORE: OnceLock<Mutex<HashMap<i32, PendingCast>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cast_limiter() -> &'static DefaultKeyedRateLimiter<i32> {
    static LIMITER: OnceLock<DefaultKeyedRateLimiter<i32>> = OnceLock::new();
    LIMITER.get_or_init(|| {
        let quota = Quota::with_period(Duration::from_secs(2))
            .expect("valid period")
            .allow_burst(NonZeroU32::new(6).expect("non-zero burst"));
        RateLimiter::keyed(quota)
    })
}

fn reel_limiter() -> &'static DefaultKeyedRateLimiter<i32> {
    static LIMITER: OnceLock<DefaultKeyedRateLimiter<i32>> = OnceLock::new();
    LIMITER.get_or_init(|| {
        let quota = Quota::with_period(Duration::from_secs(2))
            .expect("valid period")
            .allow_burst(NonZeroU32::new(8).expect("non-zero burst"));
        RateLimiter::keyed(quota)
    })
}

fn leaderboard_ip_limiter() -> &'static DefaultKeyedRateLimiter<String> {
    static LIMITER: OnceLock<DefaultKeyedRateLimiter<String>> = OnceLock::new();
    LIMITER.get_or_init(|| {
        let quota = Quota::with_period(Duration::from_secs(2))
            .expect("valid period")
            .allow_burst(NonZeroU32::new(20).expect("non-zero burst"));
        RateLimiter::keyed(quota)
    })
}

#[derive(Debug, Clone)]
struct CachedLeaderboard {
    expires_at: Instant,
    payload: LeaderboardResponse,
}

fn leaderboard_cache() -> &'static Mutex<HashMap<(String, i64), CachedLeaderboard>> {
    static CACHE: OnceLock<Mutex<HashMap<(String, i64), CachedLeaderboard>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_fish_id(id: &str) -> bool {
    FISH_IDS.contains(&id)
}

fn is_trash_id(id: &str) -> bool {
    TRASH_IDS.contains(&id)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FishingStatsDto {
    pub inventory_total: i32,
    pub stolen_total: i32,
    pub lifetime_stolen: i32,
    pub crab_pinches: i32,
    pub trash_total: i32,
    pub inventory_counts: BTreeMap<String, i32>,
    pub stolen_counts: BTreeMap<String, i32>,
    pub discovered_ids: Vec<String>,
    pub last_catch_id: Option<String>,
    pub daily_catches: i32,
    pub daily_limit: i32,
    pub bait_count: i32,
    pub bait_cap: i32,
    pub daily_bait_refresh: i32,
}

impl Default for FishingStatsDto {
    fn default() -> Self {
        Self {
            inventory_total: 0,
            stolen_total: 0,
            lifetime_stolen: 0,
            crab_pinches: 0,
            trash_total: 0,
            inventory_counts: BTreeMap::new(),
            stolen_counts: BTreeMap::new(),
            discovered_ids: Vec::new(),
            last_catch_id: None,
            daily_catches: 0,
            daily_limit: MAX_DAILY_CATCHES,
            bait_count: DAILY_BAIT_REFRESH,
            bait_cap: MAX_BAIT_CAP,
            daily_bait_refresh: DAILY_BAIT_REFRESH,
        }
    }
}

#[derive(Debug, FromQueryResult)]
struct StatsRow {
    inventory_total: i32,
    stolen_total: i32,
    lifetime_stolen: i32,
    crab_pinches: i32,
    trash_total: i32,
    inventory_counts: JsonValue,
    stolen_counts: JsonValue,
    discovered_ids: JsonValue,
    last_catch_id: Option<String>,
    daily_catches: i32,
    is_today: bool,
    bait_count: i32,
    bait_refreshed_today: bool,
}

fn parse_counts_map(val: &JsonValue) -> BTreeMap<String, i32> {
    let mut out = BTreeMap::new();
    if let Some(obj) = val.as_object() {
        for (k, v) in obj {
            if is_fish_id(k)
                && let Some(n) = v.as_i64()
                && n > 0
            {
                out.insert(k.clone(), n.min(i32::MAX as i64) as i32);
            }
        }
    }
    out
}

fn parse_discovered(val: &JsonValue) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(id) = item.as_str()
                && (is_fish_id(id) || is_trash_id(id) || id == CRAB_ID)
            {
                out.insert(id.to_owned());
            }
        }
    }
    out
}

/// Apply daily bait refresh (+20, capped at 25) whenever a new calendar day starts,
/// while preserving any over-cap balance granted for testing or events.
fn compute_refreshed_bait(current_bait: i32, refreshed_today: bool) -> (i32, i32) {
    let non_neg = current_bait.max(0);
    if refreshed_today || non_neg >= MAX_BAIT_CAP {
        return (non_neg, 0);
    }
    let next = (non_neg + DAILY_BAIT_REFRESH).min(MAX_BAIT_CAP);
    (next, next - non_neg)
}

impl From<StatsRow> for FishingStatsDto {
    fn from(r: StatsRow) -> Self {
        let (bait_count, _) = compute_refreshed_bait(r.bait_count, r.bait_refreshed_today);
        Self {
            inventory_total: r.inventory_total.max(0),
            stolen_total: r.stolen_total.max(0),
            lifetime_stolen: r.lifetime_stolen.max(0),
            crab_pinches: r.crab_pinches.max(0),
            trash_total: r.trash_total.max(0),
            inventory_counts: parse_counts_map(&r.inventory_counts),
            stolen_counts: parse_counts_map(&r.stolen_counts),
            discovered_ids: parse_discovered(&r.discovered_ids).into_iter().collect(),
            last_catch_id: r.last_catch_id,
            daily_catches: if r.is_today {
                r.daily_catches.max(0)
            } else {
                0
            },
            daily_limit: MAX_DAILY_CATCHES,
            bait_count,
            bait_cap: MAX_BAIT_CAP,
            daily_bait_refresh: DAILY_BAIT_REFRESH,
        }
    }
}

/// Unbiased OS-CSPRNG integer in `0..upper_exclusive` backed by `uuid::Uuid::new_v4`.
fn rand_below(upper_exclusive: u64) -> u64 {
    debug_assert!(upper_exclusive > 0);
    let b = uuid::Uuid::new_v4();
    let sample = u64::from_le_bytes(b.as_bytes()[0..8].try_into().expect("8 bytes"));
    ((u128::from(sample) * u128::from(upper_exclusive)) >> 64) as u64
}

fn crab_bonus_weight(stolen_total: i32) -> u32 {
    if stolen_total >= 12 {
        2
    } else if stolen_total >= 4 {
        1
    } else {
        0
    }
}

fn roll_pending_cast(stolen_total: i32) -> PendingCast {
    let crab_bonus = crab_bonus_weight(stolen_total);
    let total_weight: u32 = CATCH_WEIGHTS
        .iter()
        .map(|(id, w)| if *id == CRAB_ID { *w + crab_bonus } else { *w })
        .sum();
    let mut cursor = rand_below(u64::from(total_weight)) as u32;
    let mut catch_id = CATCH_WEIGHTS[0].0;
    for &(id, base_w) in CATCH_WEIGHTS {
        let w = if id == CRAB_ID {
            base_w + crab_bonus
        } else {
            base_w
        };
        if cursor < w {
            catch_id = id;
            break;
        }
        cursor -= w;
    }
    let seq_len = roll_ring_count(catch_id);
    let qte_window_ms = ring_window_ms(seq_len);
    let sequence: Vec<String> = (0..seq_len)
        .map(|_| DIRECTIONS[rand_below(DIRECTIONS.len() as u64) as usize].to_owned())
        .collect();
    let wait_ms = 1800 + rand_below(5401);

    let (outcome, crab_drop_roll) = if catch_id == EMPTY_ID {
        ("empty".to_owned(), 0)
    } else if catch_id == CRAB_ID {
        ("crab_revenge".to_owned(), rand_below(4) as usize)
    } else if is_trash_id(catch_id) {
        ("trash".to_owned(), 0)
    } else if rand_below(100) < 10 {
        ("escaped_to_user".to_owned(), 0)
    } else {
        ("stolen".to_owned(), 0)
    };

    PendingCast {
        cast_id: uuid::Uuid::new_v4().to_string(),
        issued_at: Instant::now(),
        wait_ms,
        qte_window_ms,
        sequence,
        catch_id: catch_id.to_owned(),
        outcome,
        crab_drop_roll,
    }
}

struct SettlementDeltas {
    recovered: Vec<String>,
    inventory_delta: BTreeMap<String, i32>,
    stolen_delta: BTreeMap<String, i32>,
    ledger_event: &'static str,
}

/// Apply server-rolled outcome to user stats and return exact deltas for the append-only ledger.
fn apply_server_outcome(stats: &mut FishingStatsDto, cast: &PendingCast) -> SettlementDeltas {
    let cid = cast.catch_id.as_str();
    let mut discovered: BTreeSet<String> = stats.discovered_ids.iter().cloned().collect();
    let mut recovered: Vec<String> = Vec::new();
    let mut inventory_delta: BTreeMap<String, i32> = BTreeMap::new();
    let mut stolen_delta: BTreeMap<String, i32> = BTreeMap::new();

    let ledger_event = match cast.outcome.as_str() {
        "stolen" => {
            *stats.stolen_counts.entry(cid.to_owned()).or_insert(0) += 1;
            *stolen_delta.entry(cid.to_owned()).or_insert(0) += 1;
            stats.stolen_total = stats.stolen_counts.values().copied().sum();
            stats.lifetime_stolen = stats.lifetime_stolen.saturating_add(1);
            discovered.insert(cid.to_owned());
            "catch_stolen"
        }
        "escaped_to_user" => {
            *stats.inventory_counts.entry(cid.to_owned()).or_insert(0) += 1;
            *inventory_delta.entry(cid.to_owned()).or_insert(0) += 1;
            stats.inventory_total = stats.inventory_counts.values().copied().sum();
            discovered.insert(cid.to_owned());
            "catch_escaped"
        }
        "crab_revenge" => {
            stats.crab_pinches = stats.crab_pinches.saturating_add(1);
            discovered.insert(CRAB_ID.to_owned());
            for _ in 0..cast.crab_drop_roll {
                let pool: Vec<String> = stats
                    .stolen_counts
                    .iter()
                    .filter(|&(_, &cnt)| cnt > 0)
                    .map(|(k, _)| k.clone())
                    .collect();
                if pool.is_empty() {
                    break;
                }
                let picked = pool[rand_below(pool.len() as u64) as usize].clone();
                if let Some(cnt) = stats.stolen_counts.get_mut(&picked) {
                    *cnt -= 1;
                    if *cnt == 0 {
                        stats.stolen_counts.remove(&picked);
                    }
                    *stats.inventory_counts.entry(picked.clone()).or_insert(0) += 1;
                    *stolen_delta.entry(picked.clone()).or_insert(0) -= 1;
                    *inventory_delta.entry(picked.clone()).or_insert(0) += 1;
                    recovered.push(picked);
                }
            }
            stats.stolen_total = stats.stolen_counts.values().copied().sum();
            stats.inventory_total = stats.inventory_counts.values().copied().sum();
            "crab_revenge"
        }
        "empty" => "catch_empty",
        _ => {
            stats.trash_total = stats.trash_total.saturating_add(1);
            discovered.insert(cid.to_owned());
            "catch_trash"
        }
    };

    stats.discovered_ids = discovered.into_iter().collect();
    if cast.outcome != "empty" {
        stats.last_catch_id = Some(cid.to_owned());
    }
    stats.daily_catches = stats.daily_catches.saturating_add(1);
    stats.daily_limit = MAX_DAILY_CATCHES;

    SettlementDeltas {
        recovered,
        inventory_delta,
        stolen_delta,
        ledger_event,
    }
}

struct FishingLedgerEntry<'a> {
    user_id: i32,
    cast_id: Option<&'a str>,
    event_type: &'a str,
    catch_id: Option<&'a str>,
    inventory_delta: &'a BTreeMap<String, i32>,
    stolen_delta: &'a BTreeMap<String, i32>,
    bait_delta: i32,
    meta: JsonValue,
}

async fn append_ledger<C: ConnectionTrait>(
    conn: &C,
    entry: FishingLedgerEntry<'_>,
) -> Result<(), sea_orm::DbErr> {
    let inv_json = serde_json::to_value(entry.inventory_delta).unwrap_or_else(|_| json!({}));
    let stolen_json = serde_json::to_value(entry.stolen_delta).unwrap_or_else(|_| json!({}));
    let stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO fishing_ledger \
         (user_id, cast_id, event_type, catch_id, inventory_delta, stolen_delta, bait_delta, meta) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        vec![
            entry.user_id.into(),
            entry.cast_id.map(str::to_owned).into(),
            entry.event_type.to_owned().into(),
            entry.catch_id.map(str::to_owned).into(),
            inv_json.into(),
            stolen_json.into(),
            entry.bait_delta.into(),
            entry.meta.into(),
        ],
    );
    conn.execute(stmt).await?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct CastChallengeResponse {
    pub cast_id: String,
    pub wait_ms: u64,
    pub sequence: Vec<String>,
    pub qte_window_ms: u64,
    pub bait_count: i32,
    pub bait_cap: i32,
}

#[derive(Debug, Deserialize)]
pub struct ReelRequest {
    pub cast_id: String,
    pub inputs: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ReelResponse {
    pub catch_id: String,
    pub outcome: String,
    pub recovered_ids: Vec<String>,
    pub stats: FishingStatsDto,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct InternalGrantBaitRequest {
    pub user_id: i32,
    pub amount: i32,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct InternalGrantBaitResponse {
    pub user_id: i32,
    pub requested: i32,
    pub granted: i32,
    pub bait_count: i32,
    pub bait_cap: i32,
}

/// `GET /api/v1/me/fishing`
pub async fn get_my_fishing(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    let txn = match state.db.begin().await {
        Ok(t) => t,
        Err(err) => {
            tracing::error!("get_my_fishing begin txn error: {err}");
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Failed to load fishing stats",
            );
        }
    };

    let ensure_stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO user_fishing_stats (user_id) VALUES ($1) ON CONFLICT (user_id) DO NOTHING",
        vec![actor.id.into()],
    );
    if let Err(err) = txn.execute(ensure_stmt).await {
        tracing::error!("get_my_fishing ensure row error: {err}");
        let _ = txn.rollback().await;
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DB_ERROR",
            "Failed to initialize fishing stats",
        );
    }

    let lock_stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT inventory_total, stolen_total, lifetime_stolen, crab_pinches, trash_total, \
         inventory_counts, stolen_counts, discovered_ids, last_catch_id, daily_catches, \
         (daily_date = CURRENT_DATE) AS is_today, \
         bait_count, (bait_refreshed_date = CURRENT_DATE) AS bait_refreshed_today \
         FROM user_fishing_stats WHERE user_id = $1 FOR UPDATE",
        vec![actor.id.into()],
    );

    let row = match StatsRow::find_by_statement(lock_stmt).one(&txn).await {
        Ok(Some(r)) => r,
        Ok(None) => {
            let _ = txn.rollback().await;
            return envelope::ok(FishingStatsDto::default());
        }
        Err(err) => {
            tracing::error!("get_my_fishing select error: {err}");
            let _ = txn.rollback().await;
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Failed to load fishing stats",
            );
        }
    };

    let (next_bait, bait_delta) = compute_refreshed_bait(row.bait_count, row.bait_refreshed_today);
    if !row.bait_refreshed_today {
        let refresh_stmt = Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE user_fishing_stats SET bait_count = $2, bait_refreshed_date = CURRENT_DATE, updated_at = now() WHERE user_id = $1",
            vec![actor.id.into(), next_bait.into()],
        );
        if let Err(err) = txn.execute(refresh_stmt).await {
            tracing::error!("get_my_fishing refresh bait error: {err}");
            let _ = txn.rollback().await;
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Failed to refresh daily bait",
            );
        }
        if bait_delta > 0 {
            let empty = BTreeMap::new();
            let _ = append_ledger(
                &txn,
                FishingLedgerEntry {
                    user_id: actor.id,
                    cast_id: None,
                    event_type: "bait_daily_refresh",
                    catch_id: None,
                    inventory_delta: &empty,
                    stolen_delta: &empty,
                    bait_delta,
                    meta: json!({"cap": MAX_BAIT_CAP}),
                },
            )
            .await;
        }
    }

    if let Err(err) = txn.commit().await {
        tracing::error!("get_my_fishing commit error: {err}");
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DB_ERROR",
            "Failed to commit fishing stats",
        );
    }

    envelope::ok(FishingStatsDto::from(row))
}

/// `POST /api/v1/me/fishing/cast` — consume 1 bait atomically and issue a one-time server challenge.
pub async fn start_my_cast(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    if cast_limiter().check_key(&actor.id).is_err() {
        return envelope::err(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "抛竿太频繁啦，让水面平静一会儿喵～",
        );
    }

    let txn = match state.db.begin().await {
        Ok(t) => t,
        Err(err) => {
            tracing::error!("start_my_cast begin txn error: {err}");
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Database transaction failed",
            );
        }
    };

    let ensure_stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO user_fishing_stats (user_id) VALUES ($1) ON CONFLICT (user_id) DO NOTHING",
        vec![actor.id.into()],
    );
    if let Err(err) = txn.execute(ensure_stmt).await {
        tracing::error!("start_my_cast ensure error: {err}");
        let _ = txn.rollback().await;
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DB_ERROR",
            "Failed to initialize fishing stats",
        );
    }

    let lock_stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT inventory_total, stolen_total, lifetime_stolen, crab_pinches, trash_total, \
         inventory_counts, stolen_counts, discovered_ids, last_catch_id, daily_catches, \
         (daily_date = CURRENT_DATE) AS is_today, \
         bait_count, (bait_refreshed_date = CURRENT_DATE) AS bait_refreshed_today \
         FROM user_fishing_stats WHERE user_id = $1 FOR UPDATE",
        vec![actor.id.into()],
    );
    let row = match StatsRow::find_by_statement(lock_stmt).one(&txn).await {
        Ok(Some(r)) => r,
        Ok(None) | Err(_) => {
            let _ = txn.rollback().await;
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Failed to read fishing stats",
            );
        }
    };

    let (refreshed_bait, refresh_delta) =
        compute_refreshed_bait(row.bait_count, row.bait_refreshed_today);
    if refreshed_bait <= 0 {
        let _ = txn.rollback().await;
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "OUT_OF_BAIT",
            "今天鱼饵用光啦！可以去对话框撒娇向泠月喵讨点鱼饵喵～",
        );
    }

    let after_bait = refreshed_bait - 1;
    let upd_stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE user_fishing_stats SET bait_count = $2, bait_refreshed_date = CURRENT_DATE, updated_at = now() WHERE user_id = $1",
        vec![actor.id.into(), after_bait.into()],
    );
    if let Err(err) = txn.execute(upd_stmt).await {
        tracing::error!("start_my_cast update bait error: {err}");
        let _ = txn.rollback().await;
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DB_ERROR",
            "Failed to consume bait",
        );
    }

    let empty = BTreeMap::new();
    if !row.bait_refreshed_today && refresh_delta > 0 {
        let _ = append_ledger(
            &txn,
            FishingLedgerEntry {
                user_id: actor.id,
                cast_id: None,
                event_type: "bait_daily_refresh",
                catch_id: None,
                inventory_delta: &empty,
                stolen_delta: &empty,
                bait_delta: refresh_delta,
                meta: json!({"cap": MAX_BAIT_CAP}),
            },
        )
        .await;
    }

    let cast = roll_pending_cast(row.stolen_total);
    let _ = append_ledger(
        &txn,
        FishingLedgerEntry {
            user_id: actor.id,
            cast_id: None,
            event_type: "bait_cast_consume",
            catch_id: None,
            inventory_delta: &empty,
            stolen_delta: &empty,
            bait_delta: -1,
            meta: json!({"cast_id": cast.cast_id}),
        },
    )
    .await;

    if let Err(err) = txn.commit().await {
        tracing::error!("start_my_cast commit error: {err}");
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DB_ERROR",
            "Failed to commit bait consumption",
        );
    }

    let resp = CastChallengeResponse {
        cast_id: cast.cast_id.clone(),
        wait_ms: cast.wait_ms,
        sequence: cast.sequence.clone(),
        qte_window_ms: cast.qte_window_ms,
        bait_count: after_bait,
        bait_cap: MAX_BAIT_CAP,
    };

    if let Ok(mut guard) = pending_casts().lock() {
        let now = Instant::now();
        if guard.len() >= MAX_PENDING_CASTS {
            guard.retain(|_, v| now.duration_since(v.issued_at).as_secs() < CAST_TTL_SECS);
        }
        guard.insert(actor.id, cast);
    }

    envelope::ok(resp)
}

/// `POST /api/v1/me/fishing/reel` — verify timing & QTE sequence, record ledger & settle catch.
pub async fn settle_my_reel(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<ReelRequest>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    if reel_limiter().check_key(&actor.id).is_err() {
        return envelope::err(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "操作太快啦，请稍后再试喵～",
        );
    }

    let cast = {
        let Ok(mut guard) = pending_casts().lock() else {
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "LOCK_ERROR",
                "Failed to verify cast challenge",
            );
        };
        match guard.remove(&actor.id) {
            Some(c) => c,
            None => {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "NO_ACTIVE_CAST",
                    "请先抛竿再提竿喵",
                );
            }
        }
    };

    if cast.cast_id != req.cast_id {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "INVALID_CAST",
            "本次抛竿已失效，请重新抛竿",
        );
    }

    let elapsed_ms = cast.issued_at.elapsed().as_millis() as u64;
    if elapsed_ms + MIN_REEL_EARLY_GRACE_MS < cast.wait_ms {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "REEL_TOO_EARLY",
            "鱼还没咬钩呢，再等等喵！",
        );
    }
    if elapsed_ms > cast.wait_ms + cast.qte_window_ms + MAX_REEL_LATE_GRACE_MS {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "REEL_EXPIRED",
            "鱼儿已经脱钩游走啦，重新抛一竿吧",
        );
    }
    if req.inputs != cast.sequence {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "QTE_MISMATCH",
            "方向序列不匹配，鱼溜走啦",
        );
    }

    let txn = match state.db.begin().await {
        Ok(t) => t,
        Err(err) => {
            tracing::error!("settle_my_reel begin txn error: {err}");
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Database transaction failed",
            );
        }
    };

    let ensure_stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO user_fishing_stats (user_id) VALUES ($1) ON CONFLICT (user_id) DO NOTHING",
        vec![actor.id.into()],
    );
    if let Err(err) = txn.execute(ensure_stmt).await {
        tracing::error!("settle_my_reel ensure row error: {err}");
        let _ = txn.rollback().await;
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DB_ERROR",
            "Failed to initialize fishing stats",
        );
    }

    let lock_stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT inventory_total, stolen_total, lifetime_stolen, crab_pinches, trash_total, \
         inventory_counts, stolen_counts, discovered_ids, last_catch_id, daily_catches, \
         (daily_date = CURRENT_DATE) AS is_today, \
         bait_count, (bait_refreshed_date = CURRENT_DATE) AS bait_refreshed_today \
         FROM user_fishing_stats WHERE user_id = $1 FOR UPDATE",
        vec![actor.id.into()],
    );
    let mut stats = match StatsRow::find_by_statement(lock_stmt).one(&txn).await {
        Ok(Some(row)) => FishingStatsDto::from(row),
        Ok(None) => FishingStatsDto::default(),
        Err(err) => {
            tracing::error!("settle_my_reel lock row error: {err}");
            let _ = txn.rollback().await;
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Failed to read fishing stats",
            );
        }
    };

    if stats.daily_catches >= MAX_DAILY_CATCHES {
        let _ = txn.rollback().await;
        return envelope::err(
            StatusCode::TOO_MANY_REQUESTS,
            "DAILY_LIMIT_REACHED",
            "今天已经钓满 200 次啦，明天再陪泠月喵钓吧～",
        );
    }

    let deltas = apply_server_outcome(&mut stats, &cast);

    // Append immutable ledger entry keyed by UNIQUE cast_id (blocks any replay even across restarts)
    if let Err(err) = append_ledger(
        &txn,
        FishingLedgerEntry {
            user_id: actor.id,
            cast_id: Some(&cast.cast_id),
            event_type: deltas.ledger_event,
            catch_id: Some(&cast.catch_id),
            inventory_delta: &deltas.inventory_delta,
            stolen_delta: &deltas.stolen_delta,
            bait_delta: 0,
            meta: json!({
                "outcome": cast.outcome,
                "recovered_ids": deltas.recovered,
                "elapsed_ms": elapsed_ms,
            }),
        },
    )
    .await
    {
        tracing::error!("settle_my_reel ledger insert error: {err}");
        let _ = txn.rollback().await;
        return envelope::err(
            StatusCode::CONFLICT,
            "DUPLICATE_SETTLEMENT",
            "本次渔获已结算，请勿重复提交",
        );
    }

    let inv_json = serde_json::to_value(&stats.inventory_counts).unwrap_or_else(|_| json!({}));
    let stolen_json = serde_json::to_value(&stats.stolen_counts).unwrap_or_else(|_| json!({}));
    let discovered_json = serde_json::to_value(&stats.discovered_ids).unwrap_or_else(|_| json!([]));

    let update_stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE user_fishing_stats SET \
         inventory_total = $2, stolen_total = $3, lifetime_stolen = $4, \
         crab_pinches = $5, trash_total = $6, inventory_counts = $7, \
         stolen_counts = $8, discovered_ids = $9, last_catch_id = $10, \
         daily_date = CURRENT_DATE, daily_catches = $11, updated_at = now() \
         WHERE user_id = $1",
        vec![
            actor.id.into(),
            stats.inventory_total.into(),
            stats.stolen_total.into(),
            stats.lifetime_stolen.into(),
            stats.crab_pinches.into(),
            stats.trash_total.into(),
            inv_json.into(),
            stolen_json.into(),
            discovered_json.into(),
            stats.last_catch_id.clone().into(),
            stats.daily_catches.into(),
        ],
    );

    if let Err(err) = txn.execute(update_stmt).await {
        tracing::error!("settle_my_reel update error: {err}");
        let _ = txn.rollback().await;
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DB_ERROR",
            "Failed to save fishing stats",
        );
    }

    if let Err(err) = txn.commit().await {
        tracing::error!("settle_my_reel commit error: {err}");
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "DB_ERROR",
            "Failed to commit fishing stats",
        );
    }

    if let Ok(mut cache) = leaderboard_cache().lock() {
        cache.clear();
    }

    envelope::ok(ReelResponse {
        catch_id: cast.catch_id,
        outcome: cast.outcome,
        recovered_ids: deltas.recovered,
        stats,
    })
}

/// `POST /api/v1/internal/fishing/grant-bait` — Agent-only HMAC-signed idempotent bait gifting (clamped to cap 25).
pub async fn internal_grant_bait(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    body: Bytes,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/api/v1/internal/fishing/grant-bait");
    if !rag_webhook::verify_run_settle_signature(&headers, &Method::POST, path_and_query, &body) {
        return envelope::err(
            StatusCode::UNAUTHORIZED,
            "INVALID_SIGNATURE",
            "Internal agent signature verification failed",
        );
    }

    let idem_key = match parse_key(&headers) {
        Ok(Some(k)) => k,
        Ok(None) => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "MISSING_IDEMPOTENCY_KEY",
                "Idempotency-Key header is required for grant-bait",
            );
        }
        Err(resp) => return *resp,
    };

    let req: InternalGrantBaitRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(_) => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "INVALID_BODY",
                "Invalid grant-bait JSON payload",
            );
        }
    };

    if req.user_id <= 0 || req.amount <= 0 || req.amount > MAX_BAIT_CAP {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "INVALID_AMOUNT",
            "user_id must be positive and amount must be between 1 and 25",
        );
    }

    let ctx = IdempotencyContext {
        actor_id: req.user_id,
        method: "POST",
        path: "/api/v1/internal/fishing/grant-bait".to_owned(),
        key: idem_key,
        request_hash: hash_payload(&req),
    };
    let state_op = Arc::clone(&state);

    run_idempotent(&state.db, Some(ctx), || async move {
        let txn = state_op.db.begin().await.map_err(|err| {
            tracing::error!("internal_grant_bait begin txn error: {err}");
            envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Database transaction failed",
            )
        })?;

        let ensure_stmt = Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO user_fishing_stats (user_id) VALUES ($1) ON CONFLICT (user_id) DO NOTHING",
            vec![req.user_id.into()],
        );
        if let Err(err) = txn.execute(ensure_stmt).await {
            tracing::error!("internal_grant_bait ensure error: {err}");
            let _ = txn.rollback().await;
            return Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "USER_NOT_FOUND",
                "Target user does not exist",
            ));
        }

        let lock_stmt = Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT inventory_total, stolen_total, lifetime_stolen, crab_pinches, trash_total, \
             inventory_counts, stolen_counts, discovered_ids, last_catch_id, daily_catches, \
             (daily_date = CURRENT_DATE) AS is_today, \
             bait_count, (bait_refreshed_date = CURRENT_DATE) AS bait_refreshed_today \
             FROM user_fishing_stats WHERE user_id = $1 FOR UPDATE",
            vec![req.user_id.into()],
        );
        let row = match StatsRow::find_by_statement(lock_stmt).one(&txn).await {
            Ok(Some(r)) => r,
            Ok(None) | Err(_) => {
                let _ = txn.rollback().await;
                return Err(envelope::err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "DB_ERROR",
                    "Failed to load user fishing stats",
                ));
            }
        };

        let (base_bait, refresh_delta) =
            compute_refreshed_bait(row.bait_count, row.bait_refreshed_today);
        let next_bait = (base_bait + req.amount).min(MAX_BAIT_CAP);
        let actual_granted = (next_bait - base_bait).max(0);

        let upd_stmt = Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE user_fishing_stats SET bait_count = $2, bait_refreshed_date = CURRENT_DATE, updated_at = now() WHERE user_id = $1",
            vec![req.user_id.into(), next_bait.into()],
        );
        if let Err(err) = txn.execute(upd_stmt).await {
            tracing::error!("internal_grant_bait update error: {err}");
            let _ = txn.rollback().await;
            return Err(envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Failed to update bait count",
            ));
        }

        let empty = BTreeMap::new();
        if !row.bait_refreshed_today && refresh_delta > 0 {
            let _ = append_ledger(
                &txn,
                FishingLedgerEntry {
                    user_id: req.user_id,
                    cast_id: None,
                    event_type: "bait_daily_refresh",
                    catch_id: None,
                    inventory_delta: &empty,
                    stolen_delta: &empty,
                    bait_delta: refresh_delta,
                    meta: json!({"cap": MAX_BAIT_CAP}),
                },
            )
            .await;
        }
        if actual_granted > 0 {
            let reason_trimmed: String = req.reason.trim().chars().take(120).collect();
            let _ = append_ledger(
                &txn,
                FishingLedgerEntry {
                    user_id: req.user_id,
                    cast_id: None,
                    event_type: "bait_agent_grant",
                    catch_id: None,
                    inventory_delta: &empty,
                    stolen_delta: &empty,
                    bait_delta: actual_granted,
                    meta: json!({"requested": req.amount, "reason": reason_trimmed}),
                },
            )
            .await;
        }

        if let Err(err) = txn.commit().await {
            tracing::error!("internal_grant_bait commit error: {err}");
            return Err(envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Failed to commit bait grant",
            ));
        }

        Ok((
            StatusCode::OK,
            InternalGrantBaitResponse {
                user_id: req.user_id,
                requested: req.amount,
                granted: actual_granted,
                bait_count: next_bait,
                bait_cap: MAX_BAIT_CAP,
            },
        ))
    })
    .await
}

#[derive(Default, Deserialize)]
pub struct LeaderboardQuery {
    pub sort: Option<String>,
    pub limit: Option<u64>,
}

#[derive(Debug, FromQueryResult)]
struct LeaderboardRow {
    user_id: i32,
    nickname: String,
    avatar: Option<String>,
    inventory_total: i32,
    stolen_total: i32,
    lifetime_stolen: i32,
    crab_pinches: i32,
    discovered_count: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct LeaderboardEntry {
    pub rank: usize,
    pub user_id: i32,
    pub nickname: String,
    pub avatar: Option<String>,
    pub inventory_total: i32,
    pub stolen_total: i32,
    pub lifetime_stolen: i32,
    pub crab_pinches: i32,
    pub discovered_count: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct LeaderboardResponse {
    pub sort: String,
    pub items: Vec<LeaderboardEntry>,
}

/// `GET /api/v1/public/fishing/leaderboard`
pub async fn public_leaderboard(
    State(state): State<Arc<AppState>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Query(query): Query<LeaderboardQuery>,
) -> Response {
    let ip = client_ip_from_connect(peer.map(|Extension(ConnectInfo(addr))| addr), &headers);
    let ip_limiter = leaderboard_ip_limiter();
    if ip_limiter.len() >= 5_000 {
        static LAST_PRUNE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let prev = LAST_PRUNE.load(std::sync::atomic::Ordering::Relaxed);
        if now_secs.saturating_sub(prev) >= 60
            && LAST_PRUNE
                .compare_exchange(
                    prev,
                    now_secs,
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                )
                .is_ok()
        {
            ip_limiter.retain_recent();
            ip_limiter.shrink_to_fit();
        }
    }
    if ip_limiter.check_key(&ip).is_err() {
        return envelope::err(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "排行榜刷新太快啦，请稍后再试",
        );
    }

    let sort = match query.sort.as_deref() {
        Some("stolen") => "stolen",
        Some("crab") => "crab",
        _ => "inventory",
    };
    let limit = query.limit.unwrap_or(20).clamp(1, 50) as i64;
    let cache_key = (sort.to_owned(), limit);

    if let Ok(cache) = leaderboard_cache().lock()
        && let Some(hit) = cache.get(&cache_key)
        && Instant::now() < hit.expires_at
    {
        return envelope::ok(hit.payload.clone());
    }

    let (where_metric, order_clause) = match sort {
        "stolen" => (
            "f.lifetime_stolen > 0",
            "f.lifetime_stolen DESC, f.stolen_total DESC, f.updated_at ASC",
        ),
        "crab" => (
            "f.crab_pinches > 0",
            "f.crab_pinches DESC, f.inventory_total DESC, f.updated_at ASC",
        ),
        _ => (
            "f.inventory_total > 0",
            "f.inventory_total DESC, f.crab_pinches DESC, f.updated_at ASC",
        ),
    };

    // Active accounts in `user` table use status = 0 (status = 1 is frozen/restricted).
    let sql = format!(
        "SELECT f.user_id, \
         COALESCE(NULLIF(TRIM(u.nickname), ''), NULLIF(TRIM(u.username), ''), '钓友#' || u.id::text) AS nickname, \
         u.avatar, f.inventory_total, f.stolen_total, \
         f.lifetime_stolen, f.crab_pinches, COALESCE(jsonb_array_length(f.discovered_ids), 0)::int AS discovered_count \
         FROM user_fishing_stats f \
         JOIN \"user\" u ON u.id = f.user_id \
         WHERE u.status = 0 AND {where_metric} \
         ORDER BY {order_clause} LIMIT $1"
    );

    let stmt = Statement::from_sql_and_values(DatabaseBackend::Postgres, sql, vec![limit.into()]);
    match LeaderboardRow::find_by_statement(stmt).all(&state.db).await {
        Ok(rows) => {
            let items = rows
                .into_iter()
                .enumerate()
                .map(|(idx, r)| LeaderboardEntry {
                    rank: idx + 1,
                    user_id: r.user_id,
                    nickname: r.nickname,
                    avatar: r.avatar,
                    inventory_total: r.inventory_total,
                    stolen_total: r.stolen_total,
                    lifetime_stolen: r.lifetime_stolen,
                    crab_pinches: r.crab_pinches,
                    discovered_count: r.discovered_count,
                })
                .collect();
            let payload = LeaderboardResponse {
                sort: sort.to_owned(),
                items,
            };
            if let Ok(mut cache) = leaderboard_cache().lock() {
                cache.insert(
                    cache_key,
                    CachedLeaderboard {
                        expires_at: Instant::now()
                            + Duration::from_secs(LEADERBOARD_CACHE_TTL_SECS),
                        payload: payload.clone(),
                    },
                );
            }
            envelope::ok(payload)
        }
        Err(err) => {
            tracing::error!("public_leaderboard db error: {err}");
            envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "DB_ERROR",
                "Failed to load fishing leaderboard",
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_cast(catch_id: &str, outcome: &str, crab_drop_roll: usize) -> PendingCast {
        PendingCast {
            cast_id: "test-cast".to_owned(),
            issued_at: Instant::now(),
            wait_ms: 2000,
            qte_window_ms: 3500,
            sequence: vec!["up".into(), "left".into()],
            catch_id: catch_id.to_owned(),
            outcome: outcome.to_owned(),
            crab_drop_roll,
        }
    }

    #[test]
    fn test_daily_bait_refresh_and_cap() {
        assert_eq!(compute_refreshed_bait(0, false), (20, 20));
        assert_eq!(compute_refreshed_bait(4, false), (24, 20));
        assert_eq!(compute_refreshed_bait(10, false), (25, 15));
        assert_eq!(compute_refreshed_bait(12, true), (12, 0));
        assert_eq!(compute_refreshed_bait(999, true), (999, 0));
        assert_eq!(compute_refreshed_bait(999, false), (999, 0));
    }

    #[test]
    fn test_server_outcome_deltas_and_crab_drop_accounting() {
        let mut stats = FishingStatsDto::default();

        for fid in ["sardine", "golden_tuna"] {
            let d = apply_server_outcome(&mut stats, &fake_cast(fid, "stolen", 0));
            assert!(d.recovered.is_empty());
            assert_eq!(d.stolen_delta.get(fid), Some(&1));
            assert_eq!(d.ledger_event, "catch_stolen");
        }
        assert_eq!(stats.stolen_total, 2);
        assert_eq!(stats.lifetime_stolen, 2);
        assert_eq!(stats.inventory_total, 0);

        let d_esc = apply_server_outcome(&mut stats, &fake_cast("koi", "escaped_to_user", 0));
        assert_eq!(d_esc.inventory_delta.get("koi"), Some(&1));
        assert_eq!(d_esc.ledger_event, "catch_escaped");

        let d_crab = apply_server_outcome(&mut stats, &fake_cast("crab", "crab_revenge", 3));
        assert_eq!(d_crab.recovered.len(), 2);
        assert_eq!(d_crab.ledger_event, "crab_revenge");
        assert_eq!(stats.crab_pinches, 1);
        assert_eq!(stats.stolen_total, 0);
        assert_eq!(stats.inventory_total, 3);
        let d_empty = apply_server_outcome(&mut stats, &fake_cast("empty", "empty", 0));
        assert_eq!(d_empty.ledger_event, "catch_empty");
        assert!(d_empty.recovered.is_empty());
        assert_eq!(stats.inventory_total, 3);
        assert_eq!(stats.stolen_total, 0);
        assert!(!stats.discovered_ids.iter().any(|id| id == "empty"));
    }

    #[test]
    fn test_roll_pending_cast_produces_valid_sequences_and_outcomes() {
        assert_eq!(crab_bonus_weight(0), 0);
        assert_eq!(crab_bonus_weight(4), 1);
        assert_eq!(crab_bonus_weight(12), 2);
        assert_eq!(ring_window_ms(3), 5000);
        assert_eq!(ring_window_ms(4), 6400);
        assert_eq!(ring_window_ms(5), 7800);

        let mut saw_crab = false;
        let mut saw_empty = false;
        let mut saw_common_high_ring = false;
        for _ in 0..400 {
            let c = roll_pending_cast(15);
            assert!((1800..=7200).contains(&c.wait_ms));
            assert!((3..=5).contains(&c.sequence.len()));
            assert_eq!(c.qte_window_ms, ring_window_ms(c.sequence.len()));
            assert!(c.sequence.iter().all(|d| DIRECTIONS.contains(&d.as_str())));
            assert!(c.crab_drop_roll <= 3);
            if c.catch_id == "golden_tuna" || c.catch_id == "koi" {
                assert_eq!(c.sequence.len(), 5);
            }
            if c.catch_id == "sardine" && c.sequence.len() >= 4 {
                saw_common_high_ring = true;
            }
            if c.catch_id == CRAB_ID {
                assert_eq!(c.outcome, "crab_revenge");
                assert!((4..=5).contains(&c.sequence.len()));
                saw_crab = true;
            }
            if c.catch_id == EMPTY_ID {
                assert_eq!(c.outcome, "empty");
                saw_empty = true;
            }
        }
        assert!(
            saw_crab,
            "expected crab_revenge roll within 400 boosted casts"
        );
        assert!(saw_empty, "expected empty roll within 400 casts");
        assert!(
            saw_common_high_ring,
            "expected common catches to roll 4-5 rings to avoid spoiling rarity"
        );
    }
}
