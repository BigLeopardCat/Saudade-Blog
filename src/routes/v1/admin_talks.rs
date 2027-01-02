//! Unified `/api/v1/admin/talks` CRUD endpoints for administrator posts ("说说").
//!
//! Strictly isolated to `talk.src = 'talk'` — guestbook entries (`src = 'board'`)
//! are never visible or mutable through these routes.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

use crate::{
    entity::{talk, user},
    routes::AppState,
};

use super::{
    auth::{now_local, require_admin},
    domain_events, envelope,
    idempotency::{self, IdempotencyContext},
};

#[derive(Debug, Deserialize)]
pub struct TalkListQuery {
    pub q: Option<String>,
    pub before: Option<i32>,
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct TalkItem {
    pub id: i32,
    pub title: String,
    pub content: String,
    pub author: String,
    pub user_id: i32,
    pub created_at: String,
    pub updated_at: String,
}

impl From<talk::Model> for TalkItem {
    fn from(row: talk::Model) -> Self {
        Self {
            id: row.id,
            title: row.title.unwrap_or_default(),
            content: row.content,
            author: row.author,
            user_id: row.user_id,
            created_at: row.created_at.format("%Y-%m-%d %H:%M:%S").to_string(),
            updated_at: row.updated_at.format("%Y-%m-%d %H:%M:%S").to_string(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CreateTalkBody {
    pub title: Option<String>,
    pub content: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct UpdateTalkBody {
    pub title: Option<String>,
    pub content: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct DeleteTalksBody {
    pub ids: Vec<i32>,
}

fn validate_title(title: &str) -> Result<(), &'static str> {
    if title.chars().count() > 100 || title.chars().any(char::is_control) {
        return Err("说说标题不能超过 100 字且不能包含控制字符");
    }
    Ok(())
}

fn validate_content(content: &str) -> Result<(), &'static str> {
    if content.trim().is_empty() || content.chars().count() > 500 || content.contains('\0') {
        return Err("说说正文不能为空，且长度不能超过 500 字");
    }
    Ok(())
}

/// `GET /api/v1/admin/talks`
pub async fn list_talks(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TalkListQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let mut base = talk::Entity::find().filter(talk::Column::Src.eq("talk"));
    if let Some(keyword) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", crate::search_core::like_escape(keyword));
        base = base.filter(
            Condition::any()
                .add(sea_orm::sea_query::extension::postgres::PgExpr::ilike(
                    sea_orm::sea_query::Expr::col(talk::Column::Title),
                    &pat,
                ))
                .add(sea_orm::sea_query::extension::postgres::PgExpr::ilike(
                    sea_orm::sea_query::Expr::col(talk::Column::Content),
                    &pat,
                )),
        );
    }
    let mut paged = base.clone();
    if let Some(before_id) = query.before.filter(|&v| v > 0) {
        paged = paged.filter(talk::Column::Id.lt(before_id));
    }
    let (total_res, rows_res) = tokio::join!(
        base.count(&state.db),
        paged
            .order_by_desc(talk::Column::Id)
            .limit(limit)
            .all(&state.db),
    );
    let total = match total_res {
        Ok(c) => c as i64,
        Err(err) => return envelope::db_err("v1_admin_list_talks_count", &err),
    };
    match rows_res {
        Ok(rows) => {
            let items: Vec<TalkItem> = rows.into_iter().map(TalkItem::from).collect();
            envelope::ok_with_meta(
                items,
                envelope::V1Meta {
                    total: Some(total),
                    page_size: Some(limit),
                    ..Default::default()
                },
            )
        }
        Err(err) => envelope::db_err("v1_admin_list_talks", &err),
    }
}

/// `POST /api/v1/admin/talks`
pub async fn create_talk(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<CreateTalkBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let idem_key = match idempotency::parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let title = body.title.as_deref().unwrap_or("").trim().to_owned();
    let content = body.content.trim().to_owned();
    if let Err(msg) = validate_title(&title).and_then(|()| validate_content(&content)) {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_talk", msg);
    }
    let ctx = idem_key.map(|key| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/admin/talks".to_owned(),
        key,
        request_hash: idempotency::hash_payload(&body),
    });
    let db = &state.db;
    idempotency::run_idempotent(&state.db, ctx, || async move {
        let nickname = user::Entity::find_by_id(actor.id)
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_create_talk_actor", &e))?
            .map(|u| u.nickname)
            .unwrap_or_else(|| "Admin".to_owned());
        let now = now_local();
        let saved = talk::ActiveModel {
            title: Set(Some(title)),
            content: Set(content),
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
        .map_err(|e| envelope::db_err("v1_create_talk", &e))?;
        let item = TalkItem::from(saved);
        domain_events::record(
            db,
            "talk.created",
            "talk",
            item.id,
            Some(actor.id),
            json!({"title": item.title}),
        )
        .await;
        Ok((StatusCode::CREATED, item))
    })
    .await
}

/// `PATCH /api/v1/admin/talks/{id}`
pub async fn update_talk(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(talk_id): Path<i32>,
    Json(body): Json<UpdateTalkBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if talk_id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_talk_id", "说说编号无效");
    }
    if body.title.is_none() && body.content.is_none() {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_patch",
            "至少需要提供 title 或 content 之一",
        );
    }
    if let Some(ref raw_title) = body.title
        && let Err(msg) = validate_title(raw_title.trim()) {
            return envelope::err(StatusCode::BAD_REQUEST, "invalid_talk", msg);
        }
    if let Some(ref raw_content) = body.content
        && let Err(msg) = validate_content(raw_content.trim()) {
            return envelope::err(StatusCode::BAD_REQUEST, "invalid_talk", msg);
        }
    let idem_key = match idempotency::parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = idem_key.map(|key| IdempotencyContext {
        actor_id: actor.id,
        method: "PATCH",
        path: format!("/api/v1/admin/talks/{talk_id}"),
        key,
        request_hash: idempotency::hash_payload(&body),
    });
    let db = &state.db;
    idempotency::run_idempotent(&state.db, ctx, || async move {
        let Some(existing) = talk::Entity::find_by_id(talk_id)
            .filter(talk::Column::Src.eq("talk"))
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_find_talk", &e))?
        else {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "not_found",
                "说说不存在（河灯留言请通过审核接口处理）",
            ));
        };
        let mut active: talk::ActiveModel = existing.into();
        if let Some(raw_title) = body.title {
            active.title = Set(Some(raw_title.trim().to_owned()));
        }
        if let Some(raw_content) = body.content {
            active.content = Set(raw_content.trim().to_owned());
        }
        active.updated_at = Set(now_local());
        let saved = active
            .update(db)
            .await
            .map_err(|e| envelope::db_err("v1_update_talk", &e))?;
        let item = TalkItem::from(saved);
        domain_events::record(
            db,
            "talk.updated",
            "talk",
            item.id,
            Some(actor.id),
            json!({"title": item.title}),
        )
        .await;
        Ok((StatusCode::OK, item))
    })
    .await
}

/// `DELETE /api/v1/admin/talks`
pub async fn delete_talks(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<DeleteTalksBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let ids: Vec<i32> = body.ids.iter().copied().filter(|id| *id > 0).collect();
    if ids.is_empty() {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_ids",
            "请提供要删除的说说编号",
        );
    }
    let idem_key = match idempotency::parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = idem_key.map(|key| IdempotencyContext {
        actor_id: actor.id,
        method: "DELETE",
        path: "/api/v1/admin/talks".to_owned(),
        key,
        request_hash: idempotency::hash_payload(&body),
    });
    let db = &state.db;
    idempotency::run_idempotent(&state.db, ctx, || async move {
        let res = talk::Entity::delete_many()
            .filter(talk::Column::Src.eq("talk"))
            .filter(talk::Column::Id.is_in(ids.clone()))
            .exec(db)
            .await
            .map_err(|e| envelope::db_err("v1_delete_talks", &e))?;
        for id in &ids {
            domain_events::record(db, "talk.deleted", "talk", *id, Some(actor.id), json!({})).await;
        }
        Ok((
            StatusCode::OK,
            json!({"affected": res.rows_affected, "ids": ids}),
        ))
    })
    .await
}
