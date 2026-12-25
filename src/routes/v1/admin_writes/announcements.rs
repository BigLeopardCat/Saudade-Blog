#![allow(unused_imports)]
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::{Duration, NaiveDate};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, EntityTrait,
    IsolationLevel, QueryFilter, Set, Statement, TransactionTrait,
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
pub struct AnnouncementBody {
    pub title: String,
    pub content: String,
}

#[derive(Deserialize, Serialize)]
pub struct AnnouncementPatchBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

#[derive(Serialize)]
pub struct AnnouncementPatchResult {
    pub id: i32,
    pub title: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    pub created_at: Option<String>,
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
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_announcement",
            "公告标题和正文不能为空",
        );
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
    let title = body.title.trim().to_owned();
    let content = body.content.trim().to_owned();
    run_idempotent(&state.db, ctx, || async move {
        let mut last_err: Option<Response> = None;
        for attempt in 0..5 {
            let txn = state_op
                .db
                .begin_with_config(Some(IsolationLevel::Serializable), None)
                .await
                .map_err(|e| envelope::db_err("v1_create_announcement_txn", &e))?;
            let outcome = match announcement_actions::apply_current(
                &txn,
                AnnouncementIntent {
                    action: AnnouncementAction::Create,
                    target: None,
                    fields: AnnouncementFields {
                        title: Some(title.clone()),
                        content: Some(content.clone()),
                    },
                },
            )
            .await
            {
                Ok(v) => v,
                Err(e) if attempt < 4 && is_serialization_conflict(&e) => {
                    let _ = txn.rollback().await;
                    last_err = Some(envelope::db_err("v1_create_announcement", &e));
                    continue;
                }
                Err(e) => return Err(envelope::db_err("v1_create_announcement", &e)),
            };
            let created_id = outcome.state.after.and_then(|a| a.id).ok_or_else(|| {
                envelope::err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "announcement_create_missing",
                    "公告写入后缺少编号",
                )
            })?;
            let row = match announcement::Entity::find_by_id(created_id).one(&txn).await {
                Ok(Some(r)) => r,
                Ok(None) => {
                    return Err(envelope::err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "announcement_create_missing",
                        "未能读取新建公告",
                    ));
                }
                Err(e) if attempt < 4 && is_serialization_conflict(&e) => {
                    let _ = txn.rollback().await;
                    last_err = Some(envelope::db_err("v1_create_announcement_read", &e));
                    continue;
                }
                Err(e) => return Err(envelope::db_err("v1_create_announcement_read", &e)),
            };
            match txn.commit().await {
                Ok(()) => {
                    return Ok((
                        StatusCode::CREATED,
                        super::super::public::AnnouncementItem {
                            id: row.id,
                            title: row.title,
                            content: row.content,
                            created_at: row
                                .created_at
                                .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
                        },
                    ));
                }
                Err(e) if attempt < 4 && is_serialization_conflict(&e) => {
                    last_err = Some(envelope::db_err("v1_create_announcement_commit", &e));
                    continue;
                }
                Err(e) => return Err(envelope::db_err("v1_create_announcement_commit", &e)),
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
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_ids",
            "请指定要删除的公告编号",
        );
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
        'retry: for attempt in 0..5 {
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
                Err(e) if attempt < 4 && is_serialization_conflict(&e) => {
                    let _ = txn.rollback().await;
                    continue 'retry;
                }
                Err(e) => return Err(envelope::db_err("v1_delete_announcements_find", &e)),
            };
            let mut affected = 0u64;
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
                    Err(e) if attempt < 4 && is_serialization_conflict(&e) => {
                        let _ = txn.rollback().await;
                        continue 'retry;
                    }
                    Err(e) => return Err(envelope::db_err("v1_delete_announcements", &e)),
                }
            }
            match txn.commit().await {
                Ok(()) => return Ok((StatusCode::OK, AffectedResult { affected })),
                Err(e) if attempt < 4 && is_serialization_conflict(&e) => {
                    last_err = Some(envelope::db_err("v1_delete_announcements_commit", &e));
                    continue 'retry;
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

/// `PATCH /api/v1/admin/announcements/{id}` (update title/content and/or pin state)
pub async fn update_announcement(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(body): Json<AnnouncementPatchBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_id", "公告编号无效");
    }
    let has_text = body.title.is_some() || body.content.is_some();
    if !has_text && body.pinned.is_none() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_patch", "请提供要更新的字段");
    }
    if body.title.as_deref().is_some_and(|s| s.trim().is_empty())
        || body.content.as_deref().is_some_and(|s| s.trim().is_empty())
    {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_announcement",
            "公告标题和正文不能为空",
        );
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "PATCH",
        path: format!("/api/v1/admin/announcements/{id}"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let existing = announcement::Entity::find_by_id(id)
            .one(&state_op.db)
            .await
            .map_err(|e| envelope::db_err("v1_update_announcement_find", &e))?;
        if existing.is_none() {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "announcement_not_found",
                "公告不存在",
            ));
        }

        if has_text {
            let mut last_err: Option<Response> = None;
            let mut committed = false;
            for attempt in 0..5 {
                let txn = state_op
                    .db
                    .begin_with_config(Some(IsolationLevel::Serializable), None)
                    .await
                    .map_err(|e| envelope::db_err("v1_update_announcement_txn", &e))?;
                match announcement_actions::apply_current(
                    &txn,
                    AnnouncementIntent {
                        action: AnnouncementAction::Update,
                        target: Some(AnnouncementTarget {
                            id: Some(id),
                            title: None,
                        }),
                        fields: AnnouncementFields {
                            title: body.title.as_deref().map(|s| s.trim().to_owned()),
                            content: body.content.as_deref().map(|s| s.trim().to_owned()),
                        },
                    },
                )
                .await
                {
                    Ok(_) => {}
                    Err(e) if attempt < 4 && is_serialization_conflict(&e) => {
                        let _ = txn.rollback().await;
                        last_err = Some(envelope::db_err("v1_update_announcement", &e));
                        continue;
                    }
                    Err(e) => return Err(envelope::db_err("v1_update_announcement", &e)),
                }
                match txn.commit().await {
                    Ok(()) => {
                        committed = true;
                        break;
                    }
                    Err(e) if attempt < 4 && is_serialization_conflict(&e) => {
                        last_err = Some(envelope::db_err("v1_update_announcement_commit", &e));
                        continue;
                    }
                    Err(e) => return Err(envelope::db_err("v1_update_announcement_commit", &e)),
                }
            }
            if !committed {
                return Err(last_err.unwrap_or_else(|| {
                    envelope::err(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "serialization_conflict",
                        "并发冲突，请稍后重试",
                    )
                }));
            }
        }

        if let Some(pinned) = body.pinned {
            let res = state_op
                .db
                .execute(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    r#"
                    INSERT INTO web_info (key_name, value)
                    SELECT 'pinnedAnnouncements', CASE WHEN $2::boolean THEN jsonb_build_array($1::integer)::text ELSE '[]' END
                    WHERE EXISTS (SELECT 1 FROM announcement WHERE id = $1)
                    ON CONFLICT (key_name) DO UPDATE SET value = (
                        SELECT COALESCE(jsonb_agg(id ORDER BY id), '[]'::jsonb)::text FROM (
                            SELECT DISTINCT item::integer AS id FROM jsonb_array_elements_text(web_info.value::jsonb) AS old(item)
                            WHERE item::integer <> $1
                            UNION SELECT $1::integer WHERE $2::boolean
                        ) AS selected
                    )
                    "#,
                    [id.into(), pinned.into()],
                ))
                .await
                .map_err(|e| envelope::db_err("v1_pin_announcement", &e))?;
            if res.rows_affected() == 0 {
                return Err(envelope::err(
                    StatusCode::NOT_FOUND,
                    "announcement_not_found",
                    "公告不存在",
                ));
            }
        }

        let row = announcement::Entity::find_by_id(id)
            .one(&state_op.db)
            .await
            .map_err(|e| envelope::db_err("v1_update_announcement_read", &e))?
            .ok_or_else(|| {
                envelope::err(
                    StatusCode::NOT_FOUND,
                    "announcement_not_found",
                    "公告不存在",
                )
            })?;
        Ok((
            StatusCode::OK,
            AnnouncementPatchResult {
                id: row.id,
                title: row.title,
                content: row.content,
                pinned: body.pinned,
                created_at: row.created_at.map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
            },
        ))
    })
    .await
}
