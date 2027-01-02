use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono::Duration;
use sea_orm::{ActiveModelTrait, EntityTrait, QuerySelect, Set, TransactionTrait};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::{
    authz,
    entity::user,
    routes::{AppState, notice, quota as quota_route, quota_actions},
};

use super::super::{
    auth::{now_local, require_admin},
    envelope,
    idempotency::{IdempotencyContext, hash_payload, parse_key, run_idempotent},
};

#[derive(Deserialize, Serialize)]
pub struct AccountActionBody {
    pub action: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub duration_hours: Option<i64>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

#[derive(Serialize)]
pub struct AccountActionResult {
    pub user_id: i32,
    pub action: String,
    pub status: i16,
    pub role: String,
    pub muted_until: Option<String>,
}

/// `POST /api/v1/admin/accounts/{id}/action` (Tier 2)
pub async fn account_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(target_id): Path<i32>,
    Json(body): Json<AccountActionBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: format!("/api/v1/admin/accounts/{target_id}/action"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        if matches!(body.action.as_str(), "notify" | "reset_quota") {
            let Some(target) = user::Entity::find_by_id(target_id)
                .one(db)
                .await
                .map_err(|e| envelope::db_err("v1_account_find", &e))?
            else {
                return Err(envelope::err(
                    StatusCode::NOT_FOUND,
                    "account_not_found",
                    "目标账号不存在",
                ));
            };
            if body.action == "notify" {
                let content = body.content.as_deref().unwrap_or("").trim();
                if content.is_empty() || content.chars().count() > 1000 {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "invalid_content",
                        "通知正文须为 1 至 1000 字",
                    ));
                }
                let title = body
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(notice::DEFAULT_TITLE);
                if title.chars().count() > 128 {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "invalid_title",
                        "通知标题不能超过 128 字",
                    ));
                }
                notice::push_notice_checked(db, target.id, title, Some(content.to_owned()), None)
                    .await
                    .map_err(|msg| {
                        tracing::error!(error = %msg, target_id = target.id, "v1_account_notify_failed");
                        envelope::err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "v1_account_notify_failed",
                            "发送通知失败，请稍后重试",
                        )
                    })?;
                return Ok((
                    StatusCode::OK,
                    AccountActionResult {
                        user_id: target.id,
                        action: body.action,
                        status: target.status,
                        role: target.role,
                        muted_until: target
                            .muted_until
                            .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
                    },
                ));
            }
            let outcome = quota_actions::service::reset(db, target.id, None)
                .await
                .map_err(|msg| {
                    envelope::err(StatusCode::BAD_REQUEST, "quota_reset_rejected", msg)
                })?;
            return Ok((
                StatusCode::OK,
                AccountActionResult {
                    user_id: outcome.state.user_id,
                    action: body.action,
                    status: target.status,
                    role: target.role,
                    muted_until: target
                        .muted_until
                        .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
                },
            ));
        }

        let txn = db
            .begin()
            .await
            .map_err(|e| envelope::db_err("v1_account_txn", &e))?;
        let Some(target) = user::Entity::find_by_id(target_id)
            .lock_exclusive()
            .one(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_account_find", &e))?
        else {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "account_not_found",
                "目标账号不存在",
            ));
        };

        let mut active: user::ActiveModel = target.clone().into();
        match body.action.as_str() {
            "freeze" | "unfreeze" => {
                if authz::check_freeze(actor.id, &actor.role, target.id, &target.role).is_err() {
                    return Err(envelope::err(
                        StatusCode::FORBIDDEN,
                        "forbidden_target",
                        "无权冻结或解冻该目标账号",
                    ));
                }
                let next_status = if body.action == "freeze" {
                    authz::STATUS_FROZEN
                } else {
                    authz::STATUS_ACTIVE
                };
                active.status = Set(next_status);
                if body.action == "freeze" {
                    active.token_version = Set(target.token_version + 1);
                }
            }
            "mute" => {
                if authz::check_freeze(actor.id, &actor.role, target.id, &target.role).is_err() {
                    return Err(envelope::err(
                        StatusCode::FORBIDDEN,
                        "forbidden_target",
                        "无权禁言该目标账号",
                    ));
                }
                let hours = body.duration_hours.unwrap_or(24).clamp(1, 24 * 365);
                active.muted_until = Set(Some(now_local() + Duration::hours(hours)));
            }
            "unmute" => {
                if authz::check_freeze(actor.id, &actor.role, target.id, &target.role).is_err() {
                    return Err(envelope::err(
                        StatusCode::FORBIDDEN,
                        "forbidden_target",
                        "无权解除该目标账号禁言",
                    ));
                }
                active.muted_until = Set(None);
            }
            "set_role" => {
                let new_role = body.role.as_deref().unwrap_or("").trim();
                if authz::check_role_change(
                    actor.id,
                    &actor.role,
                    target.id,
                    &target.role,
                    new_role,
                )
                .is_err()
                {
                    return Err(envelope::err(
                        StatusCode::FORBIDDEN,
                        "forbidden_role_change",
                        "当前身份无权执行该角色变更",
                    ));
                }
                active.role = Set(new_role.to_owned());
                active.token_version = Set(target.token_version + 1);
            }
            other => {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_action",
                    format!("不支持的账号操作：{other}"),
                ));
            }
        }

        let updated = active
            .update(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_account_update", &e))?;
        if let Some((notice_title, notice_body)) =
            account_change_notice(&body.action, &target.role, &updated)
        {
            let _ = notice::push_notice_checked(
                &txn,
                updated.id,
                notice_title,
                Some(notice_body),
                None,
            )
            .await;
        }
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_account_commit", &e))?;
        Ok((
            StatusCode::OK,
            AccountActionResult {
                user_id: updated.id,
                action: body.action,
                status: updated.status,
                role: updated.role,
                muted_until: updated
                    .muted_until
                    .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
            },
        ))
    })
    .await
}

#[derive(Deserialize, Serialize)]
pub struct ReviewQuotaBody {
    pub approved: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Serialize)]
pub struct ReviewQuotaResult {
    pub request_id: i32,
    pub user_id: i32,
    pub name: String,
    pub approved: bool,
    pub used: i32,
    pub limit: i32,
    pub unlimited: bool,
}

/// `POST /api/v1/admin/quota-requests/{id}/review`
pub async fn review_quota_request(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(request_id): Path<i32>,
    Json(body): Json<ReviewQuotaBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if request_id <= 0 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_request_id",
            "申请编号无效",
        );
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: format!("/api/v1/admin/quota-requests/{request_id}/review"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let out = quota_actions::service::review(
            &state_op.db,
            actor.id,
            request_id,
            quota_route::ReviewQuotaReq {
                approved: body.approved,
                reason: body.reason,
            },
            None,
        )
        .await
        .map_err(|msg| {
            let status = if msg.contains("已经处理过") {
                StatusCode::CONFLICT
            } else if msg.contains("不存在") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            envelope::err(status, "quota_review_failed", msg)
        })?;
        let approved = out
            .state
            .request
            .as_ref()
            .is_some_and(|row| row.status == quota_route::STATUS_APPROVED);
        Ok((
            StatusCode::OK,
            ReviewQuotaResult {
                request_id,
                user_id: out.state.user_id,
                name: out.state.name,
                approved,
                used: out.state.used,
                limit: out.state.limit,
                unlimited: out.state.unlimited,
            },
        ))
    })
    .await
}

pub(super) fn account_change_notice(
    action: &str,
    prev_role: &str,
    updated: &user::Model,
) -> Option<(&'static str, String)> {
    match action {
        "freeze" => Some((
            "账号已被冻结",
            "你的账号已被管理员冻结，当前登录状态已失效。".to_owned(),
        )),
        "unfreeze" => Some((
            "账号已解冻",
            "管理员已解冻你的账号，请重新登录后使用。".to_owned(),
        )),
        "mute" => {
            let until = updated
                .muted_until
                .map(authz::mute_until_text)
                .unwrap_or_else(|| "暂定".to_owned());
            Some((
                "账号已被禁言",
                format!("你的账号已被管理员禁言（{until}），期间无法发表评论或留言。"),
            ))
        }
        "unmute" => Some((
            "账号已解除禁言",
            "管理员已解除对你的禁言限制，现在可以正常发表评论和留言。".to_owned(),
        )),
        "set_role" => Some((
            "账号身份已变更",
            format!(
                "管理员已将你的账号身份从「{}」调整为「{}」，请重新登录生效。",
                authz::role_label(prev_role),
                authz::role_label(&updated.role)
            ),
        )),
        _ => None,
    }
}
