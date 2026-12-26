#![allow(unused_imports)]
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::{Duration, NaiveDate};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, EntityTrait, IsolationLevel, QueryFilter, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::{
    authz,
    entity::{
        announcement, category, dashboard_todo, note, note_comment, tag_one, tag_two, talk, user,
    },
    routes::{
        announcement_actions::{
            self, Action as AnnouncementAction, Fields as AnnouncementFields,
            Intent as AnnouncementIntent, Target as AnnouncementTarget,
        },
        note_tags, notice, quota as quota_route, quota_actions, talks, AppState,
    },
};

use super::super::{
    auth::{now_local, require_admin},
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
    me::{AffectedResult, IdsBody},
    rag_webhook::{emit_article_change, RagEventKind},
};

#[derive(Deserialize, Serialize)]
pub struct ModerationActionBody {
    pub resource: String,
    pub action: String,
    pub ids: Vec<i32>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `POST /api/v1/admin/moderation/actions`
pub async fn moderation_actions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<ModerationActionBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.ids.is_empty() {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_ids",
            "请指定要审核的记录编号",
        );
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/admin/moderation/actions".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let now = now_local();
        let affected = match (body.resource.as_str(), body.action.as_str()) {
            ("comment", "approve") => {
                let txn = db
                    .begin()
                    .await
                    .map_err(|e| envelope::db_err("v1_mod_comment_approve_txn", &e))?;
                let rows = note_comment::Entity::find()
                    .filter(note_comment::Column::Id.is_in(body.ids.clone()))
                    .filter(note_comment::Column::IsDeleted.eq(0))
                    .all(&txn)
                    .await
                    .map_err(|e| envelope::db_err("v1_mod_comment_approve_find", &e))?;
                let res = note_comment::Entity::update_many()
                    .col_expr(note_comment::Column::Approved, Expr::value(1i16))
                    .col_expr(
                        note_comment::Column::RejectReason,
                        Expr::value(Option::<String>::None),
                    )
                    .col_expr(note_comment::Column::UpdatedAt, Expr::value(now))
                    .filter(note_comment::Column::Id.is_in(body.ids))
                    .exec(&txn)
                    .await
                    .map_err(|e| envelope::db_err("v1_mod_comment_approve", &e))?;
                notify_approved_comments(&txn, &rows).await;
                txn.commit()
                    .await
                    .map_err(|e| envelope::db_err("v1_mod_comment_approve_commit", &e))?;
                res.rows_affected
            }
            ("comment", "reject") => {
                note_comment::Entity::update_many()
                    .col_expr(note_comment::Column::Approved, Expr::value(2i16))
                    .col_expr(note_comment::Column::RejectReason, Expr::value(body.reason))
                    .col_expr(note_comment::Column::UpdatedAt, Expr::value(now))
                    .filter(note_comment::Column::Id.is_in(body.ids))
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_mod_comment_reject", &e))?
                    .rows_affected
            }
            ("comment", "delete") => {
                note_comment::Entity::update_many()
                    .col_expr(note_comment::Column::IsDeleted, Expr::value(1i16))
                    .col_expr(note_comment::Column::UpdatedAt, Expr::value(now))
                    .filter(note_comment::Column::Id.is_in(body.ids))
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_mod_comment_delete", &e))?
                    .rows_affected
            }
            ("guestbook", "approve") => moderate_guestbook_rows(db, &body.ids, 1i16, None, now)
                .await
                .map_err(|resp| *resp)?,
            ("guestbook", "reject") => {
                moderate_guestbook_rows(db, &body.ids, 2i16, body.reason.clone(), now)
                    .await
                    .map_err(|resp| *resp)?
            }
            ("guestbook", "delete") => {
                talk::Entity::delete_many()
                    .filter(talk::Column::Src.eq("board"))
                    .filter(talk::Column::Id.is_in(body.ids))
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_mod_board_delete", &e))?
                    .rows_affected
            }
            _ => {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_moderation_action",
                    "不支持的审核资源或动作",
                ));
            }
        };
        Ok((StatusCode::OK, AffectedResult { affected }))
    })
    .await
}

async fn moderate_guestbook_rows(
    db: &sea_orm::DatabaseConnection,
    ids: &[i32],
    approved: i16,
    reason: Option<String>,
    now: chrono::NaiveDateTime,
) -> Result<u64, Box<Response>> {
    let txn = db
        .begin()
        .await
        .map_err(|e| Box::new(envelope::db_err("v1_mod_board_txn", &e)))?;
    let rows = talk::Entity::find()
        .filter(talk::Column::Src.eq("board"))
        .filter(talk::Column::Id.is_in(ids.to_vec()))
        .all(&txn)
        .await
        .map_err(|e| Box::new(envelope::db_err("v1_mod_board_find", &e)))?;
    let res = talk::Entity::update_many()
        .col_expr(talk::Column::Approved, Expr::value(approved))
        .col_expr(talk::Column::RejectReason, Expr::value(reason.clone()))
        .col_expr(talk::Column::UpdatedAt, Expr::value(now))
        .filter(talk::Column::Src.eq("board"))
        .filter(talk::Column::Id.is_in(ids.to_vec()))
        .exec(&txn)
        .await
        .map_err(|e| Box::new(envelope::db_err("v1_mod_board_update", &e)))?;
    for row in &rows {
        if row.user_id <= 0 || row.approved == approved {
            continue;
        }
        let eff_reason = if approved == 2 {
            reason.as_deref().or(row.ai_reason.as_deref())
        } else {
            None
        };
        if let Some((title, body)) =
            talks::review_notice_text(approved, &talks::talk_brief(&row.content), eff_reason)
        {
            let _ = notice::push_notice_checked(
                &txn,
                row.user_id,
                &title,
                Some(body),
                Some(format!("/guestbook?lid={}", row.id)),
            )
            .await;
        }
    }
    txn.commit()
        .await
        .map_err(|e| Box::new(envelope::db_err("v1_mod_board_commit", &e)))?;
    Ok(res.rows_affected)
}

async fn notify_approved_comments<C: sea_orm::ConnectionTrait>(
    db: &C,
    rows: &[note_comment::Model],
) {
    for row in rows {
        if row.approved == 1 {
            continue;
        }
        let Some(recipient) = row
            .reply_to_uid
            .filter(|uid| *uid > 0 && *uid != row.user_id)
        else {
            continue;
        };
        let brief = talks::talk_brief(&row.content);
        let _ = notice::push_notice_checked(
            db,
            recipient,
            "收到一条新回复",
            Some(format!("你的评论收到一条回复：{brief}")),
            Some(format!("/article/{}#comment-{}", row.note_id, row.id)),
        )
        .await;
    }
}

#[derive(Deserialize, Serialize)]
pub struct AdminCommentReplyBody {
    pub content: String,
}

#[derive(Serialize)]
pub struct AdminCommentReplyResult {
    pub id: i32,
    pub note_id: i32,
    pub parent_id: i32,
    pub root_id: i32,
    pub url: String,
}

/// `POST /api/v1/admin/comments/{id}/reply`
pub async fn reply_comment(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(comment_id): Path<i32>,
    Json(body): Json<AdminCommentReplyBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if comment_id <= 0 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_comment_id",
            "评论编号无效",
        );
    }
    let content = body.content.trim().to_owned();
    if content.is_empty() || content.chars().count() > 300 || content.contains('\0') {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_reply",
            "回复正文不能为空，且不能超过 300 字",
        );
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: format!("/api/v1/admin/comments/{comment_id}/reply"),
        key: k,
        request_hash: hash_payload(&body),
    });
    let db = &state.db;
    run_idempotent(&state.db, ctx, || async move {
        let Some(parent) = note_comment::Entity::find_by_id(comment_id)
            .filter(note_comment::Column::IsDeleted.eq(0))
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_reply_find_comment", &e))?
        else {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "not_found",
                "目标评论不存在或已被删除",
            ));
        };
        let root_id = parent.root_id.unwrap_or(parent.id);
        let now = now_local();
        let saved = note_comment::ActiveModel {
            note_id: Set(parent.note_id),
            user_id: Set(actor.id),
            content: Set(content.clone()),
            root_id: Set(Some(root_id)),
            parent_id: Set(Some(parent.id)),
            reply_to_uid: Set(Some(parent.user_id)),
            approved: Set(1),
            is_deleted: Set(0),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| envelope::db_err("v1_reply_insert_comment", &e))?;

        let url = format!("/article/{}#comment-{}", saved.note_id, saved.id);
        if parent.user_id > 0 && parent.user_id != actor.id {
            let brief = talks::talk_brief(&content);
            let _ = notice::push_notice_checked(
                db,
                parent.user_id,
                "站长回复了你的评论",
                Some(format!("站长回复：{brief}")),
                Some(url.clone()),
            )
            .await;
        }
        super::super::domain_events::record(
            db,
            "comment.replied",
            "comment",
            saved.id,
            Some(actor.id),
            serde_json::json!({"note_id": saved.note_id, "parent_id": parent.id}),
        )
        .await;
        Ok((
            StatusCode::CREATED,
            AdminCommentReplyResult {
                id: saved.id,
                note_id: saved.note_id,
                parent_id: parent.id,
                root_id,
                url,
            },
        ))
    })
    .await
}
