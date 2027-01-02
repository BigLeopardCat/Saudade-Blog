//! Internal HMAC-verified short-lived delegation minting for the Blog Management MCP API.
//!
//! Keeps `BLOG_DELEGATION_SECRET` and `JWT_SECRET` exclusively inside the Rust host while
//! allowing an authenticated MCP gateway to obtain 5-minute `Scope::Tools` tokens bound to
//! an active administrator row.

use axum::{
    body::Bytes,
    extract::{OriginalUri, State},
    http::{HeaderMap, Method, StatusCode},
    response::Response,
};
use sea_orm::EntityTrait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::{
    auth_jwt::delegation::{self, Scope},
    authz,
    entity::user,
    routes::AppState,
};

use super::{envelope, rag_webhook};

#[derive(Debug, Deserialize)]
struct MintRequest {
    uid: i32,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Serialize)]
struct MintResponse {
    uid: i32,
    role: String,
    scope: String,
    token: String,
    expires_in: u64,
}

/// `POST /api/v1/internal/mcp/mint-delegation`
pub async fn mint_delegation(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    body: Bytes,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/api/v1/internal/mcp/mint-delegation");
    if !rag_webhook::verify_mcp_mint_signature(&headers, &Method::POST, path_and_query, &body) {
        return envelope::err(
            StatusCode::UNAUTHORIZED,
            "invalid_signature",
            "内部签名校验失败",
        );
    }
    let Ok(req) = serde_json::from_slice::<MintRequest>(&body) else {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_payload", "请求体格式无效");
    };
    if req.uid <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_uid", "管理员 uid 无效");
    }

    let actor = match user::Entity::find_by_id(req.uid).one(&state.db).await {
        Ok(Some(row)) => row,
        Ok(None) => {
            return envelope::err(StatusCode::NOT_FOUND, "user_not_found", "管理员账号不存在");
        }
        Err(err) => return envelope::db_err("v1_mcp_mint_actor", &err),
    };

    if authz::is_frozen(actor.status) || !authz::can_access_console(&actor.role) {
        return envelope::err(
            StatusCode::FORBIDDEN,
            "admin_required",
            "目标账号不是有效管理员或已被冻结",
        );
    }

    let scope = match req.scope.as_deref().map(str::trim) {
        None | Some("") | Some("tools") => Scope::Tools,
        Some("steward") => Scope::Steward,
        Some("background") => Scope::Background,
        Some(_) => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_scope",
                "不支持的委托作用域",
            );
        }
    };
    let scope_label = match scope {
        Scope::Tools => "tools",
        Scope::Steward => "steward",
        Scope::Background => "background",
    };

    let now = chrono::Utc::now().timestamp() as usize;
    let Some(token) = delegation::issue(actor.id, &actor.role, actor.token_version, scope, now)
    else {
        return envelope::err(
            StatusCode::SERVICE_UNAVAILABLE,
            "delegation_unavailable",
            "未配置 BLOG_DELEGATION_SECRET",
        );
    };

    envelope::ok(MintResponse {
        uid: actor.id,
        role: actor.role,
        scope: scope_label.to_owned(),
        token,
        expires_in: if scope == Scope::Background {
            delegation::BACKGROUND_TTL_SECS as u64
        } else {
            delegation::SHORT_TTL_SECS as u64
        },
    })
}
