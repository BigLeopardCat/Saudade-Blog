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
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_article_id",
            "文章编号无效",
        );
    }
    if body.title.is_none()
        && body.content.is_none()
        && body.description.is_none()
        && body.category_id.is_none()
        && body.tag_names.is_none()
    {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_patch",
            "请至少提供一个要修改的字段",
        );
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
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_ids",
            "请指定至少一篇文章编号",
        );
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
                    .col_expr(
                        note::Column::Status,
                        Expr::value(Some("private".to_owned())),
                    )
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
