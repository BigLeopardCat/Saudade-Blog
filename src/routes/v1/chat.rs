//! Simplified v2 SSE chat & HITL approval proxy (`/api/v1/chat/*`).
//!
//! Single source of truth split:
//! - Rust authenticates the caller, checks quota, signs `X-Agent-Assertion`, persists
//!   display-only user/assistant messages in `chat_history`, and transparently forwards SSE.
//! - Agent LangGraph `AsyncPostgresSaver` owns all execution state & HITL interrupts.

use async_stream::stream;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use eventsource_stream::Eventsource;
use futures::StreamExt;
use sea_orm::{ActiveModelTrait, DatabaseConnection, Set};
use serde::{Deserialize, Serialize};
use std::{
    convert::Infallible,
    sync::{Arc, LazyLock},
    time::Duration,
};

const UPSTREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(150);

static CHAT_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .no_proxy()
        .build()
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, "failed to build pooled v2 chat HTTP client");
            reqwest::Client::new()
        })
});

use crate::{
    auth_jwt,
    entity::chat_history,
    quota,
    routes::{conversation::resolve_conversation_id, AppState},
};

use super::{
    auth::{now_local, require_user},
    envelope,
};

#[derive(Deserialize)]
pub struct V2ChatStreamRequest {
    pub message: String,
    #[serde(default)]
    pub conversation_id: Option<i32>,
    #[serde(default)]
    pub turn_id: Option<String>,
    #[serde(default)]
    pub page_context: Option<serde_json::Value>,
    #[serde(default)]
    pub images: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize)]
pub struct V2ApprovalRequest {
    pub conversation_id: i32,
    pub decision: String,
    #[serde(default)]
    pub feedback: Option<String>,
}

fn agent_base_url() -> String {
    std::env::var("AGENT_INTERNAL_BASE")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(crate::ai_services::agent_base_url)
}

/// `POST /api/v1/chat/stream`
pub async fn chat_stream(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<V2ChatStreamRequest>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let text = req.message.trim().to_owned();
    if text.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_message", "消息内容不能为空");
    }

    let conversation_id = match resolve_conversation_id(&state.db, actor.id, req.conversation_id, true).await {
        Ok(Some(cid)) => cid,
        Ok(None) => {
            return envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "conversation_create_failed",
                "会话创建失败，请稍后重试",
            );
        }
        Err(()) => {
            return envelope::err(StatusCode::NOT_FOUND, "conversation_not_found", "会话不存在");
        }
    };

    if !quota::is_unlimited(Some(actor.role.as_str())) {
        let limit = quota::limit();
        if quota::try_consume(&state.db, actor.id, limit).await == quota::ConsumeOutcome::Exhausted {
            return envelope::err(
                StatusCode::TOO_MANY_REQUESTS,
                "quota_exhausted",
                "当前账号对话额度已用完，请联系管理员重置",
            );
        }
    }

    let assertion = auth_jwt::create_chat_assertion(
        &state.db,
        actor.id,
        Some(actor.role.as_str()),
        actor.token_version,
    )
    .await;
    if assertion.is_empty() {
        return envelope::err(
            StatusCode::SERVICE_UNAVAILABLE,
            "assertion_unavailable",
            "无法签发 Agent 身份断言，请检查服务端配置",
        );
    }

    let turn_id = req
        .turn_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .map(ToOwned::to_owned);
    if let Err(error) = save_message(
        &state.db,
        actor.id,
        conversation_id,
        &actor.role,
        turn_id.as_deref(),
        "user",
        &text,
    )
    .await
    {
        tracing::warn!(error = %error, "failed to persist v2 user message");
    }

    let upstream_payload = serde_json::json!({
        "conversation_id": conversation_id,
        "message": text,
        "page_context": req.page_context,
        "images": req.images,
    });
    proxy_sse(
        Arc::clone(&state),
        actor.id,
        actor.role,
        conversation_id,
        turn_id,
        assertion,
        format!("{}/v2/chat/stream", agent_base_url()),
        upstream_payload,
    )
    .await
}

/// `POST /api/v1/chat/approval`
pub async fn chat_approval(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<V2ApprovalRequest>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if !matches!(req.decision.as_str(), "approve" | "reject") {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_decision",
            "decision 仅支持 approve 或 reject",
        );
    }
    let conversation_id = match resolve_conversation_id(
        &state.db,
        actor.id,
        Some(req.conversation_id),
        false,
    )
    .await
    {
        Ok(Some(cid)) => cid,
        _ => {
            return envelope::err(StatusCode::NOT_FOUND, "conversation_not_found", "会话不存在");
        }
    };

    let assertion = auth_jwt::create_chat_assertion(
        &state.db,
        actor.id,
        Some(actor.role.as_str()),
        actor.token_version,
    )
    .await;
    if assertion.is_empty() {
        return envelope::err(
            StatusCode::SERVICE_UNAVAILABLE,
            "assertion_unavailable",
            "无法签发 Agent 身份断言",
        );
    }

    let payload = serde_json::json!({
        "conversation_id": conversation_id,
        "decision": req.decision,
        "feedback": req.feedback,
    });
    proxy_sse(
        Arc::clone(&state),
        actor.id,
        actor.role,
        conversation_id,
        None,
        assertion,
        format!("{}/v2/chat/approval", agent_base_url()),
        payload,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn proxy_sse(
    state: Arc<AppState>,
    uid: i32,
    role: String,
    conversation_id: i32,
    turn_id: Option<String>,
    assertion: String,
    url: String,
    payload: serde_json::Value,
) -> Response {
    let upstream = match CHAT_HTTP
        .post(&url)
        .header("X-Agent-Assertion", assertion)
        .json(&payload)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp,
        Ok(resp) if resp.status().as_u16() == 429 => {
            return envelope::err(
                StatusCode::TOO_MANY_REQUESTS,
                "chat_busy",
                "当前对话人数较多，请稍后再试",
            );
        }
        Ok(resp) => {
            tracing::warn!(status = %resp.status(), url = %url, "v2 agent upstream error");
            return envelope::err(StatusCode::BAD_GATEWAY, "agent_upstream_error", "Agent 服务返回异常");
        }
        Err(e) => {
            tracing::warn!(error = %e, url = %url, "v2 agent connection failed");
            return envelope::err(StatusCode::SERVICE_UNAVAILABLE, "agent_unavailable", "无法连接到 Agent 服务");
        }
    };

    let sse_stream = stream! {
        let mut events = upstream.bytes_stream().eventsource();
        let mut reply_buf = String::new();
        loop {
            let item = match tokio::time::timeout(UPSTREAM_IDLE_TIMEOUT, events.next()).await {
                Ok(Some(item)) => item,
                Ok(None) => break,
                Err(_) => {
                    tracing::warn!(url = %url, "v2 SSE upstream idle timeout");
                    let err_json = serde_json::json!({
                        "code": "stream_timeout",
                        "message": "响应超时，请稍后重试"
                    })
                    .to_string();
                    yield Ok::<Event, Infallible>(Event::default().event("error").data(err_json));
                    break;
                }
            };
            match item {
                Ok(ev) => {
                    if ev.event == "token" {
                        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&ev.data) {
                            if let Some(delta) = parsed.get("text").and_then(|v| v.as_str()) {
                                reply_buf.push_str(delta);
                            }
                        }
                    } else if ev.event == "done" {
                        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&ev.data) {
                            let final_text = parsed
                                .get("reply")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .unwrap_or(reply_buf.as_str());
                            if !final_text.trim().is_empty() {
                                if let Err(e) = save_message(
                                    &state.db,
                                    uid,
                                    conversation_id,
                                    &role,
                                    turn_id.as_deref(),
                                    "assistant",
                                    final_text,
                                )
                                .await
                                {
                                    tracing::warn!(error = %e, "failed to persist v2 assistant reply");
                                }
                            }
                        }
                    }
                    let event_name = if ev.event.is_empty() { "message" } else { ev.event.as_str() };
                    yield Ok::<Event, Infallible>(Event::default().event(event_name).data(ev.data));
                }
                Err(e) => {
                    tracing::warn!(error = %e, "v2 SSE upstream stream error");
                    let err_json = serde_json::json!({
                        "code": "stream_interrupted",
                        "message": "流式连接中断，请稍后重试"
                    })
                    .to_string();
                    yield Ok::<Event, Infallible>(Event::default().event("error").data(err_json));
                    break;
                }
            }
        }
    };

    Sse::new(sse_stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

async fn save_message(
    db: &DatabaseConnection,
    uid: i32,
    conversation_id: i32,
    source_role: &str,
    turn_id: Option<&str>,
    role: &str,
    content: &str,
) -> Result<(), sea_orm::DbErr> {
    chat_history::ActiveModel {
        user_id: Set(uid),
        conversation_id: Set(conversation_id),
        source_role: Set(Some(source_role.to_owned())),
        turn_id: Set(turn_id.map(ToOwned::to_owned)),
        role: Set(role.to_owned()),
        content: Set(content.to_owned()),
        created_at: Set(now_local()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(())
}
