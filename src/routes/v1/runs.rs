//! Thin Rust gateway for ADR-0041 Agent-side Run runtime (`/api/v1/chat/runs*`).
//!
//! Responsibilities narrowed strictly to:
//! 1. Caller authentication & conversation ownership checks.
//! 2. Short-lived `X-Agent-Assertion` signing and zero-buffered SSE proxying.
//! 3. Quota reservation on run creation and idempotent commit/refund on settlement callback.

use async_stream::stream;
use axum::{
    Json,
    body::Bytes,
    extract::{OriginalUri, Path, Query, State},
    http::{HeaderMap, Method, StatusCode},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use eventsource_stream::Eventsource;
use futures::StreamExt;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseBackend, DatabaseConnection, EntityTrait,
    FromQueryResult, QueryFilter, QueryOrder, QuerySelect, Statement, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::{
    convert::Infallible,
    sync::{Arc, LazyLock},
    time::Duration,
};

use crate::{
    auth_jwt,
    entity::{chat_history, conversation, user},
    quota,
    routes::{AppState, conversation::resolve_conversation_id},
};

use super::{
    auth::{now_local, require_user},
    envelope, rag_webhook,
};

const UPSTREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(150);
const UPSTREAM_JSON_TIMEOUT: Duration = Duration::from_secs(20);

static RUN_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .no_proxy()
        .build()
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, "failed to build pooled v2.1 run HTTP client");
            reqwest::Client::new()
        })
});

fn agent_base_url() -> String {
    std::env::var("AGENT_INTERNAL_BASE")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(crate::ai_services::agent_base_url)
}

#[derive(Deserialize)]
pub struct CreateChatRunRequest {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub conversation_id: Option<i32>,
    #[serde(default)]
    pub client_turn_id: Option<String>,
    #[serde(default)]
    pub multitask_strategy: Option<String>,
    #[serde(default)]
    pub page_context: Option<serde_json::Value>,
    #[serde(default)]
    pub images: Option<Vec<String>>,
    #[serde(default)]
    pub session_allow: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize)]
pub struct ResumeChatRunRequest {
    pub proposal_id: String,
    pub decision: String,
    #[serde(default)]
    pub feedback: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_action: Option<serde_json::Value>,
}

#[derive(Deserialize, Serialize)]
pub struct RewindConversationRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_turn_id: Option<String>,
}

#[derive(Default, Deserialize)]
pub struct RunEventsQuery {
    pub after: Option<i64>,
}

#[derive(Default, Deserialize)]
pub struct ListMessagesQuery {
    pub before: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Deserialize)]
pub struct SettleRunPayload {
    pub outcome: String,
    #[serde(default)]
    pub conversation_id: i32,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub reply: String,
}

#[derive(FromQueryResult)]
struct SettledRow {
    user_id: i32,
    conversation_id: i32,
    reserved: bool,
}

fn parse_conversation_from_thread_id(thread_id: &str) -> Option<i32> {
    let (_, cid_part) = thread_id.split_once(":c")?;
    cid_part.parse::<i32>().ok().filter(|&cid| cid > 0)
}

fn valid_run_id(run_id: &str) -> bool {
    let s = run_id.trim();
    (4..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

async fn sign_assertion(
    db: &DatabaseConnection,
    actor: &super::auth::Actor,
) -> Result<String, Response> {
    let assertion = auth_jwt::create_chat_assertion(
        db,
        actor.id,
        Some(actor.role.as_str()),
        actor.token_version,
    )
    .await;
    if assertion.is_empty() {
        return Err(envelope::err(
            StatusCode::SERVICE_UNAVAILABLE,
            "assertion_unavailable",
            "无法签发 Agent 身份断言，请检查服务端配置",
        ));
    }
    Ok(assertion)
}

async fn touch_conversation<C: ConnectionTrait>(
    db: &C,
    conversation_id: i32,
    first_text: Option<&str>,
) {
    let now = now_local();
    let _ = conversation::Entity::update_many()
        .col_expr(
            conversation::Column::UpdatedAt,
            sea_orm::sea_query::Expr::value(now),
        )
        .filter(conversation::Column::Id.eq(conversation_id))
        .exec(db)
        .await;
    if let Some(raw) = first_text {
        let title: String = raw.trim().chars().take(40).collect();
        if !title.is_empty() {
            let _ = conversation::Entity::update_many()
                .col_expr(
                    conversation::Column::Title,
                    sea_orm::sea_query::Expr::value(title),
                )
                .filter(conversation::Column::Id.eq(conversation_id))
                .filter(conversation::Column::Title.is_null())
                .exec(db)
                .await;
        }
    }
}

async fn record_quota_reservation(
    db: &DatabaseConnection,
    run_id: &str,
    user_id: i32,
    conversation_id: i32,
    reserved: bool,
) -> Result<(), sea_orm::DbErr> {
    let stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO chat_run_quota_settlement (run_id, user_id, conversation_id, reserved, status) \
         VALUES ($1, $2, $3, $4, 'pending') ON CONFLICT (run_id) DO NOTHING",
        [
            run_id.into(),
            user_id.into(),
            conversation_id.into(),
            reserved.into(),
        ],
    );
    db.execute(stmt).await?;
    Ok(())
}

async fn forward_json_response(upstream: reqwest::Response) -> Response {
    let status =
        StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let body = upstream.bytes().await.unwrap_or_default();
    (
        status,
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}

/// `POST /api/v1/chat/runs`
pub async fn create_run(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<CreateChatRunRequest>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let text = req.message.trim().to_owned();
    if text.chars().count() > 8000 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "message_too_long",
            "单条消息不能超过 8000 字",
        );
    }
    if let Some(ref pc) = req.page_context
        && serde_json::to_string(pc)
            .map(|s| s.len())
            .unwrap_or(usize::MAX)
            > 16 * 1024
    {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "page_context_too_large",
            "页面上下文过大",
        );
    }
    let images = match super::chat::validate_chat_images(req.images.as_deref()) {
        Ok(imgs) => imgs,
        Err(msg) => return envelope::err(StatusCode::BAD_REQUEST, "invalid_images", msg),
    };
    if text.is_empty() && images.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_message", "消息内容不能为空");
    }

    let conversation_id =
        match resolve_conversation_id(&state.db, actor.id, req.conversation_id, true).await {
            Ok(Some(cid)) => cid,
            Ok(None) => {
                return envelope::err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "conversation_create_failed",
                    "会话创建失败，请稍后重试",
                );
            }
            Err(()) => {
                return envelope::err(
                    StatusCode::NOT_FOUND,
                    "conversation_not_found",
                    "会话不存在",
                );
            }
        };

    let mut reserved_quota = false;
    if !quota::is_unlimited(Some(actor.role.as_str())) {
        let limit = quota::limit();
        match quota::try_consume(&state.db, actor.id, limit).await {
            quota::ConsumeOutcome::Consumed => reserved_quota = true,
            quota::ConsumeOutcome::Exhausted => {
                return envelope::err(
                    StatusCode::TOO_MANY_REQUESTS,
                    "quota_exhausted",
                    "当前账号对话额度已用完，请联系管理员重置",
                );
            }
            quota::ConsumeOutcome::Degraded => {}
        }
    }

    let assertion = match sign_assertion(&state.db, &actor).await {
        Ok(tok) => tok,
        Err(resp) => {
            if reserved_quota {
                quota::try_refund(&state.db, actor.id).await;
            }
            return resp;
        }
    };

    let thread_id = format!("u{}:c{}", actor.id, conversation_id);
    let url = format!("{}/v1/threads/{}/runs", agent_base_url(), thread_id);
    let page_context = super::chat::enrich_page_context(req.page_context, &headers).await;
    let chat_quota = super::chat::build_quota_fact(&actor, reserved_quota);
    let image_count = images.len();
    let turn_id = req
        .client_turn_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .map(ToOwned::to_owned);
    let approval_policy = super::chat_preferences::load_user_approval_policy(
        &state.db,
        &actor,
        req.session_allow.as_deref(),
    )
    .await;
    let mut upstream_body = serde_json::json!({
        "message": text,
        "page_context": page_context,
        "chat_quota": chat_quota,
        "images": if images.is_empty() { None } else { Some(images) },
        "approval_policy": approval_policy,
    });
    if let Some(ref tid) = turn_id {
        upstream_body["client_turn_id"] = serde_json::Value::String(tid.clone());
    }
    if let Some(strategy) = req
        .multitask_strategy
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        upstream_body["multitask_strategy"] = serde_json::Value::String(strategy.to_owned());
    }

    let upstream = match RUN_HTTP
        .post(&url)
        .timeout(UPSTREAM_JSON_TIMEOUT)
        .header("X-Agent-Assertion", assertion)
        .json(&upstream_body)
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(e) => {
            if reserved_quota {
                quota::try_refund(&state.db, actor.id).await;
            }
            tracing::warn!(error = %e, url = %url, "v2.1 agent run connection failed");
            return envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "agent_unavailable",
                "无法连接到 Agent 服务",
            );
        }
    };

    let status =
        StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let raw = match upstream.bytes().await {
        Ok(bytes) => bytes,
        Err(e) => {
            if reserved_quota {
                quota::try_refund(&state.db, actor.id).await;
            }
            tracing::warn!(error = %e, url = %url, "v2.1 agent run response read failed");
            return envelope::err(
                StatusCode::BAD_GATEWAY,
                "agent_bad_response",
                "读取 Agent 服务响应失败",
            );
        }
    };
    if !status.is_success() {
        if reserved_quota {
            quota::try_refund(&state.db, actor.id).await;
        }
        return (
            status,
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            raw,
        )
            .into_response();
    }

    let mut parsed: serde_json::Value = match serde_json::from_slice(&raw) {
        Ok(val) => val,
        Err(e) => {
            if reserved_quota {
                quota::try_refund(&state.db, actor.id).await;
            }
            tracing::warn!(error = %e, "v2.1 agent run returned invalid JSON");
            return envelope::err(
                StatusCode::BAD_GATEWAY,
                "agent_bad_response",
                "Agent 服务返回了无效响应",
            );
        }
    };
    let created = parsed
        .get("created")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let run_id = parsed
        .get("run")
        .and_then(|r| r.get("run_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    if created && run_id.is_empty() {
        if reserved_quota {
            quota::try_refund(&state.db, actor.id).await;
        }
        return envelope::err(
            StatusCode::BAD_GATEWAY,
            "agent_missing_run_id",
            "Agent 服务未返回有效的 run_id",
        );
    }

    if !created {
        if reserved_quota {
            quota::try_refund(&state.db, actor.id).await;
        }
    } else {
        if !run_id.is_empty()
            && let Err(err) = record_quota_reservation(
                &state.db,
                &run_id,
                actor.id,
                conversation_id,
                reserved_quota,
            )
            .await
        {
            tracing::error!(run_id, error = %err, "failed to record run quota reservation; aborting");
            if reserved_quota {
                quota::try_refund(&state.db, actor.id).await;
            }
            return envelope::db_err("run_quota_reservation", &err);
        }
        let stored_user_text = if text.is_empty() {
            format!("[图片 x{}]", image_count)
        } else {
            text.clone()
        };
        if let Err(err) = super::chat::save_message(
            &state.db,
            actor.id,
            conversation_id,
            &actor.role,
            turn_id.as_deref(),
            "user",
            &stored_user_text,
        )
        .await
        {
            tracing::warn!(error = %err, "failed to persist v2.1 run user message");
        }
        touch_conversation(&state.db, conversation_id, Some(&stored_user_text)).await;
    }

    if let Some(obj) = parsed.as_object_mut() {
        obj.insert(
            "conversation_id".to_owned(),
            serde_json::json!(conversation_id),
        );
        obj.insert("thread_id".to_owned(), serde_json::json!(thread_id));
    }
    (status, Json(parsed)).into_response()
}

/// `GET /api/v1/chat/runs/{run_id}`
pub async fn get_run(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !valid_run_id(&run_id) {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_run_id", "无效的 run_id");
    }
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let assertion = match sign_assertion(&state.db, &actor).await {
        Ok(tok) => tok,
        Err(resp) => return resp,
    };
    let url = format!("{}/v1/runs/{}", agent_base_url(), run_id);
    match RUN_HTTP
        .get(&url)
        .timeout(UPSTREAM_JSON_TIMEOUT)
        .header("X-Agent-Assertion", assertion)
        .send()
        .await
    {
        Ok(resp) => forward_json_response(resp).await,
        Err(e) => {
            tracing::warn!(error = %e, run_id, "failed to fetch run status");
            envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "agent_unavailable",
                "无法连接到 Agent 服务",
            )
        }
    }
}

fn build_proxied_sse_event(id: String, event: String, data: String) -> Event {
    let mut out = Event::default();
    if !id.is_empty() {
        out = out.id(id);
    }
    if !event.is_empty() {
        out = out.event(event);
    }
    out.data(data)
}

/// `GET /api/v1/chat/runs/{run_id}/events`
pub async fn stream_run_events(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
    Query(query): Query<RunEventsQuery>,
) -> Response {
    if !valid_run_id(&run_id) {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_run_id", "无效的 run_id");
    }
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let assertion = match sign_assertion(&state.db, &actor).await {
        Ok(tok) => tok,
        Err(resp) => return resp,
    };

    let after = query.after.unwrap_or(0).max(0);
    let url = format!(
        "{}/v1/runs/{}/events?after={}",
        agent_base_url(),
        run_id,
        after
    );
    let mut req_builder = RUN_HTTP.get(&url).header("X-Agent-Assertion", assertion);
    if let Some(last_id) = headers.get("last-event-id").and_then(|v| v.to_str().ok()) {
        req_builder = req_builder.header("Last-Event-ID", last_id);
    }

    let upstream = match req_builder.send().await {
        Ok(resp) if resp.status().is_success() => resp,
        Ok(resp) => return forward_json_response(resp).await,
        Err(e) => {
            tracing::warn!(error = %e, run_id, "failed to connect run event stream");
            return envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "agent_unavailable",
                "无法连接到 Agent 服务",
            );
        }
    };

    let sse_stream = stream! {
        let mut events = upstream.bytes_stream().eventsource();
        loop {
            let item = match tokio::time::timeout(UPSTREAM_IDLE_TIMEOUT, events.next()).await {
                Ok(Some(item)) => item,
                Ok(None) => break,
                Err(_) => {
                    let err_json = serde_json::json!({
                        "code": "stream_timeout",
                        "message": "事件流超时，请重新连接"
                    })
                    .to_string();
                    yield Ok::<Event, Infallible>(Event::default().event("error").data(err_json));
                    break;
                }
            };
            match item {
                Ok(ev) => {
                    yield Ok::<Event, Infallible>(build_proxied_sse_event(
                        ev.id, ev.event, ev.data,
                    ));
                }
                Err(e) => {
                    tracing::warn!(error = %e, "v2.1 SSE event proxy interrupted");
                    break;
                }
            }
        }
    };

    let mut resp = Sse::new(sse_stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response();
    resp.headers_mut().insert(
        axum::http::header::HeaderName::from_static("x-accel-buffering"),
        axum::http::HeaderValue::from_static("no"),
    );
    resp
}

/// `POST /api/v1/chat/runs/{run_id}/cancel`
pub async fn cancel_run(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
) -> Response {
    if !valid_run_id(&run_id) {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_run_id", "无效的 run_id");
    }
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let assertion = match sign_assertion(&state.db, &actor).await {
        Ok(tok) => tok,
        Err(resp) => return resp,
    };
    let url = format!("{}/v1/runs/{}/cancel", agent_base_url(), run_id);
    match RUN_HTTP
        .post(&url)
        .timeout(UPSTREAM_JSON_TIMEOUT)
        .header("X-Agent-Assertion", assertion)
        .send()
        .await
    {
        Ok(resp) => forward_json_response(resp).await,
        Err(e) => {
            tracing::warn!(error = %e, run_id, "failed to cancel run");
            envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "agent_unavailable",
                "无法连接到 Agent 服务",
            )
        }
    }
}

/// `POST /api/v1/chat/runs/{run_id}/resume`
pub async fn resume_run(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(run_id): Path<String>,
    Json(req): Json<ResumeChatRunRequest>,
) -> Response {
    if !valid_run_id(&run_id) {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_run_id", "无效的 run_id");
    }
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let assertion = match sign_assertion(&state.db, &actor).await {
        Ok(tok) => tok,
        Err(resp) => return resp,
    };
    let url = format!("{}/v1/runs/{}/resume", agent_base_url(), run_id);
    match RUN_HTTP
        .post(&url)
        .timeout(UPSTREAM_JSON_TIMEOUT)
        .header("X-Agent-Assertion", assertion)
        .json(&req)
        .send()
        .await
    {
        Ok(resp) => {
            let status =
                StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let raw = resp.bytes().await.unwrap_or_default();
            if status.is_success()
                && let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&raw)
            {
                let new_run_id = parsed
                    .get("run")
                    .and_then(|r| r.get("run_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let cid = parsed
                    .get("run")
                    .and_then(|r| r.get("thread_id"))
                    .and_then(|v| v.as_str())
                    .and_then(parse_conversation_from_thread_id)
                    .unwrap_or(0);
                if !new_run_id.is_empty()
                    && let Err(e) =
                        record_quota_reservation(&state.db, new_run_id, actor.id, cid, false).await
                {
                    tracing::warn!(error = %e, run_id = new_run_id, "failed to record resume run settlement row");
                }
            }
            (
                status,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                raw,
            )
                .into_response()
        }
        Err(e) => {
            tracing::warn!(error = %e, run_id, "failed to resume run");
            envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "agent_unavailable",
                "无法连接到 Agent 服务",
            )
        }
    }
}

fn parse_legacy_cursor(before: Option<&str>) -> Option<i32> {
    before
        .and_then(|raw| raw.strip_prefix("legacy_"))
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|&id| id > 0)
}

async fn load_legacy_thread_messages(
    db: &DatabaseConnection,
    uid: i32,
    conversation_id: i32,
    before_id: Option<i32>,
    limit: u32,
) -> Result<(Vec<serde_json::Value>, bool), sea_orm::DbErr> {
    let fetch_limit = u64::from(limit) + 1;
    let mut finder = chat_history::Entity::find()
        .filter(chat_history::Column::UserId.eq(uid))
        .filter(chat_history::Column::ConversationId.eq(conversation_id));
    if let Some(bid) = before_id {
        finder = finder.filter(chat_history::Column::Id.lt(bid));
    }
    let mut rows = finder
        .order_by_desc(chat_history::Column::Id)
        .limit(fetch_limit)
        .all(db)
        .await?;
    let has_more = rows.len() > limit as usize;
    if has_more {
        rows.truncate(limit as usize);
    }
    rows.reverse();
    let thread_id = format!("u{uid}:c{conversation_id}");
    let messages = rows
        .into_iter()
        .map(|row| {
            let role = if row.role == "user" {
                "user"
            } else {
                "assistant"
            };
            let shanghai = chrono::FixedOffset::east_opt(8 * 3600);
            let created_at = shanghai
                .and_then(|tz| row.created_at.and_local_timezone(tz).single())
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_else(|| row.created_at.format("%Y-%m-%dT%H:%M:%S+08:00").to_string());
            serde_json::json!({
                "message_id": format!("legacy_{}", row.id),
                "legacy_id": row.id,
                "thread_id": thread_id,
                "run_id": serde_json::Value::Null,
                "client_turn_id": row.turn_id,
                "role": role,
                "parts": [{ "type": "text", "text": row.content }],
                "created_at": created_at,
            })
        })
        .collect();
    Ok((messages, has_more))
}

async fn prune_legacy_chat_history_for_rewind(
    db: &DatabaseConnection,
    uid: i32,
    conversation_id: i32,
    req: &RewindConversationRequest,
) {
    let target_id = if let Some(legacy_id) = parse_legacy_cursor(req.before_message_id.as_deref()) {
        Some(legacy_id)
    } else if let Some(turn_id) = req
        .client_turn_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        chat_history::Entity::find()
            .filter(chat_history::Column::UserId.eq(uid))
            .filter(chat_history::Column::ConversationId.eq(conversation_id))
            .filter(chat_history::Column::TurnId.eq(turn_id))
            .order_by_asc(chat_history::Column::Id)
            .one(db)
            .await
            .ok()
            .flatten()
            .map(|row| row.id)
    } else {
        None
    };

    if let Some(min_id) = target_id {
        let _ = chat_history::Entity::delete_many()
            .filter(chat_history::Column::UserId.eq(uid))
            .filter(chat_history::Column::ConversationId.eq(conversation_id))
            .filter(chat_history::Column::Id.gte(min_id))
            .exec(db)
            .await;
    }
}

/// `GET /api/v1/chat/conversations/{id}/messages`
pub async fn list_messages(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(conversation_id): Path<i32>,
    Query(query): Query<ListMessagesQuery>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if resolve_conversation_id(&state.db, actor.id, Some(conversation_id), false)
        .await
        .ok()
        .flatten()
        .is_none()
    {
        return envelope::err(
            StatusCode::NOT_FOUND,
            "conversation_not_found",
            "会话不存在",
        );
    }
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let before = query
        .before
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let thread_id = format!("u{}:c{}", actor.id, conversation_id);

    // Direct pagination against pre-v2.1 legacy chat_history rows when cursor uses `legacy_<id>`.
    if let Some(before_legacy_id) = parse_legacy_cursor(before) {
        return match load_legacy_thread_messages(
            &state.db,
            actor.id,
            conversation_id,
            Some(before_legacy_id),
            limit,
        )
        .await
        {
            Ok((messages, has_more)) => (
                StatusCode::OK,
                Json(serde_json::json!({
                    "thread_id": thread_id,
                    "messages": messages,
                    "has_more": has_more,
                })),
            )
                .into_response(),
            Err(err) => envelope::db_err("v1_list_legacy_messages", &err),
        };
    }

    let assertion = match sign_assertion(&state.db, &actor).await {
        Ok(tok) => tok,
        Err(resp) => return resp,
    };
    if let Some(cursor) = before
        && (cursor.len() > 64
            || !cursor
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_cursor", "无效的分页游标");
    }
    let mut url = format!(
        "{}/v1/threads/{}/messages?limit={}",
        agent_base_url(),
        thread_id,
        limit
    );
    if let Some(cursor) = before {
        url.push_str("&before=");
        url.push_str(cursor);
    }
    match RUN_HTTP
        .get(&url)
        .timeout(UPSTREAM_JSON_TIMEOUT)
        .header("X-Agent-Assertion", assertion)
        .send()
        .await
    {
        Ok(resp) => {
            let status =
                StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let body = resp.bytes().await.unwrap_or_default();
            if status.is_success()
                && before.is_none()
                && let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&body)
            {
                let is_empty = parsed
                    .get("messages")
                    .and_then(|v| v.as_array())
                    .is_some_and(Vec::is_empty);
                if is_empty
                    && let Ok((legacy_msgs, has_more)) = load_legacy_thread_messages(
                        &state.db,
                        actor.id,
                        conversation_id,
                        None,
                        limit,
                    )
                    .await
                    && !legacy_msgs.is_empty()
                {
                    return (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "thread_id": thread_id,
                            "messages": legacy_msgs,
                            "has_more": has_more,
                        })),
                    )
                        .into_response();
                }
            }
            (
                status,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                body,
            )
                .into_response()
        }
        Err(e) => {
            tracing::warn!(error = %e, conversation_id, "failed to list thread messages");
            envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "agent_unavailable",
                "无法连接到 Agent 服务",
            )
        }
    }
}

/// `POST /api/v1/chat/conversations/{id}/rewind`
pub async fn rewind_conversation(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(conversation_id): Path<i32>,
    Json(req): Json<RewindConversationRequest>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let has_msg_id = req
        .before_message_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let has_turn_id = req
        .client_turn_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if !has_msg_id && !has_turn_id {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "请提供 before_message_id 或 client_turn_id",
        );
    }
    if resolve_conversation_id(&state.db, actor.id, Some(conversation_id), false)
        .await
        .ok()
        .flatten()
        .is_none()
    {
        return envelope::err(
            StatusCode::NOT_FOUND,
            "conversation_not_found",
            "会话不存在",
        );
    }
    let assertion = match sign_assertion(&state.db, &actor).await {
        Ok(tok) => tok,
        Err(resp) => return resp,
    };
    let url = format!(
        "{}/v1/threads/u{}:c{}/rewind",
        agent_base_url(),
        actor.id,
        conversation_id
    );
    match RUN_HTTP
        .post(&url)
        .timeout(UPSTREAM_JSON_TIMEOUT)
        .header("X-Agent-Assertion", assertion)
        .json(&req)
        .send()
        .await
    {
        Ok(resp) => {
            let status =
                StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let body = resp.bytes().await.unwrap_or_default();
            if status.is_success() {
                prune_legacy_chat_history_for_rewind(&state.db, actor.id, conversation_id, &req)
                    .await;
            }
            (
                status,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                body,
            )
                .into_response()
        }
        Err(e) => {
            tracing::warn!(error = %e, conversation_id, "failed to rewind thread");
            envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "agent_unavailable",
                "无法连接到 Agent 服务",
            )
        }
    }
}

/// `POST /api/v1/internal/runs/{run_id}/settle` — HMAC-signed idempotent quota settlement callback.
pub async fn settle_run(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(run_id): Path<String>,
    body: Bytes,
) -> Response {
    if !valid_run_id(&run_id) {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_run_id", "无效的 run_id");
    }
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());
    if !rag_webhook::verify_run_settle_signature(&headers, &Method::POST, path_and_query, &body) {
        return envelope::err(
            StatusCode::UNAUTHORIZED,
            "invalid_signature",
            "内部结算签名无效",
        );
    }
    let payload: SettleRunPayload = match serde_json::from_slice(&body) {
        Ok(p) => p,
        Err(_) => {
            return envelope::err(StatusCode::BAD_REQUEST, "invalid_payload", "无效的结算载荷");
        }
    };
    let target_status = match payload.outcome.as_str() {
        "commit" => "committed",
        "refund" => "refunded",
        _ => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_outcome",
                "outcome 仅支持 commit 或 refund",
            );
        }
    };

    let txn = match state.db.begin().await {
        Ok(tx) => tx,
        Err(err) => return envelope::db_err("settle_run_begin_tx", &err),
    };

    let stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE chat_run_quota_settlement \
         SET status = $1, settled_at = now() \
         WHERE run_id = $2 AND status = 'pending' \
         RETURNING user_id, conversation_id, reserved",
        [target_status.into(), run_id.clone().into()],
    );
    let transitioned = match SettledRow::find_by_statement(stmt).one(&txn).await {
        Ok(row) => row,
        Err(err) => return envelope::db_err("settle_run_update", &err),
    };

    let mut refunded = false;
    if let Some(row) = transitioned {
        if target_status == "refunded" && row.reserved {
            refunded = quota::try_refund(&txn, row.user_id).await;
        } else if target_status == "committed" {
            let cid = if row.conversation_id > 0 {
                row.conversation_id
            } else {
                payload.conversation_id
            };
            let reply_text = payload.reply.trim();
            if cid > 0 && !reply_text.is_empty() {
                let source_role = user::Entity::find_by_id(row.user_id)
                    .one(&txn)
                    .await
                    .ok()
                    .flatten()
                    .map(|u| u.role)
                    .unwrap_or_else(|| "user".to_owned());
                if let Err(err) = super::chat::save_message(
                    &txn,
                    row.user_id,
                    cid,
                    &source_role,
                    Some(&run_id),
                    "assistant",
                    reply_text,
                )
                .await
                {
                    return envelope::db_err("settle_run_save_message", &err);
                }
            }
            if cid > 0 {
                touch_conversation(&txn, cid, None).await;
            }
        }
    } else {
        // Distinguish an idempotent re-delivery (row already settled) from a fast-run race
        // where `settle_run` arrived before `create_run` committed the reservation row.
        let exists_stmt = Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT status FROM chat_run_quota_settlement WHERE run_id = $1",
            [run_id.clone().into()],
        );
        let settled_status: Option<String> = match txn.query_one(exists_stmt).await {
            Ok(Some(row)) => row.try_get("", "status").ok(),
            Ok(None) => None,
            Err(err) => return envelope::db_err("settle_run_exists", &err),
        };
        let Some(actual_status) = settled_status else {
            return envelope::err(
                StatusCode::CONFLICT,
                "reservation_pending",
                "run 结算记录尚未就绪，请稍后重试",
            );
        };
        if let Err(err) = txn.commit().await {
            return envelope::db_err("settle_run_commit", &err);
        }
        return envelope::ok(serde_json::json!({
            "run_id": run_id,
            "status": actual_status,
            "refunded": actual_status == "refunded",
        }));
    }

    if let Err(err) = txn.commit().await {
        return envelope::db_err("settle_run_commit", &err);
    }

    let _ = &payload.preview;
    envelope::ok(serde_json::json!({
        "run_id": run_id,
        "status": target_status,
        "refunded": refunded,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_run_id_enforces_safe_ascii() {
        assert!(valid_run_id("run_0123456789abcdef1234"));
        assert!(!valid_run_id("../etc/passwd"));
        assert!(!valid_run_id("ab"));
        assert!(!valid_run_id("run with space"));
    }

    #[test]
    fn parse_conversation_from_thread_id_extracts_positive_id() {
        assert_eq!(parse_conversation_from_thread_id("u7:c42"), Some(42));
        assert_eq!(parse_conversation_from_thread_id("u1:c0"), None);
        assert_eq!(parse_conversation_from_thread_id("invalid"), None);
    }

    #[tokio::test]
    async fn proxied_sse_event_emits_id_and_event_before_data() {
        let ev = build_proxied_sse_event(
            "7".to_owned(),
            "done".to_owned(),
            r#"{"reply":"ok"}"#.to_owned(),
        );
        let resp = Sse::new(futures::stream::once(
            async move { Ok::<Event, Infallible>(ev) },
        ))
        .into_response();
        let bytes = axum::body::to_bytes(resp.into_body(), 4096)
            .await
            .expect("read sse body");
        let text = String::from_utf8(bytes.to_vec()).expect("utf8 sse");
        let id_pos = text.find("id: 7").expect("id line");
        let event_pos = text.find("event: done").expect("event line");
        let data_pos = text.find(r#"data: {"reply":"ok"}"#).expect("data line");
        assert!(
            id_pos < event_pos && event_pos < data_pos,
            "unexpected order: {text:?}"
        );
    }
}
