use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set, TransactionTrait};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::{
    entity::{category, tag_one, tag_two},
    routes::{note_tags, AppState},
};

use super::super::{
    auth::require_admin,
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
    me::AffectedResult,
};

#[derive(Deserialize, Serialize)]
pub struct TaxonomyCreateBody {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<i32>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub path_name: Option<String>,
    #[serde(default)]
    pub introduce: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct TaxonomyUpdateBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub path_name: Option<String>,
    #[serde(default)]
    pub introduce: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub level: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct TaxonomyBatchDeleteBody {
    pub ids: Vec<i32>,
    #[serde(default)]
    pub level: Option<String>,
}

#[derive(Serialize)]
pub struct IdCreated {
    pub id: i32,
    pub name: String,
}

fn normalize_hex_color(raw: Option<String>) -> Result<Option<String>, Response> {
    let Some(s) = raw else {
        return Ok(None);
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit) {
        return Ok(Some(trimmed.to_ascii_lowercase()));
    }
    if bytes.len() == 4 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit) {
        let r = bytes[1] as char;
        let g = bytes[2] as char;
        let b = bytes[3] as char;
        return Ok(Some(format!("#{r}{r}{g}{g}{b}{b}").to_ascii_lowercase()));
    }
    Err(envelope::err(
        StatusCode::BAD_REQUEST,
        "invalid_color",
        "颜色需为 #RRGGBB 十六进制色值（如 #d94f9a）",
    ))
}

fn taxonomy_db_err(context: &str, error: &sea_orm::DbErr) -> Response {
    let msg = error.to_string();
    if msg.contains("23505") || msg.contains("duplicate key") {
        return envelope::err(StatusCode::CONFLICT, "conflict", "名称或路径已存在");
    }
    if msg.contains("23503") || msg.contains("foreign key") {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_reference",
            "关联的父标签不存在",
        );
    }
    envelope::db_err(context, error)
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
    let normalized_color = match normalize_hex_color(body.color.clone()) {
        Ok(c) => c,
        Err(resp) => return resp,
    };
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
                    color: Set(normalized_color),
                    path_name: Set(body.path_name),
                    introduce: Set(body.introduce),
                    icon: Set(body.icon),
                    ..Default::default()
                }
                .insert(db)
                .await
                .map_err(|e| taxonomy_db_err("v1_create_category", &e))?;
                IdCreated {
                    id: model.id,
                    name: model.name,
                }
            }
            "tag" => match body.parent_id {
                Some(pid) => {
                    let model = tag_two::ActiveModel {
                        name: Set(name.clone()),
                        tag_one_id: Set(Some(pid)),
                        color: Set(normalized_color),
                        level: Set(Some(2)),
                        ..Default::default()
                    }
                    .insert(db)
                    .await
                    .map_err(|e| taxonomy_db_err("v1_create_tag_two", &e))?;
                    IdCreated {
                        id: model.id,
                        name: model.name,
                    }
                }
                None => {
                    let model = tag_one::ActiveModel {
                        name: Set(name.clone()),
                        color: Set(normalized_color),
                        level: Set(Some(1)),
                        ..Default::default()
                    }
                    .insert(db)
                    .await
                    .map_err(|e| taxonomy_db_err("v1_create_tag_one", &e))?;
                    IdCreated {
                        id: model.id,
                        name: model.name,
                    }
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
            "category" => {
                category::Entity::delete_by_id(id)
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_delete_category", &e))?
                    .rows_affected
            }
            "tag" => {
                let ids = [id];
                let txn = db
                    .begin()
                    .await
                    .map_err(|e| envelope::db_err("v1_delete_tag_txn", &e))?;
                let affected_one = note_tags::note_ids_with_tags(&txn, &ids, false)
                    .await
                    .map_err(|e| envelope::db_err("v1_tag_refs_one", &e))?;
                let r1 = tag_one::Entity::delete_by_id(id)
                    .exec(&txn)
                    .await
                    .map_err(|e| envelope::db_err("v1_delete_tag_one", &e))?
                    .rows_affected;
                let affected = if r1 > 0 {
                    note_tags::resync_tags_column(&txn, &affected_one)
                        .await
                        .map_err(|e| envelope::db_err("v1_resync_note_tags", &e))?;
                    r1
                } else {
                    let affected_two = note_tags::note_ids_with_tags(&txn, &ids, true)
                        .await
                        .map_err(|e| envelope::db_err("v1_tag_refs_two", &e))?;
                    let r2 = tag_two::Entity::delete_by_id(id)
                        .exec(&txn)
                        .await
                        .map_err(|e| envelope::db_err("v1_delete_tag_two", &e))?
                        .rows_affected;
                    if r2 > 0 {
                        note_tags::resync_tags_column(&txn, &affected_two)
                            .await
                            .map_err(|e| envelope::db_err("v1_resync_note_tags", &e))?;
                    }
                    r2
                };
                txn.commit()
                    .await
                    .map_err(|e| envelope::db_err("v1_delete_tag_commit", &e))?;
                affected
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_hex_color_accepts_6_and_3_digit_hex_and_rejects_invalid() {
        assert_eq!(normalize_hex_color(None).unwrap(), None);
        assert_eq!(normalize_hex_color(Some("   ".into())).unwrap(), None);
        assert_eq!(
            normalize_hex_color(Some("#D94F9A".into())).unwrap(),
            Some("#d94f9a".into())
        );
        assert_eq!(
            normalize_hex_color(Some("#abc".into())).unwrap(),
            Some("#aabbcc".into())
        );
        assert!(normalize_hex_color(Some("red".into())).is_err());
        assert!(normalize_hex_color(Some("#12345678".into())).is_err());
        assert!(normalize_hex_color(Some("#zzzzzz".into())).is_err());
    }
}

/// `PATCH /api/v1/admin/taxonomy/{resource}/{id}` (`category` | `tag`)
pub async fn update_taxonomy(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((resource, id)): Path<(String, i32)>,
    Json(body): Json<TaxonomyUpdateBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_id", "编号无效");
    }
    let normalized_color = match normalize_hex_color(body.color.clone()) {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "PATCH",
        path: format!("/api/v1/admin/taxonomy/{resource}/{id}"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let updated = match resource.as_str() {
            "category" => {
                let Some(cat) = category::Entity::find_by_id(id)
                    .one(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_find_category", &e))?
                else {
                    return Err(envelope::err(
                        StatusCode::NOT_FOUND,
                        "category_not_found",
                        "分类不存在",
                    ));
                };
                let mut active: category::ActiveModel = cat.into();
                if let Some(ref v) = body.name {
                    let trimmed = v.trim();
                    if !trimmed.is_empty() {
                        active.name = Set(trimmed.to_owned());
                    }
                }
                if let Some(ref v) = body.path_name {
                    if !v.is_empty() {
                        active.path_name = Set(Some(v.clone()));
                    }
                }
                if let Some(ref v) = body.introduce {
                    if !v.is_empty() {
                        active.introduce = Set(Some(v.clone()));
                    }
                }
                if let Some(ref v) = body.icon {
                    if !v.is_empty() {
                        active.icon = Set(Some(v.clone()));
                    }
                }
                if let Some(ref v) = normalized_color {
                    active.color = Set(Some(v.clone()));
                }
                let model = active
                    .update(db)
                    .await
                    .map_err(|e| taxonomy_db_err("v1_update_category", &e))?;
                IdCreated {
                    id: model.id,
                    name: model.name,
                }
            }
            "tag" => {
                let level = body.level.as_deref();
                let try_one = matches!(level, None | Some("one"));
                let try_two = matches!(level, None | Some("two"));
                if !try_one && !try_two {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "invalid_level",
                        "标签层级仅支持 one 或 two",
                    ));
                }
                let one_row = if try_one {
                    tag_one::Entity::find_by_id(id)
                        .one(db)
                        .await
                        .map_err(|e| envelope::db_err("v1_find_tag_one", &e))?
                } else {
                    None
                };
                if let Some(tag) = one_row {
                    let mut active: tag_one::ActiveModel = tag.into();
                    if let Some(ref v) = body.name {
                        let trimmed = v.trim();
                        if !trimmed.is_empty() {
                            active.name = Set(trimmed.to_owned());
                        }
                    }
                    if let Some(ref v) = normalized_color {
                        active.color = Set(Some(v.clone()));
                    }
                    let model = active
                        .update(db)
                        .await
                        .map_err(|e| taxonomy_db_err("v1_update_tag_one", &e))?;
                    IdCreated {
                        id: model.id,
                        name: model.name,
                    }
                } else if try_two {
                    let Some(tag) = tag_two::Entity::find_by_id(id)
                        .one(db)
                        .await
                        .map_err(|e| envelope::db_err("v1_find_tag_two", &e))?
                    else {
                        return Err(envelope::err(
                            StatusCode::NOT_FOUND,
                            "tag_not_found",
                            "标签不存在",
                        ));
                    };
                    let mut active: tag_two::ActiveModel = tag.into();
                    if let Some(ref v) = body.name {
                        let trimmed = v.trim();
                        if !trimmed.is_empty() {
                            active.name = Set(trimmed.to_owned());
                        }
                    }
                    if let Some(ref v) = normalized_color {
                        active.color = Set(Some(v.clone()));
                    }
                    let model = active
                        .update(db)
                        .await
                        .map_err(|e| taxonomy_db_err("v1_update_tag_two", &e))?;
                    IdCreated {
                        id: model.id,
                        name: model.name,
                    }
                } else {
                    return Err(envelope::err(
                        StatusCode::NOT_FOUND,
                        "tag_not_found",
                        "标签不存在",
                    ));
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
        Ok((StatusCode::OK, updated))
    })
    .await
}

/// `DELETE /api/v1/admin/taxonomy/{resource}` (batch delete `category` | `tag`)
pub async fn delete_taxonomy_batch(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(resource): Path<String>,
    Json(body): Json<TaxonomyBatchDeleteBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.ids.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_ids", "请指定要删除的编号");
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "DELETE",
        path: format!("/api/v1/admin/taxonomy/{resource}"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let affected = match resource.as_str() {
            "category" => {
                category::Entity::delete_many()
                    .filter(category::Column::Id.is_in(body.ids))
                    .exec(db)
                    .await
                    .map_err(|e| envelope::db_err("v1_delete_categories_batch", &e))?
                    .rows_affected
            }
            "tag" => {
                let in_two = match body.level.as_deref() {
                    Some("one") => false,
                    Some("two") => true,
                    _ => {
                        return Err(envelope::err(
                            StatusCode::BAD_REQUEST,
                            "invalid_level",
                            "批量删除标签必须指定层级 one 或 two",
                        ));
                    }
                };
                let affected_notes = note_tags::note_ids_with_tags(db, &body.ids, in_two)
                    .await
                    .map_err(|e| envelope::db_err("v1_tag_refs_query", &e))?;
                let txn = db
                    .begin()
                    .await
                    .map_err(|e| envelope::db_err("v1_delete_tags_txn", &e))?;
                let res = if in_two {
                    tag_two::Entity::delete_many()
                        .filter(tag_two::Column::Id.is_in(body.ids))
                        .exec(&txn)
                        .await
                        .map_err(|e| envelope::db_err("v1_delete_tags_two", &e))?
                } else {
                    tag_one::Entity::delete_many()
                        .filter(tag_one::Column::Id.is_in(body.ids))
                        .exec(&txn)
                        .await
                        .map_err(|e| envelope::db_err("v1_delete_tags_one", &e))?
                };
                note_tags::resync_tags_column(&txn, &affected_notes)
                    .await
                    .map_err(|e| envelope::db_err("v1_resync_note_tags", &e))?;
                txn.commit()
                    .await
                    .map_err(|e| envelope::db_err("v1_delete_tags_commit", &e))?;
                res.rows_affected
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_hex_color_accepts_6_and_3_digit_hex_and_rejects_invalid() {
        assert_eq!(normalize_hex_color(None).unwrap(), None);
        assert_eq!(normalize_hex_color(Some("   ".into())).unwrap(), None);
        assert_eq!(
            normalize_hex_color(Some("#D94F9A".into())).unwrap(),
            Some("#d94f9a".into())
        );
        assert_eq!(
            normalize_hex_color(Some("#abc".into())).unwrap(),
            Some("#aabbcc".into())
        );
        assert!(normalize_hex_color(Some("red".into())).is_err());
        assert!(normalize_hex_color(Some("#12345678".into())).is_err());
        assert!(normalize_hex_color(Some("#zzzzzz".into())).is_err());
    }
}
