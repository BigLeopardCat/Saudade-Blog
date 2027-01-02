use axum::{Json, extract::State};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, Utc};
use sea_orm::{
    ColumnTrait, DbBackend, EntityTrait, FromQueryResult, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Statement, sea_query::Expr,
};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

use crate::entity::{chat_history, conversation, execution_log, note_comment, user};
use crate::routes::AppState;
use crate::utils::ApiResponse;

/// 每行用户明细的展示名上限（防超长昵称把报表撑爆）。
const MAX_NAME_CHARS: usize = 24;

/// `users[]` 一次最多列多少人（按消息数倒序）。总数/活跃数**不受**此上限影响。
const MAX_LISTED_USERS: usize = 50;

/// 明细列表的下界：一行都没有的用户（既无会话/消息，也没发过讨论）不进 `users[]`——
/// 它们在 `totalUsers` 里计着，但列出来只是噪声（体验账号/一次性号常见）。
/// **注意这与"活动口径"是两个不同的口径**，别把 `users.len()` 当用户总数读。
#[derive(Serialize, Default)]
pub struct UserStatsDto {
    /// 生成时刻（本地钟面，便于判断"这份报表有多新"）
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
    /// 角色分布（按人数倒序，同数按角色名升序——排序确定才好对比两次报表）
    #[serde(rename = "roleCounts")]
    pub role_counts: Vec<RoleCount>,
    #[serde(rename = "totalUsers")]
    pub total_users: i64,
    #[serde(rename = "totalConversations")]
    pub total_conversations: i64,
    #[serde(rename = "totalMessages")]
    pub total_messages: i64,
    #[serde(rename = "totalExecutions")]
    pub total_executions: i64,
    #[serde(rename = "totalComments")]
    pub total_comments: i64,
    /// 活跃 = 最近一条会话/消息/讨论的时间落在窗口内
    #[serde(rename = "activeUsers7d")]
    pub active_users7d: i64,
    #[serde(rename = "activeUsers30d")]
    pub active_users30d: i64,
    /// 有活动、进入 `users[]` 的人数（≤ MAX_LISTED_USERS）
    #[serde(rename = "listedUsers")]
    pub listed_users: usize,
    pub users: Vec<UserRowDto>,
}

#[derive(Serialize, Default)]
pub struct RoleCount {
    pub role: String,
    pub count: i64,
}

/// 一个用户一行的活动明细。
#[derive(Serialize, Default, Clone)]
pub struct UserRowDto {
    pub id: i32,
    /// 展示名由 display_name 生成，不返回登录账号名。
    pub name: String,
    pub role: String,
    pub conversations: i64,
    pub messages: i64,
    pub comments: i64,
    /// `YYYY-MM-DD HH:MM` 本地钟面；NULL = 该用户既无会话、无消息，也没发过讨论
    #[serde(rename = "lastActiveAt")]
    pub last_active_at: Option<String>,
}

/// 内存里的活动明细（还没定稿成 DTO，供纯函数排序/计数用）。
#[derive(Clone)]
pub struct Activity {
    pub id: i32,
    pub name: String,
    pub role: String,
    pub conversations: i64,
    pub messages: i64,
    pub comments: i64,
    pub last_active: Option<chrono::NaiveDateTime>,
}

fn looks_like_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 优先展示有效昵称；空值或疑似哈希值回退为 用户#<id>。
pub fn display_name(id: i32, nickname: &str) -> String {
    let n = nickname.trim();
    if n.is_empty() || looks_like_hash(n) {
        return format!("用户#{}", id);
    }
    n.chars().take(MAX_NAME_CHARS).collect()
}

/// 时间戳 → `YYYY-MM-DD HH:MM`。DB 里存的就是本地钟面（见 CLAUDE.md 时区约定），
/// **不要再套时区换算**。
pub fn format_ts(t: chrono::NaiveDateTime) -> String {
    t.format("%Y-%m-%d %H:%M").to_string()
}

/// 组装活动明细：以 `users` 为准（每个存在的用户一行），会话/消息/讨论三张聚合表按
/// user_id 补齐。
/// 排序 = 消息数倒序 → 会话数倒序 → 讨论数倒序 → id 升序（全并列时排序确定，报表可比对）。
pub fn build_rows(
    users: Vec<(i32, String, String)>, // (id, nickname, role)
    conv: &HashMap<i32, (i64, Option<chrono::NaiveDateTime>)>,
    msg: &HashMap<i32, (i64, Option<chrono::NaiveDateTime>)>,
    cmt: &HashMap<i32, (i64, Option<chrono::NaiveDateTime>)>,
) -> Vec<Activity> {
    let mut rows: Vec<Activity> = users
        .into_iter()
        .map(|(id, nickname, role)| {
            let (conversations, conv_last) = conv.get(&id).copied().unwrap_or((0, None));
            let (messages, msg_last) = msg.get(&id).copied().unwrap_or((0, None));
            let (comments, cmt_last) = cmt.get(&id).copied().unwrap_or((0, None));
            // 活动 = 三者里最晚的那个时刻；三者皆无 ⇒ None（不拿注册时间冒充）
            let last_active = [conv_last, msg_last, cmt_last].into_iter().flatten().max();
            Activity {
                id,
                name: display_name(id, &nickname),
                role,
                conversations,
                messages,
                comments,
                last_active,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.messages
            .cmp(&a.messages)
            .then(b.conversations.cmp(&a.conversations))
            .then(b.comments.cmp(&a.comments))
            .then(a.id.cmp(&b.id))
    });
    rows
}

/// 窗口内活跃人数（`last_active >= cutoff`）。无活动的用户不计。
pub fn active_since(rows: &[Activity], cutoff: chrono::NaiveDateTime) -> i64 {
    rows.iter()
        .filter(|r| r.last_active.map(|t| t >= cutoff).unwrap_or(false))
        .count() as i64
}

/// 只列出"有活动"的人（见 `MAX_LISTED_USERS` 上方的注释）。
pub fn listed(rows: &[Activity]) -> Vec<UserRowDto> {
    rows.iter()
        .filter(|r| r.messages > 0 || r.conversations > 0 || r.comments > 0)
        .take(MAX_LISTED_USERS)
        .map(|r| UserRowDto {
            id: r.id,
            name: r.name.clone(),
            role: r.role.clone(),
            conversations: r.conversations,
            messages: r.messages,
            comments: r.comments,
            last_active_at: r.last_active.map(format_ts),
        })
        .collect()
}

/// GET /api/protected/stats/users：管理员可见的账号活动报表。
pub async fn user_stats(State(state): State<Arc<AppState>>) -> Json<ApiResponse<UserStatsDto>> {
    let db = &state.db;

    // 1. 用户表（只取三列：find() 是 SELECT *，会把 password 哈希一起捞出来）
    let users: Vec<(i32, String, String)> = match user::Entity::find()
        .select_only()
        .column(user::Column::Id)
        .column(user::Column::Nickname)
        .column(user::Column::Role)
        .order_by_asc(user::Column::Id)
        .into_tuple::<(i32, String, String)>()
        .all(db)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("[stats] 用户表查询失败: {e}");
            return Json(ApiResponse::error("统计查询失败，请稍后再试"));
        }
    };
    let users: Vec<(i32, String, String)> = users
        .into_iter()
        .filter(|(_, _, role)| !crate::authz::is_superadmin(role))
        .collect();

    // 2. 按 user_id 聚合（会话数+最后更新；消息数+最后一条）
    let conv = match grouped_counts(
        conversation::Entity::find()
            .select_only()
            .column(conversation::Column::UserId)
            .column_as(Expr::col(conversation::Column::Id).count(), "cnt")
            .column_as(Expr::col(conversation::Column::UpdatedAt).max(), "last")
            .group_by(conversation::Column::UserId)
            .into_tuple::<(i32, i64, Option<chrono::NaiveDateTime>)>()
            .all(db)
            .await,
        "conversation",
    ) {
        Ok(v) => v,
        Err(e) => return Json(ApiResponse::error(&e)),
    };
    let msg = match grouped_counts(
        chat_history::Entity::find()
            .select_only()
            .column(chat_history::Column::UserId)
            .column_as(Expr::col(chat_history::Column::Id).count(), "cnt")
            .column_as(Expr::col(chat_history::Column::CreatedAt).max(), "last")
            .group_by(chat_history::Column::UserId)
            .into_tuple::<(i32, i64, Option<chrono::NaiveDateTime>)>()
            .all(db)
            .await,
        "chat_history",
    ) {
        Ok(v) => v,
        Err(e) => return Json(ApiResponse::error(&e)),
    };

    // 3. 执行回执总量（失败不影响主体报表，记 0 + 日志）
    let total_executions = match execution_log::Entity::find().count(db).await {
        Ok(n) => n as i64,
        Err(e) => {
            tracing::warn!("[stats] execution_log 计数失败: {e}");
            0
        }
    };

    // 账号活动统计包含待审和驳回内容，仅排除软删除；查询失败使整份报表失败。
    let cmt = match grouped_counts(
        note_comment::Entity::find()
            .select_only()
            .column(note_comment::Column::UserId)
            .column_as(Expr::col(note_comment::Column::Id).count(), "cnt")
            .column_as(Expr::col(note_comment::Column::CreatedAt).max(), "last")
            .filter(note_comment::Column::IsDeleted.eq(0))
            .group_by(note_comment::Column::UserId)
            .into_tuple::<(i32, i64, Option<chrono::NaiveDateTime>)>()
            .all(db)
            .await,
        "note_comment",
    ) {
        Ok(v) => v,
        Err(e) => return Json(ApiResponse::error(&e)),
    };

    let rows = build_rows(users, &conv, &msg, &cmt);
    let now = chrono::Local::now().naive_local();

    let mut role_counts: Vec<RoleCount> = {
        // 角色分布从内存里的用户表算（不另发一条 GROUP BY：用户表本来就要全取）
        let mut m: HashMap<String, i64> = HashMap::new();
        for r in &rows {
            *m.entry(r.role.clone()).or_insert(0) += 1;
        }
        m.into_iter()
            .map(|(role, count)| RoleCount { role, count })
            .collect()
    };
    role_counts.sort_by(|a, b| b.count.cmp(&a.count).then(a.role.cmp(&b.role)));

    let users_out = listed(&rows);
    let dto = UserStatsDto {
        generated_at: format_ts(now),
        role_counts,
        total_users: rows.len() as i64,
        total_conversations: conv.values().map(|(c, _)| c).sum(),
        total_messages: msg.values().map(|(c, _)| c).sum(),
        total_executions,
        // 全站总量从聚合表求和，不从当前页面账号列表推导。
        total_comments: cmt.values().map(|(c, _)| c).sum(),
        active_users7d: active_since(&rows, now - chrono::Duration::days(7)),
        active_users30d: active_since(&rows, now - chrono::Duration::days(30)),
        listed_users: users_out.len(),
        users: users_out,
    };
    Json(ApiResponse::success(dto))
}

/// 聚合查询的取表助手：统一把 `DbErr` 记日志并翻成给用户看的一句话。
fn grouped_counts(
    r: Result<Vec<(i32, i64, Option<chrono::NaiveDateTime>)>, sea_orm::DbErr>,
    what: &str,
) -> Result<HashMap<i32, (i64, Option<chrono::NaiveDateTime>)>, String> {
    match r {
        Ok(v) => Ok(v
            .into_iter()
            .map(|(uid, cnt, last)| (uid, (cnt, last)))
            .collect()),
        Err(e) => {
            tracing::error!("[stats] {what} 聚合失败: {e}");
            Err("统计查询失败，请稍后再试".to_string())
        }
    }
}

/// 最近工单明细的上限。
const MAX_RECENT_SUPPORT_CASES: usize = 20;

/// 工单趋势统计天数（与文章趋势同为 30 天连续补零）。
const SUPPORT_TREND_DAYS: i64 = 30;

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SupportCategoryCount {
    pub category: String,
    pub count: i64,
    pub open: i64,
    pub resolved: i64,
}

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SupportRatingBucket {
    pub stars: i16,
    pub count: i64,
}

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SupportDailyRow {
    pub date: String,
    pub created: i64,
    pub resolved: i64,
}

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SupportCaseSummaryRow {
    pub id: i32,
    pub owner_id: i32,
    pub owner_name: String,
    pub kind: String,
    pub category: String,
    pub subject: String,
    pub status: String,
    pub rating: Option<i16>,
    pub updated_at: String,
}

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SupportStatsDto {
    pub generated_at: String,
    pub total_cases: i64,
    pub open_cases: i64,
    pub waiting_staff: i64,
    pub waiting_user: i64,
    pub resolved_cases: i64,
    pub tickets_count: i64,
    pub questions_count: i64,
    pub cases_7d: i64,
    pub cases_30d: i64,
    pub rated_count: i64,
    pub avg_rating: Option<f64>,
    pub category_counts: Vec<SupportCategoryCount>,
    pub rating_distribution: Vec<SupportRatingBucket>,
    pub daily: Vec<SupportDailyRow>,
    pub recent_cases: Vec<SupportCaseSummaryRow>,
}

#[derive(FromQueryResult, Clone)]
pub struct SupportCaseRaw {
    pub id: i32,
    pub owner_id: i32,
    pub owner_nickname: String,
    pub kind: String,
    pub category: Option<String>,
    pub subject: String,
    pub status: String,
    pub rating: Option<i16>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
}

fn normalize_category(raw: Option<&str>) -> String {
    let trimmed = raw.unwrap_or("").trim();
    if trimmed.is_empty() {
        "general".to_string()
    } else {
        trimmed.to_lowercase()
    }
}

fn to_local_naive(dt: DateTime<Utc>) -> NaiveDateTime {
    dt.with_timezone(&Local).naive_local()
}

/// 纯函数聚合工单统计，供接口与单元测试共用。
pub fn build_support_stats(
    cases: Vec<SupportCaseRaw>,
    now_local: NaiveDateTime,
) -> SupportStatsDto {
    let cutoff_7d = now_local - Duration::days(7);
    let cutoff_30d = now_local - Duration::days(30);
    let today: NaiveDate = now_local.date();
    let window_start = today - Duration::days(SUPPORT_TREND_DAYS - 1);

    let mut total_cases: i64 = 0;
    let mut waiting_staff: i64 = 0;
    let mut waiting_user: i64 = 0;
    let mut resolved_cases: i64 = 0;
    let mut tickets_count: i64 = 0;
    let mut questions_count: i64 = 0;
    let mut cases_7d: i64 = 0;
    let mut cases_30d: i64 = 0;
    let mut rated_count: i64 = 0;
    let mut rating_sum: i64 = 0;
    let mut rating_buckets: [i64; 5] = [0; 5];
    let mut cat_map: HashMap<String, (i64, i64, i64)> = HashMap::new();
    let mut daily_created: HashMap<NaiveDate, i64> = HashMap::new();
    let mut daily_resolved: HashMap<NaiveDate, i64> = HashMap::new();

    let mut sortable: Vec<(NaiveDateTime, SupportCaseSummaryRow)> = Vec::with_capacity(cases.len());

    for row in cases {
        total_cases += 1;
        match row.status.as_str() {
            "waiting_staff" => waiting_staff += 1,
            "waiting_user" => waiting_user += 1,
            "resolved" => resolved_cases += 1,
            _ => {}
        }
        match row.kind.as_str() {
            "ticket" => tickets_count += 1,
            "question" => questions_count += 1,
            _ => {}
        }
        let created_local = to_local_naive(row.created_at);
        let updated_local = to_local_naive(row.updated_at);
        if created_local >= cutoff_7d {
            cases_7d += 1;
        }
        if created_local >= cutoff_30d {
            cases_30d += 1;
        }
        if created_local.date() >= window_start && created_local.date() <= today {
            *daily_created.entry(created_local.date()).or_insert(0) += 1;
        }
        if row.status == "resolved" {
            let res_date = to_local_naive(row.resolved_at.unwrap_or(row.updated_at)).date();
            if res_date >= window_start && res_date <= today {
                *daily_resolved.entry(res_date).or_insert(0) += 1;
            }
        }
        if let Some(stars) = row.rating
            && (1..=5).contains(&stars)
        {
            rated_count += 1;
            rating_sum += i64::from(stars);
            rating_buckets[(stars - 1) as usize] += 1;
        }
        let category = normalize_category(row.category.as_deref());
        let entry = cat_map.entry(category.clone()).or_insert((0, 0, 0));
        entry.0 += 1;
        if row.status == "resolved" {
            entry.2 += 1;
        } else {
            entry.1 += 1;
        }

        sortable.push((
            updated_local,
            SupportCaseSummaryRow {
                id: row.id,
                owner_id: row.owner_id,
                owner_name: display_name(row.owner_id, &row.owner_nickname),
                kind: row.kind,
                category,
                subject: row.subject,
                status: row.status,
                rating: row.rating,
                updated_at: format_ts(updated_local),
            },
        ));
    }

    let mut category_counts: Vec<SupportCategoryCount> = cat_map
        .into_iter()
        .map(|(category, (count, open, resolved))| SupportCategoryCount {
            category,
            count,
            open,
            resolved,
        })
        .collect();
    category_counts.sort_by(|a, b| b.count.cmp(&a.count).then(a.category.cmp(&b.category)));

    let rating_distribution: Vec<SupportRatingBucket> = (1..=5)
        .map(|stars| SupportRatingBucket {
            stars,
            count: rating_buckets[(stars - 1) as usize],
        })
        .collect();

    let daily: Vec<SupportDailyRow> = (0..SUPPORT_TREND_DAYS)
        .map(|offset| {
            let day = window_start + Duration::days(offset);
            SupportDailyRow {
                date: day.format("%Y-%m-%d").to_string(),
                created: *daily_created.get(&day).unwrap_or(&0),
                resolved: *daily_resolved.get(&day).unwrap_or(&0),
            }
        })
        .collect();

    sortable.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.id.cmp(&a.1.id)));
    let recent_cases: Vec<SupportCaseSummaryRow> = sortable
        .into_iter()
        .take(MAX_RECENT_SUPPORT_CASES)
        .map(|(_, row)| row)
        .collect();

    let avg_rating = if rated_count > 0 {
        Some(((rating_sum as f64 / rated_count as f64) * 100.0).round() / 100.0)
    } else {
        None
    };

    SupportStatsDto {
        generated_at: format_ts(now_local),
        total_cases,
        open_cases: waiting_staff + waiting_user,
        waiting_staff,
        waiting_user,
        resolved_cases,
        tickets_count,
        questions_count,
        cases_7d,
        cases_30d,
        rated_count,
        avg_rating,
        category_counts,
        rating_distribution,
        daily,
        recent_cases,
    }
}

/// GET /api/protected/stats/support：管理员可见的工单系统数据报表。
pub async fn support_stats(
    State(state): State<Arc<AppState>>,
) -> Json<ApiResponse<SupportStatsDto>> {
    if let Err(e) = crate::routes::support::store::ensure_schema(&state.db).await {
        tracing::error!("[stats] support_case schema 检查失败: {} ({})", e.1, e.0);
        return Json(ApiResponse::error("工单报表查询失败，请稍后再试"));
    }

    let query = Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"SELECT
            c.id,
            c.owner_id,
            COALESCE(u.nickname, '') AS owner_nickname,
            c.kind,
            c.category,
            c.subject,
            c.status,
            c.rating,
            COALESCE((SELECT MIN(e.created_at) FROM support_event e WHERE e.case_id = c.id), c.updated_at) AS created_at,
            c.updated_at,
            CASE WHEN c.status = 'resolved' THEN
                COALESCE(
                    (SELECT MAX(e.created_at) FROM support_event e WHERE e.case_id = c.id AND e.action IN ('resolve', 'approve', 'reject')),
                    c.updated_at
                )
            ELSE NULL END AS resolved_at
        FROM support_case c
        LEFT JOIN "user" u ON u.id = c.owner_id
        ORDER BY c.updated_at DESC, c.id DESC"#,
        vec![],
    );

    let rows = match SupportCaseRaw::find_by_statement(query)
        .all(&state.db)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("[stats] support_case 报表查询失败: {e}");
            return Json(ApiResponse::error("工单报表查询失败，请稍后再试"));
        }
    };

    let now = Local::now().naive_local();
    Json(ApiResponse::success(build_support_stats(rows, now)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(y: i32, m: u32, d: u32, h: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, 0, 0)
            .unwrap()
    }

    fn users3() -> Vec<(i32, String, String)> {
        vec![
            (1, "泠月".to_string(), "admin".to_string()),
            (2, "".to_string(), "user".to_string()),
            (3, "a".repeat(64), "user".to_string()), // 早期 nickname 默认取账号 ⇒ 哈希串
        ]
    }

    #[test]
    fn 展示名不显示哈希串() {
        assert_eq!(display_name(1, "泠月"), "泠月");
        assert_eq!(display_name(2, ""), "用户#2");
        assert_eq!(display_name(2, "   "), "用户#2");
        assert_eq!(display_name(3, &"a".repeat(64)), "用户#3");
        // 不是 64 位十六进制的一律照常显示（含大小写混排的短串）
        assert_eq!(display_name(4, "abc123"), "abc123");
        // 63 位十六进制不是哈希形态 ⇒ 照常显示（但要过超长截断）
        assert_eq!(display_name(5, &"a".repeat(63)), "a".repeat(MAX_NAME_CHARS));
        // 超长截断到 MAX_NAME_CHARS 字符（按字符不按字节）
        assert_eq!(
            display_name(6, &"喵".repeat(50)).chars().count(),
            MAX_NAME_CHARS
        );
        // 首尾空白不参与展示
        assert_eq!(display_name(7, "  泠月  "), "泠月");
    }

    #[test]
    fn 活动取会话与消息的较晚者() {
        let mut conv = HashMap::new();
        conv.insert(1, (2i64, Some(ts(2026, 9, 20, 10))));
        let mut msg = HashMap::new();
        msg.insert(1, (5i64, Some(ts(2026, 9, 21, 9))));
        // 用户 2 只有会话无消息，用户 3 什么都没有
        conv.insert(2, (1, Some(ts(2026, 1, 1, 0))));
        let rows = build_rows(users3(), &conv, &msg, &HashMap::new());

        let u1 = rows.iter().find(|r| r.id == 1).unwrap();
        assert_eq!(u1.messages, 5);
        assert_eq!(u1.conversations, 2);
        assert_eq!(u1.last_active, Some(ts(2026, 9, 21, 9))); // 消息更晚

        let u2 = rows.iter().find(|r| r.id == 2).unwrap();
        assert_eq!(u2.messages, 0);
        assert_eq!(u2.last_active, Some(ts(2026, 1, 1, 0))); // 无消息但会话算活动

        let u3 = rows.iter().find(|r| r.id == 3).unwrap();
        assert_eq!(u3.last_active, None); // 三者皆无 ⇒ None，不编造时间
    }

    #[test]
    fn 讨论算第三种活动() {
        let mut cmt = HashMap::new();
        cmt.insert(1, (4i64, Some(ts(2026, 9, 22, 8)))); // 比会话/消息都晚 ⇒ 取它
        cmt.insert(3, (1i64, Some(ts(2026, 5, 5, 5)))); // 用户 3 只发过讨论
        let mut conv = HashMap::new();
        conv.insert(1, (2i64, Some(ts(2026, 9, 20, 10))));
        let rows = build_rows(users3(), &conv, &HashMap::new(), &cmt);

        let u1 = rows.iter().find(|r| r.id == 1).unwrap();
        assert_eq!(u1.comments, 4);
        assert_eq!(u1.last_active, Some(ts(2026, 9, 22, 8))); // 讨论最晚

        let u3 = rows.iter().find(|r| r.id == 3).unwrap();
        assert_eq!(u3.comments, 1);
        assert_eq!(u3.messages, 0);
        assert_eq!(u3.last_active, Some(ts(2026, 5, 5, 5)));

        // 只发过讨论的用户也必须进明细（否则那一行会凭空消失）
        let names: Vec<i32> = listed(&rows).iter().map(|r| r.id).collect();
        assert!(names.contains(&3), "只发过讨论的用户要进明细: {names:?}");
        assert_eq!(
            listed(&rows).iter().find(|r| r.id == 3).unwrap().comments,
            1
        );
        // 什么都没做的那位照样不进（入选判据是"有活动"，不是"这个人存在"）
        assert!(!names.contains(&2), "零活动用户不进明细: {names:?}");
    }

    #[test]
    fn 排序与截断确定() {
        let mut msg = HashMap::new();
        msg.insert(1, (1i64, Some(ts(2026, 9, 21, 9))));
        msg.insert(2, (1, Some(ts(2026, 9, 21, 9))));
        // 消息数并列 → 会话数倒序 → 讨论数倒序 → id 升序
        let mut conv = HashMap::new();
        conv.insert(2, (3i64, None));
        conv.insert(1, (1, None));
        let rows = build_rows(users3(), &conv, &msg, &HashMap::new());
        let order: Vec<i32> = rows.iter().map(|r| r.id).collect();
        assert_eq!(order, vec![2, 1, 3]); // 2 会话多在前；3 无活动在末

        // 聊天口径全并列时，讨论数多的人排在前面（末位 tiebreaker）
        let mut cmt = HashMap::new();
        cmt.insert(3, (9i64, None));
        let rows = build_rows(users3(), &HashMap::new(), &HashMap::new(), &cmt);
        assert_eq!(rows[0].id, 3, "并列时讨论多者在前");
    }

    #[test]
    fn 只列有活动的人且有上限() {
        let rows = build_rows(users3(), &HashMap::new(), &HashMap::new(), &HashMap::new());
        assert!(
            listed(&rows).is_empty(),
            "零活动的用户不进明细（但仍在 totalUsers 里）"
        );

        let many: Vec<(i32, String, String)> = (0..80)
            .map(|i| (i, format!("u{i}"), "user".to_string()))
            .collect();
        let mut msg = HashMap::new();
        for i in 0..80 {
            msg.insert(i, (i as i64 + 1, Some(ts(2026, 9, 21, 9))));
        }
        let rows = build_rows(many, &HashMap::new(), &msg, &HashMap::new());
        assert_eq!(rows.len(), 80);
        assert_eq!(listed(&rows).len(), MAX_LISTED_USERS);
        assert_eq!(listed(&rows)[0].id, 79); // 消息最多者居首
    }

    #[test]
    fn 活跃计数按窗口且不受明细上限影响() {
        let many: Vec<(i32, String, String)> = (0..80)
            .map(|i| (i, format!("u{i}"), "user".to_string()))
            .collect();
        let mut msg = HashMap::new();
        // 前 40 人近 3 天有消息，后 40 人半年前有消息
        for i in 0..40 {
            msg.insert(i, (1i64, Some(ts(2026, 9, 19, 9))));
        }
        for i in 40..80 {
            msg.insert(i, (1i64, Some(ts(2026, 3, 1, 9))));
        }
        let rows = build_rows(many, &HashMap::new(), &msg, &HashMap::new());
        let now = ts(2026, 9, 21, 12);
        assert_eq!(active_since(&rows, now - chrono::Duration::days(7)), 40);
        assert_eq!(active_since(&rows, now - chrono::Duration::days(30)), 40);
        assert_eq!(active_since(&rows, now - chrono::Duration::days(365)), 80);
        // 明细只列 50 行，但活跃数是 40（两个口径独立）
        assert_eq!(listed(&rows).len(), MAX_LISTED_USERS);
    }

    #[test]
    fn 时间戳按本地钟面直出() {
        assert_eq!(format_ts(ts(2026, 9, 21, 14)), "2026-09-21 14:00");
    }

    #[test]
    fn 工单报表统计口径与趋势补零正确() {
        use chrono::TimeZone;
        let now_local = ts(2026, 12, 21, 20);
        let to_utc = |ndt: NaiveDateTime| {
            Local
                .from_local_datetime(&ndt)
                .single()
                .expect("valid local time")
                .with_timezone(&Utc)
        };
        let cases = vec![
            SupportCaseRaw {
                id: 1,
                owner_id: 10,
                owner_nickname: "访客A".into(),
                kind: "ticket".into(),
                category: Some("agent_feedback".into()),
                subject: "反馈一".into(),
                status: "resolved".into(),
                rating: Some(5),
                created_at: to_utc(ts(2026, 12, 20, 10)),
                updated_at: to_utc(ts(2026, 12, 21, 9)),
                resolved_at: Some(to_utc(ts(2026, 12, 21, 9))),
            },
            SupportCaseRaw {
                id: 2,
                owner_id: 11,
                owner_nickname: "".into(),
                kind: "question".into(),
                category: None,
                subject: "咨询二".into(),
                status: "waiting_staff".into(),
                rating: None,
                created_at: to_utc(ts(2026, 12, 21, 12)),
                updated_at: to_utc(ts(2026, 12, 21, 12)),
                resolved_at: None,
            },
            SupportCaseRaw {
                id: 3,
                owner_id: 12,
                owner_nickname: "访客C".into(),
                kind: "ticket".into(),
                category: Some("agent_feedback".into()),
                subject: "历史工单".into(),
                status: "resolved".into(),
                rating: Some(4),
                created_at: to_utc(ts(2026, 10, 1, 8)),
                updated_at: to_utc(ts(2026, 10, 2, 8)),
                resolved_at: Some(to_utc(ts(2026, 10, 2, 8))),
            },
        ];

        let report = build_support_stats(cases, now_local);
        assert_eq!(report.total_cases, 3);
        assert_eq!(report.open_cases, 1);
        assert_eq!(report.waiting_staff, 1);
        assert_eq!(report.waiting_user, 0);
        assert_eq!(report.resolved_cases, 2);
        assert_eq!(report.tickets_count, 2);
        assert_eq!(report.questions_count, 1);
        assert_eq!(report.cases_7d, 2);
        assert_eq!(report.cases_30d, 2);
        assert_eq!(report.rated_count, 2);
        assert_eq!(report.avg_rating, Some(4.5));
        assert_eq!(report.daily.len(), 30);
        assert_eq!(report.daily.last().unwrap().date, "2026-12-21");
        assert_eq!(report.daily.last().unwrap().created, 1);
        assert_eq!(report.daily.last().unwrap().resolved, 1);
        assert_eq!(report.category_counts[0].category, "agent_feedback");
        assert_eq!(report.category_counts[0].count, 2);
        assert_eq!(report.recent_cases[0].id, 2);
        assert_eq!(report.recent_cases[0].owner_name, "用户#11");
    }
}
