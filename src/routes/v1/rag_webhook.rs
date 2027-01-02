//! Event-driven RAG synchronization webhook + lightweight cursor export.
//!
//! Replaces full-table SHA-256 corpus exports with:
//! 1. Non-blocking HMAC-signed article change webhooks pushed to the Agent service.
//! 2. Cursor-based incremental article export (`GET /api/v1/internal/rag/articles`) for cold-start/backfill.

use aws_lc_rs::hmac;
use axum::{
    extract::{OriginalUri, Query, State},
    http::{HeaderMap, Method, StatusCode},
    response::Response,
};
use chrono::{NaiveDateTime, Utc};
use sea_orm::{ColumnTrait, Condition, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use crate::{
    entity::{category, note},
    routes::{notes::public_condition, AppState},
};

use super::{envelope, public::load_article_tags};

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RagEventKind {
    Upsert,
    Delete,
}

#[derive(Debug, Serialize)]
struct RagEventPayload {
    event: RagEventKind,
    article_id: i32,
    updated_at: String,
}

const MAX_INTERNAL_TIMESTAMP_SKEW_SECS: i64 = 60;
const MAX_INTERNAL_REPLAY_TTL_SECS: i64 = 65;
const MAX_INTERNAL_REPLAY_ENTRIES: usize = 8192;

fn internal_replay_cache() -> &'static Mutex<HashMap<[u8; 32], i64>> {
    static CACHE: OnceLock<Mutex<HashMap<[u8; 32], i64>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn record_verified_nonce(ts: &str, nonce: &str, tag: &[u8]) -> bool {
    let now = Utc::now().timestamp();
    let mut hasher = Sha256::new();
    hasher.update(ts.as_bytes());
    hasher.update(b"\n");
    hasher.update(nonce.as_bytes());
    hasher.update(b"\n");
    hasher.update(tag);
    let fingerprint: [u8; 32] = hasher.finalize().into();

    let Ok(mut guard) = internal_replay_cache().lock() else {
        return false;
    };
    if guard.len() >= 256 {
        let cutoff = now - MAX_INTERNAL_REPLAY_TTL_SECS;
        guard.retain(|_, seen_at| *seen_at >= cutoff);
    }
    if guard.contains_key(&fingerprint) {
        return false;
    }
    if guard.len() >= MAX_INTERNAL_REPLAY_ENTRIES {
        let cutoff = now - MAX_INTERNAL_REPLAY_TTL_SECS;
        guard.retain(|_, seen_at| *seen_at >= cutoff);
        if guard.len() >= MAX_INTERNAL_REPLAY_ENTRIES {
            return false;
        }
    }
    guard.insert(fingerprint, now);
    true
}

/// Compute lowercase hex HMAC-SHA256 using `aws-lc-rs`.
pub fn hmac_sha256_hex(secret: &[u8], message: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    hex::encode(hmac::sign(&key, message).as_ref())
}

fn env_secret(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn rag_webhook_secret() -> Option<String> {
    env_secret("RAG_WEBHOOK_SECRET")
}

fn mcp_mint_secret() -> Option<String> {
    env_secret("MCP_MINT_SECRET")
}

fn internal_message_secret() -> Option<String> {
    env_secret("INTERNAL_MESSAGE_SECRET")
}

fn run_settle_secret() -> Option<String> {
    env_secret("RUN_SETTLE_SECRET")
}

fn build_signed_payload(timestamp: &str, body: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(timestamp.len() + 1 + body.len());
    payload.extend_from_slice(timestamp.as_bytes());
    payload.push(b'.');
    payload.extend_from_slice(body);
    payload
}

fn build_signed_request_payload(
    timestamp: &str,
    nonce: &str,
    method: &str,
    path_and_query: &str,
    body: &[u8],
) -> Vec<u8> {
    let mut payload = Vec::with_capacity(
        timestamp.len() + nonce.len() + method.len() + path_and_query.len() + 4 + body.len(),
    );
    payload.extend_from_slice(timestamp.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(nonce.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(method.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(path_and_query.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(body);
    payload
}

fn valid_internal_nonce(raw: &str) -> bool {
    (16..=64).contains(&raw.len())
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn extract_signed_request_headers(headers: &HeaderMap) -> Option<(String, String, Vec<u8>)> {
    let ts_str = headers
        .get("x-internal-timestamp")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let ts = ts_str.parse::<i64>().ok()?;
    if (Utc::now().timestamp() - ts).abs() > MAX_INTERNAL_TIMESTAMP_SKEW_SECS {
        return None;
    }
    let nonce = headers
        .get("x-internal-nonce")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| valid_internal_nonce(s))?;
    let given_hex = headers
        .get("x-internal-signature")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .and_then(|s| s.strip_prefix("sha256="))
        .map(|s| s.trim().to_ascii_lowercase())?;
    let given_tag = hex::decode(&given_hex).ok()?;
    Some((ts_str.to_owned(), nonce.to_owned(), given_tag))
}

/// Verify endpoint-scoped `X-Internal-Timestamp` (±60s) + `X-Internal-Nonce` (single-use within
/// 65s) + `X-Internal-Signature` bound to `<timestamp>\n<nonce>\n<METHOD>\n<path_and_query>\n<body>`.
pub(super) fn verify_internal_request_signature_with_secret(
    headers: &HeaderMap,
    method: &axum::http::Method,
    path_and_query: &str,
    body: &[u8],
    secret: Option<String>,
) -> bool {
    let Some(secret) = secret else {
        return false;
    };
    let Some((ts_str, nonce, given_tag)) = extract_signed_request_headers(headers) else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let signed_payload =
        build_signed_request_payload(&ts_str, &nonce, method.as_str(), path_and_query, body);
    if hmac::verify(&key, &signed_payload, &given_tag).is_err() {
        return false;
    }
    record_verified_nonce(&ts_str, &nonce, &given_tag)
}

pub(super) fn verify_rag_request_signature(
    headers: &HeaderMap,
    method: &axum::http::Method,
    path_and_query: &str,
    body: &[u8],
) -> bool {
    verify_internal_request_signature_with_secret(
        headers,
        method,
        path_and_query,
        body,
        rag_webhook_secret(),
    )
}

pub(super) fn verify_internal_escalation_signature(
    headers: &HeaderMap,
    method: &axum::http::Method,
    path_and_query: &str,
    body: &[u8],
) -> bool {
    verify_internal_request_signature_with_secret(
        headers,
        method,
        path_and_query,
        body,
        internal_message_secret(),
    )
}

pub(super) fn verify_internal_message_signature(
    headers: &HeaderMap,
    method: &axum::http::Method,
    path_and_query: &str,
    body: &[u8],
) -> bool {
    verify_internal_request_signature_with_secret(
        headers,
        method,
        path_and_query,
        body,
        internal_message_secret(),
    )
}

pub(super) fn verify_mcp_mint_signature(
    headers: &HeaderMap,
    method: &axum::http::Method,
    path_and_query: &str,
    body: &[u8],
) -> bool {
    verify_internal_request_signature_with_secret(
        headers,
        method,
        path_and_query,
        body,
        mcp_mint_secret(),
    )
}

pub(super) fn verify_run_settle_signature(
    headers: &HeaderMap,
    method: &axum::http::Method,
    path_and_query: &str,
    body: &[u8],
) -> bool {
    verify_internal_request_signature_with_secret(
        headers,
        method,
        path_and_query,
        body,
        run_settle_secret(),
    )
}

fn agent_internal_base() -> Option<String> {
    let explicit = std::env::var("AGENT_INTERNAL_BASE")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty());
    explicit.or_else(|| {
        let base = crate::ai_services::agent_base_url();
        (!base.is_empty()).then_some(base)
    })
}

/// Persist article change to `domain_event` outbox AND fire non-blocking RAG webhook.
pub async fn emit_article_change(
    db: &sea_orm::DatabaseConnection,
    event: RagEventKind,
    article_id: i32,
    updated_at: NaiveDateTime,
) {
    let ev_type = match event {
        RagEventKind::Upsert => super::domain_events::EV_ARTICLE_UPSERTED,
        RagEventKind::Delete => super::domain_events::EV_ARTICLE_DELETED,
    };
    super::domain_events::record(
        db,
        ev_type,
        "article",
        article_id,
        None,
        serde_json::json!({
            "updated_at": updated_at.format("%Y-%m-%dT%H:%M:%S+08:00").to_string(),
        }),
    )
    .await;
    notify_article_change(event, article_id, updated_at);
}

/// Fire-and-forget notification after an article mutation commits.
/// Never blocks the HTTP response if the Agent service is restarting or disabled.
pub fn notify_article_change(event: RagEventKind, article_id: i32, updated_at: NaiveDateTime) {
    let (Some(base), Some(secret)) = (agent_internal_base(), rag_webhook_secret()) else {
        return;
    };
    let payload = RagEventPayload {
        event,
        article_id,
        updated_at: updated_at.format("%Y-%m-%dT%H:%M:%S+08:00").to_string(),
    };
    let Ok(body) = serde_json::to_vec(&payload) else {
        return;
    };
    let url = format!("{base}/internal/v1/rag/events");

    tokio::spawn(async move {
        static WEBHOOK_HTTP: std::sync::LazyLock<reqwest::Client> =
            std::sync::LazyLock::new(|| {
                reqwest::Client::builder()
                    .timeout(Duration::from_secs(3))
                    .build()
                    .unwrap_or_else(|_| reqwest::Client::new())
            });
        let client = &*WEBHOOK_HTTP;
        let backoffs_ms = [0u64, 500, 1500];
        for (attempt, delay_ms) in backoffs_ms.iter().enumerate() {
            if *delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(*delay_ms)).await;
            }
            let ts = Utc::now().timestamp().to_string();
            let signed_payload = build_signed_payload(&ts, &body);
            let signature = format!(
                "sha256={}",
                hmac_sha256_hex(secret.as_bytes(), &signed_payload)
            );
            match client
                .post(&url)
                .header("Content-Type", "application/json")
                .header("X-Internal-Timestamp", ts)
                .header("X-Internal-Signature", signature)
                .body(body.clone())
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    tracing::debug!(
                        article_id,
                        attempt = attempt + 1,
                        "RAG incremental webhook delivered"
                    );
                    return;
                }
                Ok(resp) if resp.status().is_client_error() => {
                    tracing::warn!(
                        article_id,
                        status = %resp.status(),
                        "RAG incremental webhook rejected with 4xx; stopping retries"
                    );
                    return;
                }
                Ok(resp) => {
                    tracing::warn!(
                        article_id,
                        attempt = attempt + 1,
                        status = %resp.status(),
                        "RAG incremental webhook returned non-success status"
                    );
                }
                Err(error) => {
                    tracing::warn!(
                        article_id,
                        attempt = attempt + 1,
                        error = %error,
                        "RAG incremental webhook delivery failed"
                    );
                }
            }
        }
    });
}

#[derive(Default, Deserialize)]
pub struct IncrementalRagQuery {
    pub updated_after: Option<String>,
    pub after_id: Option<i32>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct RagArticleItem {
    pub id: i32,
    pub title: String,
    pub summary: String,
    pub content: String,
    pub category_id: Option<i32>,
    pub category_name: Option<String>,
    pub tags: Vec<String>,
    pub updated_at: String,
}

#[derive(Serialize)]
pub struct RagExportPage {
    pub items: Vec<RagArticleItem>,
    pub next_updated_after: Option<String>,
    pub next_after_id: Option<i32>,
    pub has_more: bool,
}

/// `GET /api/v1/internal/rag/articles` — lightweight cursor export without full-table hashing.
pub async fn export_incremental(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(query): Query<IncrementalRagQuery>,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/api/v1/internal/rag/articles");
    if !verify_rag_request_signature(&headers, &Method::GET, path_and_query, b"") {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部同步凭据无效");
    }

    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let after_id = query.after_id.unwrap_or(0).max(0);
    let updated_after = match query
        .updated_after
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match parse_naive_timestamp(raw) {
            Some(ts) => Some(ts),
            None => {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_cursor",
                    "updated_after 时间格式无效，请使用 ISO-8601 格式",
                );
            }
        },
        None => None,
    };

    let mut select = note::Entity::find().filter(public_condition());
    if let Some(ts) = updated_after {
        select = select.filter(
            Condition::any().add(note::Column::UpdatedAt.gt(ts)).add(
                Condition::all()
                    .add(note::Column::UpdatedAt.eq(ts))
                    .add(note::Column::Id.gt(after_id)),
            ),
        );
    } else if after_id > 0 {
        select = select.filter(note::Column::Id.gt(after_id));
    }

    let mut rows = match select
        .order_by_asc(note::Column::UpdatedAt)
        .order_by_asc(note::Column::Id)
        .limit(limit + 1)
        .all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(error) => return envelope::db_err("rag_incremental_export", &error),
    };

    let has_more = rows.len() > limit as usize;
    rows.truncate(limit as usize);

    let note_ids: Vec<i32> = rows.iter().map(|n| n.id).collect();
    let tag_map = match load_article_tags(&state.db, &note_ids).await {
        Ok(map) => map,
        Err(error) => return envelope::db_err("rag_incremental_tags", &error),
    };

    let cat_map: HashMap<i32, String> = match category::Entity::find().all(&state.db).await {
        Ok(cats) => cats.into_iter().map(|c| (c.id, c.name)).collect(),
        Err(error) => return envelope::db_err("rag_incremental_categories", &error),
    };

    let (next_updated_after, next_after_id) = if has_more {
        rows.last()
            .map(|last| {
                (
                    Some(last.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string()),
                    Some(last.id),
                )
            })
            .unwrap_or((None, None))
    } else {
        (None, None)
    };

    let items = rows
        .into_iter()
        .map(|n| {
            let summary = super::public::article_summary(&n.description, &n.content);
            let category_name = n.category_id.and_then(|id| cat_map.get(&id).cloned());
            let tags = tag_map.get(&n.id).cloned().unwrap_or_default();
            RagArticleItem {
                id: n.id,
                title: n.title,
                summary,
                content: n.content,
                category_id: n.category_id,
                category_name,
                tags,
                updated_at: n.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
            }
        })
        .collect();

    envelope::ok(RagExportPage {
        items,
        next_updated_after,
        next_after_id,
        has_more,
    })
}

fn parse_naive_timestamp(raw: &str) -> Option<NaiveDateTime> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.naive_local())
        .or_else(|| NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S").ok())
        .or_else(|| NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S").ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha256_matches_rfc4231_vector_1() {
        // RFC 4231 Test Case 1: key = 0x0b * 20, data = "Hi There"
        let key = [0x0bu8; 20];
        let digest = hmac_sha256_hex(&key, b"Hi There");
        assert_eq!(
            digest,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn internal_request_signature_binds_method_path_nonce_and_blocks_replay() {
        let secret = "e91a5420bc3f4711906a1d88f274c310".to_string();
        let path_q = "/api/v1/internal/escalations/91/auto-approve";
        let body = br#"{"version":1,"note":"ok"}"#;
        let now_ts = Utc::now().timestamp();
        let ts = now_ts.to_string();
        let nonce = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
        let sig = format!(
            "sha256={}",
            hmac_sha256_hex(
                secret.as_bytes(),
                &build_signed_request_payload(&ts, nonce, "POST", path_q, body),
            )
        );
        let mut headers = HeaderMap::new();
        headers.insert("x-internal-timestamp", ts.parse().unwrap());
        headers.insert("x-internal-nonce", nonce.parse().unwrap());
        headers.insert("x-internal-signature", sig.parse().unwrap());

        // Wrong method / path / body fail BEFORE recording nonce.
        assert!(!verify_internal_request_signature_with_secret(
            &headers,
            &axum::http::Method::GET,
            path_q,
            body,
            Some(secret.clone()),
        ));
        assert!(!verify_internal_request_signature_with_secret(
            &headers,
            &axum::http::Method::POST,
            "/api/v1/internal/escalations/92/auto-approve",
            body,
            Some(secret.clone()),
        ));
        assert!(!verify_internal_request_signature_with_secret(
            &headers,
            &axum::http::Method::POST,
            path_q,
            br#"{"version":2,"note":"ok"}"#,
            Some(secret.clone()),
        ));

        // First valid presentation succeeds.
        assert!(verify_internal_request_signature_with_secret(
            &headers,
            &axum::http::Method::POST,
            path_q,
            body,
            Some(secret.clone()),
        ));
        // Immediate replay within ±60s is rejected by the nonce replay cache.
        assert!(!verify_internal_request_signature_with_secret(
            &headers,
            &axum::http::Method::POST,
            path_q,
            body,
            Some(secret.clone()),
        ));

        // Missing nonce rejected.
        let mut no_nonce = HeaderMap::new();
        no_nonce.insert("x-internal-timestamp", ts.parse().unwrap());
        no_nonce.insert("x-internal-signature", sig.parse().unwrap());
        assert!(!verify_internal_request_signature_with_secret(
            &no_nonce,
            &axum::http::Method::POST,
            path_q,
            body,
            Some(secret.clone()),
        ));

        // Stale timestamp (>60s) rejected even with fresh nonce and valid HMAC.
        let stale_ts = (now_ts - 120).to_string();
        let stale_nonce = "11223344556677889900aabbccddeeff";
        let stale_sig = format!(
            "sha256={}",
            hmac_sha256_hex(
                secret.as_bytes(),
                &build_signed_request_payload(&stale_ts, stale_nonce, "POST", path_q, body),
            )
        );
        let mut stale_headers = HeaderMap::new();
        stale_headers.insert("x-internal-timestamp", stale_ts.parse().unwrap());
        stale_headers.insert("x-internal-nonce", stale_nonce.parse().unwrap());
        stale_headers.insert("x-internal-signature", stale_sig.parse().unwrap());
        assert!(!verify_internal_request_signature_with_secret(
            &stale_headers,
            &axum::http::Method::POST,
            path_q,
            body,
            Some(secret),
        ));
    }
}
