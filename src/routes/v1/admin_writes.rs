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

use super::{
    auth::{now_local, require_admin},
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
    me::{AffectedResult, IdsBody},
    rag_webhook::{emit_article_change, RagEventKind},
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

const MAX_ARTICLE_TITLE_CHARS: usize = 200;
const MAX_ARTICLE_DESC_CHARS: usize = 500;
const MAX_ARTICLE_CONTENT_CHARS: usize = 200_000;

#[derive(Deserialize, Serialize)]
pub struct CreateArticleBody {
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category_id: Option<i32>,
    #[serde(default, rename = "tags")]
    pub tag_names: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize)]
pub struct UpdateArticleBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category_id: Option<i32>,
    #[serde(default, rename = "tags")]
    pub tag_names: Option<Vec<String>>,
}

#[derive(Serialize)]
pub struct AdminArticleDraftResult {
    pub id: i32,
    pub title: String,
    pub status: String,
    pub is_public: bool,
    pub description: Option<String>,
    pub editor_url: String,
    pub content_chars: usize,
    pub updated_at: String,
}

async fn resolve_tag_names(
    db: &sea_orm::DatabaseConnection,
    tag_names: &[String],
) -> Result<Vec<(i16, i32)>, Response> {
    let mut resolved: Vec<(i16, i32)> = Vec::new();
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
            if !resolved.contains(&(1, t1.id)) {
                resolved.push((1, t1.id));
            }
        } else if let Some(t2) = tag_two::Entity::find()
            .filter(tag_two::Column::Name.eq(name))
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_admin_find_t2", &e))?
        {
            if !resolved.contains(&(2, t2.id)) {
                resolved.push((2, t2.id));
            }
        } else {
            return Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "tag_not_found",
                format!("标签「{name}」不存在，请先创建或检查名称"),
            ));
        }
    }
    Ok(resolved)
}

async fn ensure_category_exists(
    db: &sea_orm::DatabaseConnection,
    category_id: Option<i32>,
) -> Result<Option<i32>, Response> {
    let Some(cid) = category_id else {
        return Ok(None);
    };
    if cid <= 0 {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_category_id",
            "分类编号无效",
        ));
    }
    let exists = category::Entity::find_by_id(cid)
        .one(db)
        .await
        .map_err(|e| envelope::db_err("v1_admin_check_cat", &e))?;
    if exists.is_none() {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "category_not_found",
            format!("分类 #{cid} 不存在"),
        ));
    }
    Ok(Some(cid))
}

fn validate_article_title(raw: &str) -> Result<String, Response> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_title",
            "文章标题不能为空",
        ));
    }
    if trimmed.chars().count() > MAX_ARTICLE_TITLE_CHARS {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "title_too_long",
            format!("文章标题不能超过 {MAX_ARTICLE_TITLE_CHARS} 字"),
        ));
    }
    Ok(trimmed.to_owned())
}

fn validate_article_content(raw: &str) -> Result<String, Response> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_content",
            "文章正文不能为空",
        ));
    }
    if trimmed.chars().count() > MAX_ARTICLE_CONTENT_CHARS {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "content_too_long",
            format!("文章正文不能超过 {MAX_ARTICLE_CONTENT_CHARS} 字"),
        ));
    }
    Ok(trimmed.to_owned())
}

fn validate_article_description(raw: Option<&str>) -> Result<Option<String>, Response> {
    let Some(desc) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if desc.chars().count() > MAX_ARTICLE_DESC_CHARS {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "description_too_long",
            format!("文章摘要不能超过 {MAX_ARTICLE_DESC_CHARS} 字"),
        ));
    }
    Ok(Some(desc.to_owned()))
}

fn build_draft_result(row: note::Model) -> AdminArticleDraftResult {
    let content_chars = row.content.chars().count();
    let editor_url = format!("/dashboard/notes/newnote/{}", row.id);
    AdminArticleDraftResult {
        id: row.id,
        title: row.title,
        status: row.status.unwrap_or_else(|| "draft".to_owned()),
        is_public: row.is_public,
        description: row.description,
        editor_url,
        content_chars,
        updated_at: row.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
    }
}

/// `POST /api/v1/admin/articles` (Tier 2: always creates a non-public draft)
pub async fn create_article(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<CreateArticleBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let title = match validate_article_title(&body.title) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let content = match validate_article_content(&body.content) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let description = match validate_article_description(body.description.as_deref()) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/admin/articles".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let cat_id = ensure_category_exists(db, body.category_id).await?;
        let resolved_tags = match body.tag_names.as_deref() {
            Some(names) => Some(resolve_tag_names(db, names).await?),
            None => None,
        };
        let now = now_local();
        let txn = db
            .begin()
            .await
            .map_err(|e| envelope::db_err("v1_admin_create_article_tx", &e))?;
        let inserted = note::ActiveModel {
            title: Set(title),
            content: Set(content),
            description: Set(description),
            is_top: Set(Some(0)),
            status: Set(Some("draft".to_owned())),
            is_public: Set(false),
            user_id: Set(Some(actor.id)),
            category_id: Set(cat_id),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&txn)
        .await
        .map_err(|e| envelope::db_err("v1_admin_create_article", &e))?;
        if let Some(tags) = resolved_tags {
            note_tags::replace_typed_note_tags(&txn, inserted.id, &tags)
                .await
                .map_err(|e| envelope::db_err("v1_admin_create_article_tags", &e))?;
        }
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_admin_create_article_commit", &e))?;
        Ok((StatusCode::CREATED, build_draft_result(inserted)))
    })
    .await
}

/// `PATCH /api/v1/admin/articles/{id}` (Tier 2: partial edit without changing publish visibility)
pub async fn update_article(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(body): Json<UpdateArticleBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_article_id", "文章编号无效");
    }
    if body.title.is_none()
        && body.content.is_none()
        && body.description.is_none()
        && body.category_id.is_none()
        && body.tag_names.is_none()
    {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_patch", "请至少提供一个要修改的字段");
    }
    let next_title = match body.title.as_deref() {
        Some(raw) => match validate_article_title(raw) {
            Ok(v) => Some(v),
            Err(resp) => return resp,
        },
        None => None,
    };
    let next_content = match body.content.as_deref() {
        Some(raw) => match validate_article_content(raw) {
            Ok(v) => Some(v),
            Err(resp) => return resp,
        },
        None => None,
    };
    let next_desc = match body.description.as_deref() {
        Some(raw) => match validate_article_description(Some(raw)) {
            Ok(v) => Some(v),
            Err(resp) => return resp,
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
        path: format!("/api/v1/admin/articles/{id}"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let existing = note::Entity::find_by_id(id)
            .filter(note::Column::DraftOf.is_null())
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_admin_update_article_find", &e))?
            .ok_or_else(|| {
                envelope::err(StatusCode::NOT_FOUND, "article_not_found", "未找到该文章")
            })?;
        let next_cat = if body.category_id.is_some() {
            Some(ensure_category_exists(db, body.category_id).await?)
        } else {
            None
        };
        let resolved_tags = match body.tag_names.as_deref() {
            Some(names) => Some(resolve_tag_names(db, names).await?),
            None => None,
        };
        let now = now_local();
        let txn = db
            .begin()
            .await
            .map_err(|e| envelope::db_err("v1_admin_update_article_tx", &e))?;
        let mut active: note::ActiveModel = existing.into();
        if let Some(title) = next_title {
            active.title = Set(title);
        }
        if let Some(content) = next_content {
            active.content = Set(content);
        }
        if let Some(desc) = next_desc {
            active.description = Set(desc);
        }
        if let Some(cat) = next_cat {
            active.category_id = Set(cat);
        }
        active.updated_at = Set(now);
        let updated = active
            .update(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_admin_update_article", &e))?;
        if let Some(tags) = resolved_tags {
            note_tags::replace_typed_note_tags(&txn, updated.id, &tags)
                .await
                .map_err(|e| envelope::db_err("v1_admin_update_article_tags", &e))?;
        }
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_admin_update_article_commit", &e))?;
        if updated.is_public {
            emit_article_change(db, RagEventKind::Upsert, updated.id, now).await;
        }
        Ok((StatusCode::OK, build_draft_result(updated)))
    })
    .await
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
                    emit_article_change(db, RagEventKind::Upsert, *id, now).await;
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
                    emit_article_change(db, RagEventKind::Delete, *id, now).await;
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
                let resolved = resolve_tag_names(db, &tag_names).await?;
                let txn = db
                    .begin()
                    .await
                    .map_err(|e| envelope::db_err("v1_admin_set_tags_tx", &e))?;
                for &nid in &ids {
                    note_tags::replace_typed_note_tags(&txn, nid, &resolved)
                        .await
                        .map_err(|e| envelope::db_err("v1_admin_replace_tags", &e))?;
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
                    emit_article_change(db, RagEventKind::Upsert, *id, now).await;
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
                    emit_article_change(db, RagEventKind::Delete, *id, now).await;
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
            ("guestbook", "approve") => {
                moderate_guestbook_rows(db, &body.ids, 1i16, None, now)
                    .await
                    .map_err(|resp| *resp)?
            }
            ("guestbook", "reject") => {
                moderate_guestbook_rows(db, &body.ids, 2i16, body.reason.clone(), now)
                    .await
                    .map_err(|resp| *resp)?
            }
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
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_comment_id", "评论编号无效");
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
        super::domain_events::record(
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
        let txn = state_op
            .db
            .begin_with_config(Some(IsolationLevel::Serializable), None)
            .await
            .map_err(|e| envelope::db_err("v1_create_announcement_txn", &e))?;
        let outcome = announcement_actions::apply_current(
            &txn,
            AnnouncementIntent {
                action: AnnouncementAction::Create,
                target: None,
                fields: AnnouncementFields {
                    title: Some(body.title.trim().to_owned()),
                    content: Some(body.content.trim().to_owned()),
                },
            },
        )
        .await
        .map_err(|e| envelope::db_err("v1_create_announcement", &e))?;
        let created_id = outcome
            .state
            .after
            .and_then(|a| a.id)
            .ok_or_else(|| {
                envelope::err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "announcement_create_missing",
                    "公告写入后缺少编号",
                )
            })?;
        let row = announcement::Entity::find_by_id(created_id)
            .one(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_create_announcement_read", &e))?
            .ok_or_else(|| {
                envelope::err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "announcement_create_missing",
                    "未能读取新建公告",
                )
            })?;
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_create_announcement_commit", &e))?;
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
fn is_serialization_conflict<E: std::fmt::Display>(err: &E) -> bool {
    let msg = err.to_string();
    msg.contains("40001") || msg.contains("could not serialize access")
}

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
    let ids = body.ids.clone();
    run_idempotent(&state.db, ctx, || async move {
        let mut last_err: Option<Response> = None;
        for attempt in 0..3 {
            let txn = state_op
                .db
                .begin_with_config(Some(IsolationLevel::Serializable), None)
                .await
                .map_err(|e| envelope::db_err("v1_delete_announcements_txn", &e))?;
            let existing = match announcement::Entity::find()
                .filter(announcement::Column::Id.is_in(ids.clone()))
                .all(&txn)
                .await
            {
                Ok(rows) => rows,
                Err(e) if attempt < 2 && is_serialization_conflict(&e) => {
                    let _ = txn.rollback().await;
                    continue;
                }
                Err(e) => return Err(envelope::db_err("v1_delete_announcements_find", &e)),
            };
            let mut affected = 0u64;
            let mut retry_conflict = false;
            for row in existing {
                match announcement_actions::apply_current(
                    &txn,
                    AnnouncementIntent {
                        action: AnnouncementAction::Delete,
                        target: Some(AnnouncementTarget {
                            id: Some(row.id),
                            title: None,
                        }),
                        fields: AnnouncementFields::default(),
                    },
                )
                .await
                {
                    Ok(outcome) => {
                        if outcome.changed {
                            affected += 1;
                        }
                    }
                    Err(e) if attempt < 2 && is_serialization_conflict(&e) => {
                        let _ = txn.rollback().await;
                        retry_conflict = true;
                        break;
                    }
                    Err(e) => return Err(envelope::db_err("v1_delete_announcements", &e)),
                }
            }
            if retry_conflict {
                continue;
            }
            match txn.commit().await {
                Ok(()) => return Ok((StatusCode::OK, AffectedResult { affected })),
                Err(e) if attempt < 2 && is_serialization_conflict(&e) => {
                    last_err = Some(envelope::db_err("v1_delete_announcements_commit", &e));
                    continue;
                }
                Err(e) => return Err(envelope::db_err("v1_delete_announcements_commit", &e)),
            }
        }
        Err(last_err.unwrap_or_else(|| {
            envelope::err(
                StatusCode::SERVICE_UNAVAILABLE,
                "serialization_conflict",
                "并发冲突，请稍后重试",
            )
        }))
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
                    .unwrap_or(notice::DEFAULT_TITLE);
                notice::push_notice_checked(db, target.id, title, Some(content.to_owned()), None)
                    .await
                    .map_err(|msg| {
                        envelope::err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "v1_account_notify_failed",
                            msg,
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
            "reset_quota" => {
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
            other => {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_action",
                    format!("不支持的账号操作：{other}"),
                ));
            }
        }

        let txn = db
            .begin()
            .await
            .map_err(|e| envelope::db_err("v1_account_txn", &e))?;
        let updated = active
            .update(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_account_update", &e))?;
        if let Some((notice_title, notice_body)) =
            account_change_notice(&body.action, &target.role, &updated)
        {
            let _ = notice::push_notice_checked(&txn, updated.id, notice_title, Some(notice_body), None)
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
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_request_id", "申请编号无效");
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

fn account_change_notice(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::user_notification;
    use axum::body::to_bytes;
    use axum::http::header::{AUTHORIZATION, HeaderName};
    use axum::http::HeaderValue;
    use sea_orm::{ConnectionTrait, Database, DatabaseBackend, Statement};
    use serde_json::Value;

    fn sample_user(role: &str) -> user::Model {
        user::Model {
            id: 42,
            username: "alice".to_owned(),
            nickname: "Alice".to_owned(),
            nickname_auto_renamed: 0,
            avatar: None,
            password: String::new(),
            role: role.to_owned(),
            status: authz::STATUS_ACTIVE,
            token_version: 0,
            chat_quota_used: 0,
            muted_until: None,
        }
    }

    #[test]
    fn account_change_notice_covers_all_mutating_actions() {
        let u = sample_user("admin");
        for (act, expected_title) in [
            ("freeze", "账号已被冻结"),
            ("unfreeze", "账号已解冻"),
            ("mute", "账号已被禁言"),
            ("unmute", "账号已解除禁言"),
            ("set_role", "账号身份已变更"),
        ] {
            let (title, body) = account_change_notice(act, "user", &u)
                .expect("mutating account action should emit a user notice");
            assert_eq!(title, expected_title);
            assert!(!body.is_empty());
        }
        assert!(account_change_notice("notify", "user", &u).is_none());
    }

    fn test_state(db: sea_orm::DatabaseConnection) -> Arc<AppState> {
        Arc::new(AppState {
            db,
            rate_limiter: crate::rate_limiter::LoginRateLimiter::new(5, 60, 300),
            post_limiter: crate::risk::PostRateLimiter::default(),
            report_limiter: crate::rate_limiter::LoginRateLimiter::new(120, 60, 300),
        })
    }

    fn bearer_headers(uid: i32, role: &str, idem_key: Option<&str>) -> HeaderMap {
        let token = crate::auth_jwt::create_token(uid, role, 0);
        let mut headers = HeaderMap::new();
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
        );
        if let Some(key) = idem_key {
            headers.insert(
                HeaderName::from_static("idempotency-key"),
                HeaderValue::from_str(key).unwrap(),
            );
        }
        headers
    }

    async fn insert_test_user(db: &sea_orm::DatabaseConnection, role: &str) -> i32 {
        let name = format!("v1test_{}", uuid::Uuid::new_v4().simple());
        db.query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO \"user\" (username, nickname, password, role, status, token_version) \
             VALUES ($1, $1, 'fixture', $2, 0, 0) RETURNING id",
            vec![name.into(), role.into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "id")
        .unwrap()
    }

    async fn response_json(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let val: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, val)
    }

    #[tokio::test]
    async fn postgres_v1_announcement_fanout_idempotency_and_delete_cleanup() {
        let Ok(url) = std::env::var("TEST_PG_URL") else {
            return;
        };
        let db = Database::connect(url).await.unwrap();
        let state = test_state(db);
        let admin_id = insert_test_user(&state.db, "admin").await;
        let member_id = insert_test_user(&state.db, "user").await;
        let idem_key = format!("idem-ann-{}", uuid::Uuid::new_v4().simple());
        let title = format!("v1_ann_{}", uuid::Uuid::new_v4().simple());

        // Non-admin caller must be rejected with 403.
        let (st_forbid, _) = response_json(
            create_announcement(
                State(Arc::clone(&state)),
                bearer_headers(member_id, "user", None),
                Json(AnnouncementBody {
                    title: title.clone(),
                    content: "forbidden".to_owned(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st_forbid, StatusCode::FORBIDDEN);

        // Admin creation writes announcement + fans out user_notification atomically.
        let (st1, body1) = response_json(
            create_announcement(
                State(Arc::clone(&state)),
                bearer_headers(admin_id, "admin", Some(&idem_key)),
                Json(AnnouncementBody {
                    title: title.clone(),
                    content: "全站测试公告正文".to_owned(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st1, StatusCode::CREATED, "body={body1}");
        let ann_id = body1["data"]["id"].as_i64().unwrap() as i32;

        // Idempotent replay with same key returns the same id without duplicating announcements.
        let (st2, body2) = response_json(
            create_announcement(
                State(Arc::clone(&state)),
                bearer_headers(admin_id, "admin", Some(&idem_key)),
                Json(AnnouncementBody {
                    title: title.clone(),
                    content: "全站测试公告正文".to_owned(),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st2, StatusCode::CREATED);
        assert_eq!(body2["data"]["id"].as_i64().unwrap() as i32, ann_id);

        let copies = user_notification::Entity::find()
            .filter(user_notification::Column::AnnouncementId.eq(ann_id))
            .filter(user_notification::Column::Kind.eq("announcement"))
            .all(&state.db)
            .await
            .unwrap();
        assert!(copies.iter().any(|n| n.user_id == member_id && !n.is_read));

        // Deletion via v1 removes the announcement and cascades its notification copies.
        let (st_del, body_del) = response_json(
            delete_announcements(
                State(Arc::clone(&state)),
                bearer_headers(admin_id, "admin", None),
                Json(IdsBody { ids: vec![ann_id] }),
            )
            .await,
        )
        .await;
        assert_eq!(st_del, StatusCode::OK, "body={body_del}");
        assert_eq!(body_del["data"]["affected"].as_u64(), Some(1));
        let remaining = user_notification::Entity::find()
            .filter(user_notification::Column::AnnouncementId.eq(ann_id))
            .all(&state.db)
            .await
            .unwrap();
        assert!(remaining.is_empty());

        // Cleanup test accounts and idempotency record.
        let _ = state
            .db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "DELETE FROM api_idempotency_key WHERE actor_id = $1",
                vec![admin_id.into()],
            ))
            .await;
        let _ = user::Entity::delete_many()
            .filter(user::Column::Id.is_in(vec![admin_id, member_id]))
            .exec(&state.db)
            .await;
    }

    #[tokio::test]
    async fn postgres_v1_moderation_and_account_actions_emit_user_notices() {
        let Ok(url) = std::env::var("TEST_PG_URL") else {
            return;
        };
        let db = Database::connect(url).await.unwrap();
        let state = test_state(db);
        let admin_id = insert_test_user(&state.db, "admin").await;
        let author_id = insert_test_user(&state.db, "user").await;

        let lantern_id: i32 = state
            .db
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "INSERT INTO talk (title, content, cat, v, author, user_id, src, approved, created_at, updated_at) \
                 VALUES ('', '测试河灯内容', '愿', 0, 'tester', $1, 'board', 0, localtimestamp, localtimestamp) RETURNING id",
                vec![author_id.into()],
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get("", "id")
            .unwrap();

        let (st_mod, body_mod) = response_json(
            moderation_actions(
                State(Arc::clone(&state)),
                bearer_headers(admin_id, "admin", None),
                Json(ModerationActionBody {
                    resource: "guestbook".to_owned(),
                    action: "approve".to_owned(),
                    ids: vec![lantern_id],
                    reason: None,
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st_mod, StatusCode::OK, "body={body_mod}");

        let (st_notify, body_notify) = response_json(
            account_action(
                State(Arc::clone(&state)),
                bearer_headers(admin_id, "admin", None),
                Path(author_id),
                Json(AccountActionBody {
                    action: "notify".to_owned(),
                    role: None,
                    duration_hours: None,
                    title: Some("站务测试".to_owned()),
                    content: Some("请查收消息".to_owned()),
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st_notify, StatusCode::OK, "body={body_notify}");

        let (st_mute, body_mute) = response_json(
            account_action(
                State(Arc::clone(&state)),
                bearer_headers(admin_id, "admin", None),
                Path(author_id),
                Json(AccountActionBody {
                    action: "mute".to_owned(),
                    role: None,
                    duration_hours: Some(12),
                    title: None,
                    content: None,
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st_mute, StatusCode::OK, "body={body_mute}");

        // Freeze sets STATUS_FROZEN (1) and blocks the target's JWT; unfreeze restores STATUS_ACTIVE (0).
        let (st_freeze, body_freeze) = response_json(
            account_action(
                State(Arc::clone(&state)),
                bearer_headers(admin_id, "admin", None),
                Path(author_id),
                Json(AccountActionBody {
                    action: "freeze".to_owned(),
                    role: None,
                    duration_hours: None,
                    title: None,
                    content: None,
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st_freeze, StatusCode::OK, "body={body_freeze}");
        assert_eq!(
            body_freeze["data"]["status"].as_i64(),
            Some(i64::from(authz::STATUS_FROZEN))
        );
        let frozen_check = crate::routes::v1::auth::require_user(
            &state.db,
            &bearer_headers(author_id, "user", None),
        )
        .await;
        assert!(frozen_check.is_err(), "frozen account JWT must be rejected");

        let (st_unfreeze, body_unfreeze) = response_json(
            account_action(
                State(Arc::clone(&state)),
                bearer_headers(admin_id, "admin", None),
                Path(author_id),
                Json(AccountActionBody {
                    action: "unfreeze".to_owned(),
                    role: None,
                    duration_hours: None,
                    title: None,
                    content: None,
                }),
            )
            .await,
        )
        .await;
        assert_eq!(st_unfreeze, StatusCode::OK, "body={body_unfreeze}");
        assert_eq!(
            body_unfreeze["data"]["status"].as_i64(),
            Some(i64::from(authz::STATUS_ACTIVE))
        );

        let notices = user_notification::Entity::find()
            .filter(user_notification::Column::UserId.eq(author_id))
            .filter(user_notification::Column::Kind.eq(notice::KIND_NOTICE))
            .all(&state.db)
            .await
            .unwrap();
        assert_eq!(notices.len(), 5, "expected 5 KIND_NOTICE notifications for author_id");
        assert!(notices
            .iter()
            .any(|n| n.link.as_deref() == Some(format!("/guestbook?lid={lantern_id}").as_str())));
        assert!(notices.iter().any(|n| n.title == "站务测试"));
        assert!(notices.iter().any(|n| n.title == "账号已被禁言"));
        assert!(notices.iter().any(|n| n.title == "账号已被冻结"));
        assert!(notices.iter().any(|n| n.title == "账号已解冻"));

        // Cleanup test records.
        let _ = talk::Entity::delete_by_id(lantern_id).exec(&state.db).await;
        let _ = user_notification::Entity::delete_many()
            .filter(user_notification::Column::UserId.eq(author_id))
            .exec(&state.db)
            .await;
        let _ = user::Entity::delete_many()
            .filter(user::Column::Id.is_in(vec![admin_id, author_id]))
            .exec(&state.db)
            .await;
    }
}
