#![allow(unused_imports)]
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::{Duration, NaiveDate, SubsecRound};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, EntityTrait, IsolationLevel, QueryFilter,
    QueryOrder, Set, TransactionTrait,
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
    let due_date = match body
        .due_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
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
            super::super::admin_reads::TodoDto {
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
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "todo_not_found",
                "待办不存在",
            ));
        };
        let mut active: dashboard_todo::ActiveModel = existing.into();
        if let Some(t) = body
            .text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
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
            super::super::admin_reads::TodoDto {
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

#[derive(Deserialize, Serialize)]
pub struct TodoReplaceItem {
    pub text: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default, alias = "due_date")]
    pub date: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct TodoReplaceBody {
    #[serde(default)]
    pub todos: Vec<TodoReplaceItem>,
}

/// `PUT /api/v1/admin/todos` (atomic full-list replace for dashboard editor)
pub async fn replace_todos(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<TodoReplaceBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.todos.len() > crate::routes::todos::MAX_TODOS {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "too_many_todos",
            format!("待办太多了（最多 {} 条）", crate::routes::todos::MAX_TODOS),
        );
    }
    let now = now_local().trunc_subsecs(6);
    let mut prepared: Vec<dashboard_todo::ActiveModel> = Vec::new();
    for (idx, item) in body.todos.iter().enumerate() {
        let text = item.text.trim();
        if text.is_empty() {
            continue;
        }
        if text.chars().count() > crate::routes::todos::MAX_TEXT_CHARS {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "todo_too_long",
                format!(
                    "有一条太长了（最多 {} 字）",
                    crate::routes::todos::MAX_TEXT_CHARS
                ),
            );
        }
        let due_date = match crate::routes::todos::parse_due_date(item.date.as_deref()) {
            Ok(d) => d,
            Err(msg) => return envelope::err(StatusCode::BAD_REQUEST, "invalid_due_date", msg),
        };
        prepared.push(dashboard_todo::ActiveModel {
            user_id: Set(actor.id),
            sort_order: Set(idx as i32),
            text: Set(text.to_owned()),
            done: Set(item.done),
            due_date: Set(due_date),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        });
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "PUT",
        path: "/api/v1/admin/todos".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let (txn, _) = crate::routes::todos::begin_list_write(&state_op.db, actor.id)
            .await
            .map_err(|e| envelope::db_err("v1_replace_todos_txn", &e))?;
        dashboard_todo::Entity::delete_many()
            .filter(dashboard_todo::Column::UserId.eq(actor.id))
            .exec(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_replace_todos_clear", &e))?;
        for am in prepared {
            dashboard_todo::Entity::insert(am)
                .exec(&txn)
                .await
                .map_err(|e| envelope::db_err("v1_replace_todos_insert", &e))?;
        }
        let rows = dashboard_todo::Entity::find()
            .filter(dashboard_todo::Column::UserId.eq(actor.id))
            .order_by_asc(dashboard_todo::Column::SortOrder)
            .order_by_asc(dashboard_todo::Column::Id)
            .all(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_replace_todos_read", &e))?;
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_replace_todos_commit", &e))?;
        let dtos: Vec<super::super::admin_reads::TodoDto> = rows
            .into_iter()
            .map(|r| super::super::admin_reads::TodoDto {
                id: r.id,
                text: r.text,
                done: r.done,
                due_date: r.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
                updated_at: r.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
            })
            .collect();
        Ok((StatusCode::OK, dtos))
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
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_ids",
            "请指定要删除的待办编号",
        );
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
        Ok((
            StatusCode::OK,
            AffectedResult {
                affected: res.rows_affected,
            },
        ))
    })
    .await
}
