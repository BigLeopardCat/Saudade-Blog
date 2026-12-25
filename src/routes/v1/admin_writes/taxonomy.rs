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
