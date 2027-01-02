//! Safe, idempotent background automation actions for pre-approved scheduled tasks.
//!
//! Exposed under `POST /api/v1/admin/automation-actions` and allowlisted for
//! `Scope::Background` delegation tokens. Every operation is bounded to explicit
//! typed variants (no arbitrary SQL/route execution) and guarded by `Idempotency-Key`.

use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono::Duration;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, Set, TransactionTrait,
    prelude::Expr,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    entity::{note, talk, user, user_notification},
    routes::AppState,
};

use super::{
    auth::{now_local, require_admin},
    domain_events, envelope,
    idempotency::{IdempotencyContext, hash_payload, parse_key, run_idempotent},
    rag_webhook::{RagEventKind, emit_article_change},
};

const fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum AutomationActionBody {
    /// Soft-delete the owner admin's own notifications matching safe filters.
    CleanupNotifications {
        #[serde(default)]
        older_than_days: u32,
        #[serde(default)]
        include_unread: bool,
        #[serde(default = "default_true")]
        skip_important: bool,
        #[serde(default = "default_true")]
        preserve_announcements: bool,
    },
    /// Mark the owner admin's matching unread notifications as read.
    MarkNotificationsRead {
        #[serde(default)]
        older_than_days: u32,
        #[serde(default = "default_true")]
        exclude_announcements: bool,
    },
    /// Publish a new talk (`src = "talk"`) authored by the owner admin.
    PublishTalk {
        #[serde(default)]
        title: Option<String>,
        content: String,
    },
    /// Publish an existing non-draft-copy article by ID (`is_public = true, status = 'public'`).
    PublishArticle { article_id: i32 },
}

#[derive(Debug, Serialize)]
struct AutomationActionOutcome {
    action: &'static str,
    affected: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    remaining_unread: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resource_id: Option<i32>,
    detail: String,
}

/// `POST /api/v1/admin/automation-actions`
pub async fn execute_automation_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<AutomationActionBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };

    // Validate parameters upfront before taking an idempotency slot.
    match &body {
        AutomationActionBody::CleanupNotifications {
            older_than_days, ..
        }
        | AutomationActionBody::MarkNotificationsRead {
            older_than_days, ..
        } => {
            if *older_than_days > 3650 {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_older_than_days",
                    "天数阈值不能超过 3650 天",
                );
            }
        }
        AutomationActionBody::PublishTalk { title, content } => {
            let trimmed_title = title.as_deref().unwrap_or("").trim();
            let trimmed_content = content.trim();
            if trimmed_title.contains('\0') || trimmed_content.contains('\0') {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_talk",
                    "说说内容不能包含非法控制字符",
                );
            }
            if trimmed_title.chars().count() > 100 {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_talk",
                    "说说标题不能超过 100 字",
                );
            }
            if trimmed_content.is_empty() || trimmed_content.chars().count() > 1000 {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_talk",
                    "说说正文不能为空且不能超过 1000 字",
                );
            }
        }
        AutomationActionBody::PublishArticle { article_id } => {
            if *article_id <= 0 {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_article_id",
                    "文章编号必须大于 0",
                );
            }
        }
    }

    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/admin/automation-actions".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let now = now_local();
        match body {
            AutomationActionBody::CleanupNotifications {
                older_than_days,
                include_unread,
                skip_important,
                preserve_announcements,
            } => {
                let txn = state_op
                    .db
                    .begin()
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_cleanup_notif_tx", &e))?;
                let mut update = user_notification::Entity::update_many()
                    .col_expr(user_notification::Column::DeletedAt, Expr::value(Some(now)))
                    .filter(user_notification::Column::UserId.eq(actor.id))
                    .filter(user_notification::Column::DeletedAt.is_null());
                if !include_unread {
                    update = update.filter(user_notification::Column::IsRead.eq(true));
                }
                if skip_important {
                    update = update.filter(user_notification::Column::IsImportant.eq(false));
                }
                if preserve_announcements {
                    update = update.filter(user_notification::Column::Kind.ne("announcement"));
                }
                if older_than_days > 0 {
                    let cutoff = now - Duration::days(i64::from(older_than_days));
                    update = update.filter(user_notification::Column::CreatedAt.lt(cutoff));
                }
                let res = update
                    .exec(&txn)
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_cleanup_notif", &e))?;
                let remaining_unread = user_notification::Entity::find()
                    .filter(user_notification::Column::UserId.eq(actor.id))
                    .filter(user_notification::Column::DeletedAt.is_null())
                    .filter(user_notification::Column::IsRead.eq(false))
                    .count(&txn)
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_cleanup_notif_cnt", &e))?;
                txn.commit()
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_cleanup_notif_commit", &e))?;
                let affected = res.rows_affected;
                Ok((
                    StatusCode::OK,
                    AutomationActionOutcome {
                        action: "cleanup_notifications",
                        affected,
                        remaining_unread: Some(remaining_unread),
                        resource_id: None,
                        detail: format!(
                            "已清理 {affected} 条站内通知，当前剩余未读 {remaining_unread} 条。"
                        ),
                    },
                ))
            }
            AutomationActionBody::MarkNotificationsRead {
                older_than_days,
                exclude_announcements,
            } => {
                let txn = state_op
                    .db
                    .begin()
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_mark_notif_tx", &e))?;
                let mut update = user_notification::Entity::update_many()
                    .col_expr(user_notification::Column::IsRead, Expr::value(true))
                    .col_expr(user_notification::Column::ReadAt, Expr::value(Some(now)))
                    .filter(user_notification::Column::UserId.eq(actor.id))
                    .filter(user_notification::Column::DeletedAt.is_null())
                    .filter(user_notification::Column::IsRead.eq(false));
                if exclude_announcements {
                    update = update.filter(user_notification::Column::Kind.ne("announcement"));
                }
                if older_than_days > 0 {
                    let cutoff = now - Duration::days(i64::from(older_than_days));
                    update = update.filter(user_notification::Column::CreatedAt.lt(cutoff));
                }
                let res = update
                    .exec(&txn)
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_mark_notif", &e))?;
                let remaining_unread = user_notification::Entity::find()
                    .filter(user_notification::Column::UserId.eq(actor.id))
                    .filter(user_notification::Column::DeletedAt.is_null())
                    .filter(user_notification::Column::IsRead.eq(false))
                    .count(&txn)
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_mark_notif_cnt", &e))?;
                txn.commit()
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_mark_notif_commit", &e))?;
                let affected = res.rows_affected;
                Ok((
                    StatusCode::OK,
                    AutomationActionOutcome {
                        action: "mark_notifications_read",
                        affected,
                        remaining_unread: Some(remaining_unread),
                        resource_id: None,
                        detail: format!(
                            "已将 {affected} 条通知标为已读，当前剩余未读 {remaining_unread} 条。"
                        ),
                    },
                ))
            }
            AutomationActionBody::PublishTalk { title, content } => {
                let db = &state_op.db;
                let nickname = user::Entity::find_by_id(actor.id)
                    .one(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_talk_actor", &e))?
                    .map(|u| u.nickname)
                    .unwrap_or_else(|| "Admin".to_owned());
                let clean_title = title.unwrap_or_default().trim().to_owned();
                let clean_content = content.trim().to_owned();
                let saved = talk::ActiveModel {
                    title: Set(Some(clean_title.clone())),
                    content: Set(clean_content),
                    user_id: Set(actor.id),
                    author: Set(nickname),
                    src: Set("talk".to_owned()),
                    cat: Set("愿".to_owned()),
                    v: Set(0),
                    approved: Set(1),
                    created_at: Set(now),
                    updated_at: Set(now),
                    ..Default::default()
                }
                .insert(db)
                .await
                .map_err(|e| envelope::db_err("v1_auto_publish_talk", &e))?;
                domain_events::record(
                    db,
                    "talk.created",
                    "talk",
                    saved.id,
                    Some(actor.id),
                    json!({"title": clean_title, "via": "automation"}),
                )
                .await;
                Ok((
                    StatusCode::OK,
                    AutomationActionOutcome {
                        action: "publish_talk",
                        affected: 1,
                        remaining_unread: None,
                        resource_id: Some(saved.id),
                        detail: format!("已按计划发布说说 #{}。", saved.id),
                    },
                ))
            }
            AutomationActionBody::PublishArticle { article_id } => {
                let txn = state_op
                    .db
                    .begin()
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_publish_article_tx", &e))?;
                let Some(existing) = note::Entity::find_by_id(article_id)
                    .filter(note::Column::DraftOf.is_null())
                    .one(&txn)
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_publish_article_find", &e))?
                else {
                    return Err(envelope::err(
                        StatusCode::NOT_FOUND,
                        "article_not_found",
                        format!("未找到可公开的文章 #{article_id}"),
                    ));
                };
                let already_public =
                    existing.is_public && existing.status.as_deref() == Some("public");
                let affected = if already_public {
                    0
                } else {
                    let res = note::Entity::update_many()
                        .col_expr(note::Column::IsPublic, Expr::value(true))
                        .col_expr(note::Column::Status, Expr::value(Some("public".to_owned())))
                        .col_expr(note::Column::UpdatedAt, Expr::value(now))
                        .filter(note::Column::Id.eq(article_id))
                        .filter(note::Column::DraftOf.is_null())
                        .exec(&txn)
                        .await
                        .map_err(|e| envelope::db_err("v1_auto_publish_article", &e))?;
                    res.rows_affected
                };
                txn.commit()
                    .await
                    .map_err(|e| envelope::db_err("v1_auto_publish_article_commit", &e))?;
                if affected > 0 {
                    emit_article_change(&state_op.db, RagEventKind::Upsert, article_id, now).await;
                }
                let title = existing.title;
                let detail = if already_public {
                    format!("文章 #{article_id}《{title}》已处于公开状态，无需重复修改。")
                } else {
                    format!("已按计划公开文章 #{article_id}《{title}》。")
                };
                Ok((
                    StatusCode::OK,
                    AutomationActionOutcome {
                        action: "publish_article",
                        affected,
                        remaining_unread: None,
                        resource_id: Some(article_id),
                        detail,
                    },
                ))
            }
        }
    })
    .await
}
