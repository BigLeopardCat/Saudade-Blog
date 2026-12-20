//! Unified PostgreSQL `domain_event` outbox + internal cursor feed (ADR-0041 & ADR-0042).
//!
//! Serves two downstream consumers from a single transactional event log:
//! 1. S4 incremental RAG indexer (`article.upserted`, `article.deleted`).
//! 2. ADR-0042 Autonomous Steward perception (`comment.created`, `quota_request.created`,
//!    `support_case.created`, `guestbook.created`, `user.registered`, etc.).

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, FromQueryResult, Statement, Value,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::OnceCell;

use crate::routes::AppState;

use super::{envelope, rag_webhook};

static DOMAIN_EVENT_TABLE_READY: OnceCell<()> = OnceCell::const_new();

pub const EV_ARTICLE_UPSERTED: &str = "article.upserted";
pub const EV_ARTICLE_DELETED: &str = "article.deleted";
pub const EV_COMMENT_CREATED: &str = "comment.created";
pub const EV_QUOTA_REQUEST_CREATED: &str = "quota_request.created";
pub const EV_SUPPORT_CASE_CREATED: &str = "support_case.created";
pub const EV_SUPPORT_CASE_APPROVED: &str = "support_case.approved";
pub const EV_SUPPORT_CASE_REJECTED: &str = "support_case.rejected";
pub const EV_SUPPORT_CASE_RESOLVED: &str = "support_case.resolved";

pub async fn ensure_table(db: &DatabaseConnection) -> Result<(), sea_orm::DbErr> {
    DOMAIN_EVENT_TABLE_READY
        .get_or_try_init(|| async {
            let statements = [
                r#"
                CREATE TABLE IF NOT EXISTS domain_event (
                    seq         BIGSERIAL PRIMARY KEY,
                    event_type  TEXT NOT NULL,
                    entity_type TEXT NOT NULL,
                    entity_id   INTEGER NOT NULL,
                    actor_uid   INTEGER,
                    version     BIGINT NOT NULL DEFAULT 1,
                    payload     JSONB NOT NULL DEFAULT '{}'::jsonb,
                    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
                )
                "#,
                r#"
                CREATE INDEX IF NOT EXISTS domain_event_type_seq_idx
                    ON domain_event (event_type, seq ASC)
                "#,
            ];
            for ddl in statements {
                db.execute(Statement::from_string(DatabaseBackend::Postgres, ddl))
                    .await?;
            }
            Ok(())
        })
        .await
        .map(|_| ())
}

/// Append a domain event into the PostgreSQL outbox.
/// Best-effort wrapper for non-transactional sites: logs a warning instead of failing user requests.
pub async fn record(
    db: &DatabaseConnection,
    event_type: &str,
    entity_type: &str,
    entity_id: i32,
    actor_uid: Option<i32>,
    payload: serde_json::Value,
) {
    if let Err(err) = ensure_table(db).await {
        tracing::warn!(event_type, entity_id, error = %err, "failed to ensure domain_event table");
        return;
    }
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
    if let Err(err) = db.execute(stmt).await {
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
    Query(query): Query<EventsFeedQuery>,
) -> Response {
    if !rag_webhook::verify_internal_token(&headers) {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部同步凭据无效");
    }
    if let Err(err) = ensure_table(&state.db).await {
        return envelope::db_err("domain_events_ensure_table", &err);
    }

    let after_seq = query.after_seq.unwrap_or(0).max(0);
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let fetch_limit = limit + 1;
    let prefix = query
        .prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(p) = prefix {
        if !valid_prefix(p) {
            return envelope::err(StatusCode::BAD_REQUEST, "invalid_prefix", "事件前缀格式无效");
        }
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
