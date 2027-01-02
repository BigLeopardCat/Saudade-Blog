//! Unified PostgreSQL `domain_event` outbox + internal cursor feed (ADR-0041 & ADR-0042).
//!
//! Serves two downstream consumers from a single transactional event log:
//! 1. S4 incremental RAG indexer (`article.upserted`, `article.deleted`).
//! 2. ADR-0042 Autonomous Steward perception (`comment.created`, `quota_request.created`,
//!    `support_case.created`, `guestbook.created`, `user.registered`, etc.).

use axum::{
    extract::{OriginalUri, Query, State},
    http::{HeaderMap, Method, StatusCode},
    response::Response,
};
use sea_orm::{ConnectionTrait, DatabaseBackend, FromQueryResult, Statement, Value};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::routes::AppState;

use super::{envelope, rag_webhook};

pub const EV_ARTICLE_UPSERTED: &str = "article.upserted";
pub const EV_ARTICLE_DELETED: &str = "article.deleted";
pub const EV_COMMENT_CREATED: &str = "comment.created";
pub const EV_QUOTA_REQUEST_CREATED: &str = "quota_request.created";
pub const EV_SUPPORT_CASE_CREATED: &str = "support_case.created";
pub const EV_SUPPORT_CASE_ESCALATED: &str = "support_case.escalated";
pub const EV_SUPPORT_CASE_APPROVED: &str = "support_case.approved";
pub const EV_SUPPORT_CASE_REJECTED: &str = "support_case.rejected";
pub const EV_SUPPORT_CASE_RESOLVED: &str = "support_case.resolved";

/// Append a domain event into the PostgreSQL outbox inside any connection or transaction.
pub async fn record_checked<C: ConnectionTrait>(
    db: &C,
    event_type: &str,
    entity_type: &str,
    entity_id: i32,
    actor_uid: Option<i32>,
    payload: serde_json::Value,
) -> Result<(), sea_orm::DbErr> {
    let version = chrono::Utc::now().timestamp_millis();
    let payload_str = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
    let stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO domain_event (event_type, entity_type, entity_id, actor_uid, version, payload) \
         VALUES ($1, $2, $3, $4, $5, $6::jsonb)",
        [
            Value::from(event_type),
            Value::from(entity_type),
            Value::from(entity_id),
            Value::from(actor_uid),
            Value::from(version),
            Value::from(payload_str),
        ],
    );
    db.execute(stmt).await?;
    Ok(())
}

/// Append a domain event into the PostgreSQL outbox (accepts `&DatabaseConnection` or `&DatabaseTransaction`).
pub async fn record<C: ConnectionTrait>(
    db: &C,
    event_type: &str,
    entity_type: &str,
    entity_id: i32,
    actor_uid: Option<i32>,
    payload: serde_json::Value,
) {
    if let Err(err) =
        record_checked(db, event_type, entity_type, entity_id, actor_uid, payload).await
    {
        tracing::warn!(event_type, entity_id, error = %err, "failed to write domain_event");
    }
}

#[derive(Default, Deserialize)]
pub struct EventsFeedQuery {
    pub after_seq: Option<i64>,
    pub limit: Option<i64>,
    pub prefix: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DomainEventDto {
    pub seq: i64,
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: i32,
    pub actor_uid: Option<i32>,
    pub version: i64,
    pub payload: serde_json::Value,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct DomainEventFeed {
    pub items: Vec<DomainEventDto>,
    pub next_after_seq: i64,
    pub has_more: bool,
}

#[derive(FromQueryResult)]
struct EventRow {
    seq: i64,
    event_type: String,
    entity_type: String,
    entity_id: i32,
    actor_uid: Option<i32>,
    version: i64,
    payload: serde_json::Value,
    created_at: String,
}

fn valid_prefix(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 48
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

/// `GET /api/v1/internal/events?after_seq=0&limit=50&prefix=article.`
pub async fn list_events(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<EventsFeedQuery>,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/api/v1/internal/events");
    if !rag_webhook::verify_rag_request_signature(&headers, &Method::GET, path_and_query, b"") {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部同步凭据无效");
    }

    let after_seq = query.after_seq.unwrap_or(0).max(0);
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let fetch_limit = limit + 1;
    let prefix = query
        .prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(p) = prefix
        && !valid_prefix(p) {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_prefix",
                "事件前缀格式无效",
            );
        }

    let stmt = match prefix {
        Some(p) => Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT seq, event_type, entity_type, entity_id, actor_uid, version, payload, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at \
             FROM domain_event \
             WHERE seq > $1 AND event_type LIKE $2 \
             ORDER BY seq ASC LIMIT $3",
            [
                Value::from(after_seq),
                Value::from(format!("{p}%")),
                Value::from(fetch_limit),
            ],
        ),
        None => Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT seq, event_type, entity_type, entity_id, actor_uid, version, payload, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at \
             FROM domain_event \
             WHERE seq > $1 \
             ORDER BY seq ASC LIMIT $2",
            [Value::from(after_seq), Value::from(fetch_limit)],
        ),
    };

    let mut rows = match EventRow::find_by_statement(stmt).all(&state.db).await {
        Ok(r) => r,
        Err(err) => return envelope::db_err("domain_events_list", &err),
    };

    let has_more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next_after_seq = rows.last().map(|r| r.seq).unwrap_or(after_seq);
    let items = rows
        .into_iter()
        .map(|r| DomainEventDto {
            seq: r.seq,
            event_type: r.event_type,
            entity_type: r.entity_type,
            entity_id: r.entity_id,
            actor_uid: r.actor_uid,
            version: r.version,
            payload: r.payload,
            created_at: r.created_at,
        })
        .collect();

    envelope::ok(DomainEventFeed {
        items,
        next_after_seq,
        has_more,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_event_type_prefix() {
        assert!(valid_prefix("article."));
        assert!(valid_prefix("comment.created"));
        assert!(!valid_prefix(""));
        assert!(!valid_prefix("article%'; DROP TABLE--"));
    }
}
