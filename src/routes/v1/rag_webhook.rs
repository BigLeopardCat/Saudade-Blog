//! Event-driven RAG synchronization webhook + lightweight cursor export.
//!
//! Replaces full-table SHA-256 corpus exports with:
//! 1. Non-blocking HMAC-signed article change webhooks pushed to the Agent service.
//! 2. Cursor-based incremental article export (`GET /api/v1/internal/rag/articles`) for cold-start/backfill.

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono::NaiveDateTime;
use sea_orm::{
    ColumnTrait, Condition, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Arc, time::Duration};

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

/// Standard RFC 2104 HMAC-SHA256 implemented directly over `sha2::Sha256`.
pub fn hmac_sha256_hex(secret: &[u8], message: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let mut key_block = [0u8; BLOCK_SIZE];
    if secret.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(secret);
        key_block[..hashed.len()].copy_from_slice(&hashed);
    } else {
        key_block[..secret.len()].copy_from_slice(secret);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    hex::encode(outer.finalize())
}

fn webhook_secret() -> Option<String> {
    std::env::var("RAG_WEBHOOK_SECRET")
        .ok()
        .or_else(|| std::env::var("AGENT_ASSERTION_SECRET").ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Verify `X-Internal-Signature: sha256=<hex>` in constant time over SHA-256 digests.
pub(super) fn verify_internal_signature(headers: &HeaderMap, body: &[u8]) -> bool {
    let Some(secret) = webhook_secret() else {
        return false;
    };
    let Some(given) = headers
        .get("x-internal-signature")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .and_then(|s| s.strip_prefix("sha256="))
        .map(|s| s.trim().to_ascii_lowercase())
    else {
        return false;
    };
    if given.len() != 64 || !given.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let expected = hmac_sha256_hex(secret.as_bytes(), body);
    Sha256::digest(given.as_bytes()) == Sha256::digest(expected.as_bytes())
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
    let (Some(base), Some(secret)) = (agent_internal_base(), webhook_secret()) else {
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
    let signature = format!("sha256={}", hmac_sha256_hex(secret.as_bytes(), &body));
    let url = format!("{base}/internal/v1/rag/events");

    tokio::spawn(async move {
        let client = match reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
        {
            Ok(c) => c,
            Err(error) => {
                tracing::warn!(error = %error, "failed to build RAG webhook HTTP client");
                return;
            }
        };
        match client
            .post(&url)
            .header("Content-Type", "application/json")
            .header("X-Internal-Signature", signature)
            .body(body)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                tracing::debug!(article_id, "RAG incremental webhook delivered");
            }
            Ok(resp) => {
                tracing::warn!(
                    article_id,
                    status = %resp.status(),
                    "RAG incremental webhook returned non-success status"
                );
            }
            Err(error) => {
                tracing::warn!(article_id, error = %error, "RAG incremental webhook delivery failed");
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

pub(super) fn verify_internal_token(headers: &HeaderMap) -> bool {
    let Some(expected) = webhook_secret() else {
        return false;
    };
    let Some(given) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
    else {
        return false;
    };
    // Constant-time equality over fixed-length SHA-256 digests.
    Sha256::digest(given.as_bytes()) == Sha256::digest(expected.as_bytes())
}

/// `GET /api/v1/internal/rag/articles` — lightweight cursor export without full-table hashing.
pub async fn export_incremental(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<IncrementalRagQuery>,
) -> Response {
    if !verify_internal_token(&headers) {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部同步凭据无效");
    }

    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let after_id = query.after_id.unwrap_or(0).max(0);
    let updated_after = match query.updated_after.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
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
            Condition::any()
                .add(note::Column::UpdatedAt.gt(ts))
                .add(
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
}
