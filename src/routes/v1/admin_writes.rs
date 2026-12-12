//! Admin unified resource write endpoints (`/api/v1/admin/*`).
//!
//! All endpoints enforce RBAC (`authz`), support standard `Idempotency-Key` deduplication,
//! and emit non-blocking RAG webhooks when public article visibility or content changes.

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::{Duration, NaiveDate};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::{
    authz,
    entity::{
        announcement, category, dashboard_todo, note, note_comment, note_tag, tag_one, tag_two,
        talk, user, user_notification,
    },
    routes::AppState,
};

use super::{
    auth::{now_local, require_admin},
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
    me::{AffectedResult, IdsBody},
    rag_webhook::{notify_article_change, RagEventKind},
};

#[derive(Deserialize, Serialize)]
pub struct ArticleActionBody {
    pub action: String,
    pub article_ids: Vec<i32>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub category_id: Option<i32>,
}

/// `POST /api/v1/admin/articles/actions`
pub async fn article_actions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<ArticleActionBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.article_ids.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_ids", "请指定至少一篇文章编号");
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/admin/articles/actions".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let now = now_local();
        let ids = body.article_ids.clone();
        let affected = match body.action.as_str() {
            "publish" => {
                let res = note::Entity::update_many()
                    .col_expr(note::Column::IsPublic, Expr::value(true))
                    .col_expr(note::Column::Status, Expr::value(Some("public".to_owned())))
                    .col_expr(note::Column::UpdatedAt, Expr::value(now))
                    .filter(note::Column::Id.is_in(ids.clone()))
                    .filter(note::Column::DraftOf.is_null())
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_admin_article_publish", &e))?;
                for id in &ids {
                    notify_article_change(RagEventKind::Upsert, *id, now);
                }
                res.rows_affected
            }
            "unpublish" => {
                let res = note::Entity::update_many()
                    .col_expr(note::Column::IsPublic, Expr::value(false))
                    .col_expr(note::Column::Status, Expr::value(Some("private".to_owned())))
                    .col_expr(note::Column::UpdatedAt, Expr::value(now))
                    .filter(note::Column::Id.is_in(ids.clone()))
                    .filter(note::Column::DraftOf.is_null())
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_admin_article_unpublish", &e))?;
                for id in &ids {
                    notify_article_change(RagEventKind::Delete, *id, now);
                }
                res.rows_affected
            }
            "pin" | "unpin" => {
                let flag = if body.action == "pin" { 1i32 } else { 0i32 };
                let res = note::Entity::update_many()
                    .col_expr(note::Column::IsTop, Expr::value(Some(flag)))
                    .col_expr(note::Column::UpdatedAt, Expr::value(now))
                    .filter(note::Column::Id.is_in(ids))
                    .filter(note::Column::DraftOf.is_null())
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_admin_article_pin", &e))?;
                res.rows_affected
            }
            "set_tags" => {
                let tag_names = body.tags.unwrap_or_default();
                let mut resolved: Vec<(Option<i32>, Option<i32>)> = Vec::new();
                for raw in tag_names {
                    let name = raw.trim();
                    if name.is_empty() {
                        continue;
                    }
                    if let Some(t1) = tag_one::Entity::find()
                        .filter(tag_one::Column::Name.eq(name))
                        .one(db)
                        .await
                        .map_err(|e| envelope::db_err("v1_admin_find_t1", &e))?
                    {
                        resolved.push((Some(t1.id), None));
                    } else if let Some(t2) = tag_two::Entity::find()
                        .filter(tag_two::Column::Name.eq(name))
                        .one(db)
                        .await
                        .map_err(|e| envelope::db_err("v1_admin_find_t2", &e))?
                    {
                        resolved.push((None, Some(t2.id)));
                    } else {
                        return Err(envelope::err(
                            StatusCode::BAD_REQUEST,
                            "tag_not_found",
                            format!("标签「{name}」不存在，请先创建或检查名称"),
                        ));
                    }
                }
                let txn = db
                    .begin()
                    .await
                    .map_err(|e| envelope::db_err("v1_admin_set_tags_tx", &e))?;
                for &nid in &ids {
                    note_tag::Entity::delete_many()
                        .filter(note_tag::Column::NoteId.eq(nid))
                        .exec(&txn)
                        .await
                        .map_err(|e| envelope::db_err("v1_admin_clear_tags", &e))?;
                    for (idx, (t1, t2)) in resolved.iter().enumerate() {
                        note_tag::ActiveModel {
                            note_id: Set(nid),
                            seq: Set(idx as i16),
                            tag_one_id: Set(*t1),
                            tag_two_id: Set(*t2),
                        }
                        .insert(&txn)
                        .await
                        .map_err(|e| envelope::db_err("v1_admin_insert_tag", &e))?;
                    }
                }
                if let Some(cid) = body.category_id {
                    note::Entity::update_many()
                        .col_expr(note::Column::CategoryId, Expr::value(Some(cid)))
                        .col_expr(note::Column::UpdatedAt, Expr::value(now))
                        .filter(note::Column::Id.is_in(ids.clone()))
                        .exec(&txn)
                        .await
                        .map_err(|e| envelope::db_err("v1_admin_set_cat", &e))?;
                }
                txn.commit()
                    .await
                    .map_err(|e| envelope::db_err("v1_admin_set_tags_commit", &e))?;
                for id in &ids {
                    notify_article_change(RagEventKind::Upsert, *id, now);
                }
                ids.len() as u64
            }
            "delete" => {
                let res = note::Entity::delete_many()
                    .filter(note::Column::Id.is_in(ids.clone()))
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_admin_article_delete", &e))?;
                for id in &ids {
                    notify_article_change(RagEventKind::Delete, *id, now);
                }
                res.rows_affected
            }
            other => {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_action",
                    format!("不支持的文章操作：{other}"),
                ));
            }
        };
        Ok((StatusCode::OK, AffectedResult { affected }))
    })
    .await
}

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
        return envelope::err(StatusCode::BAD_REQUEST, "empty_ids", "请指定要审核的记录编号");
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
            ("comment", "approve") => note_comment::Entity::update_many()
                .col_expr(note_comment::Column::Approved, Expr::value(1i16))
                .col_expr(note_comment::Column::RejectReason, Expr::value(Option::<String>::None))
                .col_expr(note_comment::Column::UpdatedAt, Expr::value(now))
                .filter(note_comment::Column::Id.is_in(body.ids))
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_mod_comment_approve", &e))?
                .rows_affected,
            ("comment", "reject") => note_comment::Entity::update_many()
                .col_expr(note_comment::Column::Approved, Expr::value(2i16))
                .col_expr(note_comment::Column::RejectReason, Expr::value(body.reason))
                .col_expr(note_comment::Column::UpdatedAt, Expr::value(now))
                .filter(note_comment::Column::Id.is_in(body.ids))
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_mod_comment_reject", &e))?
                .rows_affected,
            ("comment", "delete") => note_comment::Entity::update_many()
                .col_expr(note_comment::Column::IsDeleted, Expr::value(1i16))
                .col_expr(note_comment::Column::UpdatedAt, Expr::value(now))
                .filter(note_comment::Column::Id.is_in(body.ids))
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_mod_comment_delete", &e))?
                .rows_affected,
            ("guestbook", "approve") => talk::Entity::update_many()
                .col_expr(talk::Column::Approved, Expr::value(1i16))
                .col_expr(talk::Column::RejectReason, Expr::value(Option::<String>::None))
                .col_expr(talk::Column::UpdatedAt, Expr::value(now))
                .filter(talk::Column::Src.eq("board"))
                .filter(talk::Column::Id.is_in(body.ids))
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_mod_board_approve", &e))?
                .rows_affected,
            ("guestbook", "reject") => talk::Entity::update_many()
                .col_expr(talk::Column::Approved, Expr::value(2i16))
                .col_expr(talk::Column::RejectReason, Expr::value(body.reason))
                .col_expr(talk::Column::UpdatedAt, Expr::value(now))
                .filter(talk::Column::Src.eq("board"))
                .filter(talk::Column::Id.is_in(body.ids))
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_mod_board_reject", &e))?
                .rows_affected,
            ("guestbook", "delete") => talk::Entity::delete_many()
                .filter(talk::Column::Src.eq("board"))
                .filter(talk::Column::Id.is_in(body.ids))
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_mod_board_delete", &e))?
                .rows_affected,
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

#[derive(Deserialize, Serialize)]
pub struct TaxonomyCreateBody {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<i32>,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Serialize)]
pub struct IdCreated {
    pub id: i32,
    pub name: String,
}

/// `POST /api/v1/admin/taxonomy/{resource}` (`category` | `tag`)
pub async fn create_taxonomy(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(resource): Path<String>,
    Json(body): Json<TaxonomyCreateBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let name = body.name.trim().to_owned();
    if name.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_name", "名称不能为空");
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: format!("/api/v1/admin/taxonomy/{resource}"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let created = match resource.as_str() {
            "category" => {
                let model = category::ActiveModel {
                    name: Set(name.clone()),
                    color: Set(body.color),
                    ..Default::default()
                }
                .insert(db)
                .await
                .map_err(|e| envelope::db_err("v1_create_category", &e))?;
                IdCreated { id: model.id, name: model.name }
            }
            "tag" => match body.parent_id {
                Some(pid) => {
                    let model = tag_two::ActiveModel {
                        name: Set(name.clone()),
                        tag_one_id: Set(Some(pid)),
                        color: Set(body.color),
                        level: Set(Some(2)),
                        ..Default::default()
                    }
                    .insert(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_create_tag_two", &e))?;
                    IdCreated { id: model.id, name: model.name }
                }
                None => {
                    let model = tag_one::ActiveModel {
                        name: Set(name.clone()),
                        color: Set(body.color),
                        level: Set(Some(1)),
                        ..Default::default()
                    }
                    .insert(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_create_tag_one", &e))?;
                    IdCreated { id: model.id, name: model.name }
                }
            },
            _ => {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_resource",
                    "资源类型仅支持 category 或 tag",
                ));
            }
        };
        Ok((StatusCode::CREATED, created))
    })
    .await
}

/// `DELETE /api/v1/admin/taxonomy/{resource}/{id}`
pub async fn delete_taxonomy(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((resource, id)): Path<(String, i32)>,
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
        method: "DELETE",
        path: format!("/api/v1/admin/taxonomy/{resource}/{id}"),
        key: k,
        request_hash: hash_payload(&(resource.as_str(), id)),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let affected = match resource.as_str() {
            "category" => category::Entity::delete_by_id(id)
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_delete_category", &e))?
                .rows_affected,
            "tag" => {
                let r1 = tag_one::Entity::delete_by_id(id)
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_delete_tag_one", &e))?
                    .rows_affected;
                if r1 > 0 {
                    r1
                } else {
                    tag_two::Entity::delete_by_id(id)
                        .exec(db)
                        .await
                        .map_err(|e| envelope::db_err("v1_delete_tag_two", &e))?
                        .rows_affected
                }
            }
            _ => {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_resource",
                    "资源类型仅支持 category 或 tag",
                ));
            }
        };
        Ok((StatusCode::OK, AffectedResult { affected }))
    })
    .await
}

#[derive(Deserialize, Serialize)]
pub struct AnnouncementBody {
    pub title: String,
    pub content: String,
}

/// `POST /api/v1/admin/announcements`
pub async fn create_announcement(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<AnnouncementBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.title.trim().is_empty() || body.content.trim().is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_announcement", "公告标题和正文不能为空");
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/admin/announcements".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let now = now_local();
        let row = announcement::ActiveModel {
            title: Set(body.title.trim().to_owned()),
            content: Set(body.content.trim().to_owned()),
            created_at: Set(Some(now)),
            updated_at: Set(Some(now)),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| envelope::db_err("v1_create_announcement", &e))?;
        Ok((
            StatusCode::CREATED,
            super::public::AnnouncementItem {
                id: row.id,
                title: row.title,
                content: row.content,
                created_at: row.created_at.map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
            },
        ))
    })
    .await
}

/// `DELETE /api/v1/admin/announcements`
pub async fn delete_announcements(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<IdsBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.ids.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_ids", "请指定要删除的公告编号");
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "DELETE",
        path: "/api/v1/admin/announcements".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let res = announcement::Entity::delete_many()
            .filter(announcement::Column::Id.is_in(body.ids))
            .exec(db)
            .await
            .map_err(|e| envelope::db_err("v1_delete_announcements", &e))?;
        Ok((StatusCode::OK, AffectedResult { affected: res.rows_affected }))
    })
    .await
}

#[derive(Deserialize, Serialize)]
pub struct TodoCreateBody {
    pub text: String,
    #[serde(default)]
    pub due_date: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct TodoPatchBody {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub done: Option<bool>,
    #[serde(default)]
    pub due_date: Option<String>,
}

/// `POST /api/v1/admin/todos` (Tier 1)
pub async fn create_todo(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<TodoCreateBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let text = body.text.trim().to_owned();
    if text.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_text", "待办内容不能为空");
    }
    let due_date = match body.due_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(d) => Some(d),
            Err(_) => {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_due_date",
                    "日期格式须为 YYYY-MM-DD",
                );
            }
        },
        None => None,
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/admin/todos".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let now = now_local();
        let row = dashboard_todo::ActiveModel {
            user_id: Set(actor.id),
            sort_order: Set(0),
            text: Set(text),
            done: Set(false),
            due_date: Set(due_date),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| envelope::db_err("v1_create_todo", &e))?;
        Ok((
            StatusCode::CREATED,
            super::admin_reads::TodoDto {
                id: row.id,
                text: row.text,
                done: row.done,
                due_date: row.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
                updated_at: row.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
            },
        ))
    })
    .await
}

/// `PATCH /api/v1/admin/todos/{id}` (Tier 1)
pub async fn patch_todo(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(body): Json<TodoPatchBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let due_date = match body.due_date.as_deref() {
        Some("") => Some(None),
        Some(raw) => match NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d") {
            Ok(d) => Some(Some(d)),
            Err(_) => {
                return envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_due_date",
                    "日期格式须为 YYYY-MM-DD",
                );
            }
        },
        None => None,
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "PATCH",
        path: format!("/api/v1/admin/todos/{id}"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let Some(existing) = dashboard_todo::Entity::find_by_id(id)
            .filter(dashboard_todo::Column::UserId.eq(actor.id))
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_find_todo", &e))?
        else {
            return Err(envelope::err(StatusCode::NOT_FOUND, "todo_not_found", "待办不存在"));
        };
        let mut active: dashboard_todo::ActiveModel = existing.into();
        if let Some(t) = body.text.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            active.text = Set(t.to_owned());
        }
        if let Some(done) = body.done {
            active.done = Set(done);
        }
        if let Some(date) = due_date {
            active.due_date = Set(date);
        }
        active.updated_at = Set(now_local());
        let row = active
            .update(db)
            .await
            .map_err(|e| envelope::db_err("v1_update_todo", &e))?;
        Ok((
            StatusCode::OK,
            super::admin_reads::TodoDto {
                id: row.id,
                text: row.text,
                done: row.done,
                due_date: row.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
                updated_at: row.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
            },
        ))
    })
    .await
}

/// `DELETE /api/v1/admin/todos` (Tier 2)
pub async fn delete_todos(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<IdsBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.ids.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_ids", "请指定要删除的待办编号");
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "DELETE",
        path: "/api/v1/admin/todos".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let res = dashboard_todo::Entity::delete_many()
            .filter(dashboard_todo::Column::UserId.eq(actor.id))
            .filter(dashboard_todo::Column::Id.is_in(body.ids))
            .exec(db)
            .await
            .map_err(|e| envelope::db_err("v1_delete_todos", &e))?;
        Ok((StatusCode::OK, AffectedResult { affected: res.rows_affected }))
    })
    .await
}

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
        let Some(target) = user::Entity::find_by_id(target_id)
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_account_find", &e))?
        else {
            return Err(envelope::err(StatusCode::NOT_FOUND, "account_not_found", "目标账号不存在"));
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
                let next_status = if body.action == "freeze" { 0i16 } else { 1i16 };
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
            "notify" => {
                let content = body.content.as_deref().unwrap_or("").trim();
                if content.is_empty() {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "empty_content",
                        "通知正文不能为空",
                    ));
                }
                let title = body
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("站务通知");
                user_notification::ActiveModel {
                    user_id: Set(target.id),
                    kind: Set("admin_notice".to_owned()),
                    title: Set(title.to_owned()),
                    content: Set(Some(content.to_owned())),
                    is_read: Set(false),
                    created_at: Set(now_local()),
                    ..Default::default()
                }
                .insert(db)
                .await
                .map_err(|e| envelope::db_err("v1_account_notify", &e))?;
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
            other => {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_action",
                    format!("不支持的账号操作：{other}"),
                ));
            }
        }

        let updated = active
            .update(db)
            .await
            .map_err(|e| envelope::db_err("v1_account_update", &e))?;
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
