//! Generic `Idempotency-Key` protection for `/api/v1/*` write endpoints.
//!
//! Replaces bespoke `*-actions/prepare` endpoints with standard HTTP idempotency:
//! keys are scoped to `(actor_id, method, path, key)`, verified against the canonical
//! request SHA-256 hash, and replay the exact original response on retry.

use axum::{
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, FromQueryResult, Statement,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

use super::envelope;

pub const HEADER_NAME: &str = "idempotency-key";
pub const IDEMPOTENCY_TTL_DAYS: i32 = 7;

#[derive(Debug, Clone)]
pub struct IdempotencyContext {
    pub actor_id: i32,
    pub method: &'static str,
    pub path: String,
    pub key: String,
    pub request_hash: String,
}

#[derive(FromQueryResult)]
struct StoredRecord {
    request_hash: String,
    status_code: i16,
    response_body: String,
}

/// Parse and validate an optional `Idempotency-Key` header.
///
/// Returns `Ok(None)` when absent, `Err(Response)` when malformed.
pub fn parse_key(headers: &HeaderMap) -> Result<Option<String>, Box<Response>> {
    let Some(raw) = headers.get(HEADER_NAME) else {
        return Ok(None);
    };
    let Ok(text) = raw.to_str() else {
        return Err(Box::new(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_idempotency_key",
            "Idempotency-Key 必须为 ASCII 字符串",
        )));
    };
    let key = text.trim();
    if !is_valid_key(key) {
        return Err(Box::new(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_idempotency_key",
            "Idempotency-Key 长度须在 8 到 128 之间，仅含可见 ASCII 字符",
        )));
    }
    Ok(Some(key.to_owned()))
}

pub fn is_valid_key(key: &str) -> bool {
    (8..=128).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

pub fn hash_payload<T: Serialize>(payload: &T) -> String {
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    hex::encode(Sha256::digest(bytes))
}

/// Execute a write operation with optional `Idempotency-Key` deduplication.
///
/// When `key` is `None`, runs `operation` directly.
/// When `key` is `Some`, checks `api_idempotency_key` first:
/// - Same key + same payload hash -> replays cached status & JSON with `idempotent_replay: true`.
/// - Same key + different payload hash -> returns `409 Conflict`.
/// - New key -> executes `operation`; if `2xx`, stores the serialized body for future replay.
pub async fn run_idempotent<T, F, Fut>(
    db: &DatabaseConnection,
    ctx: Option<IdempotencyContext>,
    operation: F,
) -> Response
where
    T: Serialize,
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<(StatusCode, T), Response>>,
{
    let Some(ctx) = ctx else {
        return match operation().await {
            Ok((status, data)) => build_json_response(status, &data, None),
            Err(resp) => resp,
        };
    };

    match claim_in_progress(db, &ctx).await {
        Ok(true) => {}
        Ok(false) => match lookup(db, &ctx).await {
            Ok(Some(existing)) => {
                if existing.request_hash != ctx.request_hash {
                    return envelope::err(
                        StatusCode::CONFLICT,
                        "idempotency_conflict",
                        "相同的 Idempotency-Key 不能用于不同参数的请求",
                    );
                }
                if existing.status_code == 0 {
                    return envelope::err(
                        StatusCode::CONFLICT,
                        "idempotency_in_progress",
                        "相同的 Idempotency-Key 请求正在处理中，请稍后重试",
                    );
                }
                return replay_response(existing.status_code, &existing.response_body);
            }
            Ok(None) => {
                return envelope::err(
                    StatusCode::CONFLICT,
                    "idempotency_in_progress",
                    "相同的 Idempotency-Key 请求正在处理中，请稍后重试",
                );
            }
            Err(error) => return envelope::db_err("idempotency_lookup", &error),
        },
        Err(error) => return envelope::db_err("idempotency_claim", &error),
    }

    match operation().await {
        Ok((status, data)) => {
            let body = serde_json::to_string(&envelope::V1Success {
                data: &data,
                meta: None,
            })
            .unwrap_or_else(|_| "{}".to_owned());

            if status.is_success() {
                if let Err(error) = complete_claim(db, &ctx, status.as_u16() as i16, &body).await {
                    tracing::warn!(
                        actor_id = ctx.actor_id,
                        path = %ctx.path,
                        error = %error,
                        "failed to finalize idempotency record after successful write"
                    );
                }
            } else {
                let _ = release_claim(db, &ctx).await;
            }
            raw_json_response(status, body)
        }
        Err(resp) => {
            let _ = release_claim(db, &ctx).await;
            resp
        }
    }
}

fn build_json_response<T: Serialize>(
    status: StatusCode,
    data: &T,
    replay: Option<bool>,
) -> Response {
    let meta = replay.map(|flag| envelope::V1Meta {
        idempotent_replay: Some(flag),
        ..Default::default()
    });
    let body = serde_json::to_string(&envelope::V1Success { data, meta })
        .unwrap_or_else(|_| "{}".to_owned());
    raw_json_response(status, body)
}

fn replay_response(status_code: i16, body: &str) -> Response {
    let status = StatusCode::from_u16(status_code as u16).unwrap_or(StatusCode::OK);
    let patched = match serde_json::from_str::<serde_json::Value>(body) {
        Ok(mut val) => {
            if let Some(obj) = val.as_object_mut() {
                let meta = obj.entry("meta").or_insert_with(|| serde_json::json!({}));
                if let Some(m) = meta.as_object_mut() {
                    m.insert(
                        "idempotent_replay".to_owned(),
                        serde_json::Value::Bool(true),
                    );
                }
            }
            serde_json::to_string(&val).unwrap_or_else(|_| body.to_owned())
        }
        Err(_) => body.to_owned(),
    };
    raw_json_response(status, patched)
}

fn raw_json_response(status: StatusCode, body: String) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        body,
    )
        .into_response()
}

async fn lookup(
    db: &DatabaseConnection,
    ctx: &IdempotencyContext,
) -> Result<Option<StoredRecord>, DbErr> {
    StoredRecord::find_by_statement(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT request_hash, status_code, response_body \
         FROM api_idempotency_key \
         WHERE actor_id = $1 AND method = $2 AND path = $3 AND idempotency_key = $4 \
           AND created_at >= LOCALTIMESTAMP - make_interval(days => $5)",
        vec![
            ctx.actor_id.into(),
            ctx.method.into(),
            ctx.path.clone().into(),
            ctx.key.clone().into(),
            IDEMPOTENCY_TTL_DAYS.into(),
        ],
    ))
    .one(db)
    .await
}

async fn claim_in_progress(
    db: &DatabaseConnection,
    ctx: &IdempotencyContext,
) -> Result<bool, DbErr> {
    let res = db
        .execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO api_idempotency_key \
             (actor_id, method, path, idempotency_key, request_hash, status_code, response_body, created_at) \
             VALUES ($1, $2, $3, $4, $5, 0, '', LOCALTIMESTAMP) \
             ON CONFLICT (actor_id, method, path, idempotency_key) DO UPDATE \
             SET request_hash = EXCLUDED.request_hash, \
                 status_code = 0, \
                 response_body = '', \
                 created_at = LOCALTIMESTAMP \
             WHERE api_idempotency_key.created_at < LOCALTIMESTAMP - make_interval(days => $6) \
                OR (api_idempotency_key.status_code = 0 \
                    AND api_idempotency_key.created_at < LOCALTIMESTAMP - interval '2 minutes')",
            vec![
                ctx.actor_id.into(),
                ctx.method.into(),
                ctx.path.clone().into(),
                ctx.key.clone().into(),
                ctx.request_hash.clone().into(),
                IDEMPOTENCY_TTL_DAYS.into(),
            ],
        ))
        .await?;
    Ok(res.rows_affected() > 0)
}

async fn complete_claim(
    db: &DatabaseConnection,
    ctx: &IdempotencyContext,
    status_code: i16,
    body: &str,
) -> Result<(), DbErr> {
    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE api_idempotency_key \
         SET status_code = $1, response_body = $2, created_at = LOCALTIMESTAMP \
         WHERE actor_id = $3 AND method = $4 AND path = $5 AND idempotency_key = $6 \
           AND request_hash = $7 AND status_code = 0",
        vec![
            status_code.into(),
            body.into(),
            ctx.actor_id.into(),
            ctx.method.into(),
            ctx.path.clone().into(),
            ctx.key.clone().into(),
            ctx.request_hash.clone().into(),
        ],
    ))
    .await?;
    Ok(())
}

async fn release_claim(db: &DatabaseConnection, ctx: &IdempotencyContext) -> Result<(), DbErr> {
    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "DELETE FROM api_idempotency_key \
         WHERE actor_id = $1 AND method = $2 AND path = $3 AND idempotency_key = $4 \
           AND status_code = 0",
        vec![
            ctx.actor_id.into(),
            ctx.method.into(),
            ctx.path.clone().into(),
            ctx.key.clone().into(),
        ],
    ))
    .await?;
    Ok(())
}

/// Delete expired `api_idempotency_key` rows older than `keep_days` using the created_at index.
pub async fn prune_expired(db: &DatabaseConnection, keep_days: i32) -> Result<u64, DbErr> {
    let res = db
        .execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "DELETE FROM api_idempotency_key \
             WHERE created_at < LOCALTIMESTAMP - make_interval(days => $1)",
            vec![keep_days.max(1).into()],
        ))
        .await?;
    Ok(res.rows_affected())
}

/// Spawn a lightweight background loop pruning expired idempotency records every 6 hours.
pub fn start_cleanup(db: DatabaseConnection) {
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(Duration::from_secs(6 * 3600));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticks.tick().await;
            match prune_expired(&db, IDEMPOTENCY_TTL_DAYS).await {
                Ok(0) => {}
                Ok(deleted) => {
                    tracing::info!(
                        deleted,
                        ttl_days = IDEMPOTENCY_TTL_DAYS,
                        "pruned expired api_idempotency_key rows"
                    );
                }
                Err(error) => {
                    tracing::warn!(%error, "failed to prune expired api_idempotency_key rows");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_idempotency_key_bounds() {
        assert!(!is_valid_key("short"));
        assert!(is_valid_key("12345678"));
        assert!(is_valid_key("op-550e8400-e29b-41d4-a716-446655440000"));
        assert!(!is_valid_key("bad key with spaces"));
        assert!(!is_valid_key(&"a".repeat(129)));
    }

    #[test]
    fn hashes_payload_deterministically() {
        let a = hash_payload(&serde_json::json!({"id": 42, "action": "pin"}));
        let b = hash_payload(&serde_json::json!({"id": 42, "action": "pin"}));
        let c = hash_payload(&serde_json::json!({"id": 42, "action": "delete"}));
        assert_eq!(a.len(), 64);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
