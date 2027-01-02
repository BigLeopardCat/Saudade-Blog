//! Admin unified gallery read & management endpoints (`/api/v1/admin/gallery*`).
//!
//! Reuses `crate::routes::gallery` transaction fences, reference blockers, and async
//! storage deletion workers while exposing flat v1 contracts + `Idempotency-Key`.

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DbErr, FromQueryResult, IsolationLevel, Statement,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::routes::{
    gallery::{
        self,
        actions::{ActionError, Change as GalleryActionChange, Intent, Item, Patch},
        covers::Change as CoverChange,
        folders::Create as FolderCreate,
        storage::Kind as StorageKind,
    },
    notes::CoverFit,
    AppState,
};

use super::{
    auth::require_admin,
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
};

#[derive(Default, Deserialize)]
pub struct AdminGalleryQuery {
    pub q: Option<String>,
    pub folder_id: Option<i32>,
    pub storage: Option<String>,
    pub favorite: Option<bool>,
    pub limit: Option<u64>,
    pub before: Option<i32>,
}

#[derive(FromQueryResult)]
struct GallerySummaryRow {
    total_images: i64,
    local_images: i64,
    r2_images: i64,
    favorite_images: i64,
    uncategorized_images: i64,
}

#[derive(FromQueryResult, Serialize)]
pub struct GalleryFolderDto {
    pub id: i32,
    pub parent_id: i32,
    pub name: String,
    pub image_count: i64,
}

#[derive(Serialize)]
pub struct GalleryImageDto {
    pub id: i32,
    pub url: String,
    pub storage: String,
    pub display_name: Option<String>,
    pub description: String,
    pub folder_id: i32,
    pub folder_name: Option<String>,
    pub is_favorite: bool,
}

#[derive(Serialize)]
pub struct GallerySummary {
    pub total_images: i64,
    pub local_images: i64,
    pub r2_images: i64,
    pub favorite_images: i64,
    pub uncategorized_images: i64,
    pub folder_count: usize,
}

#[derive(Serialize)]
pub struct AdminGalleryResponse {
    pub summary: GallerySummary,
    pub folders: Vec<GalleryFolderDto>,
    pub images: Vec<GalleryImageDto>,
    pub next_cursor: Option<i32>,
}

/// `GET /api/v1/admin/gallery`
pub async fn list_gallery(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<AdminGalleryQuery>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    if query.folder_id.is_some_and(|v| v < 0) {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_folder_id",
            "相册目录编号无效",
        );
    }
    if query.before.is_some_and(|v| v <= 0) {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_cursor", "分页游标无效");
    }
    let storage = match query
        .storage
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some("local") => Some(StorageKind::Local),
        Some("r2") => Some(StorageKind::R2),
        Some(_) => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_storage",
                "存储类型仅支持 local 或 r2",
            );
        }
    };
    let limit = query.limit.unwrap_or(30).clamp(1, 100);

    let summary_row = match GallerySummaryRow::find_by_statement(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT \
            COUNT(*)::bigint AS total_images, \
            COUNT(*) FILTER (WHERE COALESCE(l.location->>'storage', CASE WHEN i.image_url LIKE '/api/protect/download/%' THEN 'local' ELSE 'r2' END) = 'local')::bigint AS local_images, \
            COUNT(*) FILTER (WHERE COALESCE(l.location->>'storage', CASE WHEN i.image_url LIKE '/api/protect/download/%' THEN 'local' ELSE 'r2' END) = 'r2')::bigint AS r2_images, \
            COUNT(f.image_id)::bigint AS favorite_images, \
            COUNT(*) FILTER (WHERE COALESCE(m.folder_id, 0) = 0)::bigint AS uncategorized_images \
         FROM images i \
         LEFT JOIN image_location l ON l.image_id = i.image_key \
         LEFT JOIN image_metadata m ON m.image_id = i.image_key \
         LEFT JOIN image_favorite f ON f.image_id = i.image_key AND f.user_id = $1 \
         WHERE NOT EXISTS (SELECT 1 FROM image_deletion d WHERE d.image_id = i.image_key)",
        vec![actor.id.into()],
    ))
    .one(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => GallerySummaryRow {
            total_images: 0,
            local_images: 0,
            r2_images: 0,
            favorite_images: 0,
            uncategorized_images: 0,
        },
        Err(e) => return envelope::db_err("v1_admin_gallery_summary", &e),
    };

    let folders = match GalleryFolderDto::find_by_statement(Statement::from_string(
        DatabaseBackend::Postgres,
        "SELECT f.id, COALESCE(f.parent_id, 0) AS parent_id, f.name, \
                COUNT(m.image_id) FILTER (WHERE NOT EXISTS (SELECT 1 FROM image_deletion d WHERE d.image_id = m.image_id))::bigint AS image_count \
         FROM image_folder f \
         LEFT JOIN image_metadata m ON m.folder_id = f.id \
         GROUP BY f.id \
         ORDER BY f.id \
         LIMIT 200"
            .to_owned(),
    ))
    .all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => return envelope::db_err("v1_admin_gallery_folders", &e),
    };

    let page = match gallery::page(
        &state.db,
        actor.id,
        gallery::ListQuery {
            before: query.before,
            limit: Some(limit),
            folder_id: query.folder_id,
            search: query.q,
            url: None,
            favorite: query.favorite,
            storage,
        },
    )
    .await
    {
        Ok(p) => p,
        Err(e) => return envelope::db_err("v1_admin_gallery_page", &e),
    };

    let images = page
        .items
        .into_iter()
        .map(|img| GalleryImageDto {
            id: img.image_key,
            url: img.image_url,
            storage: img.storage,
            display_name: img.display_name,
            description: img.description,
            folder_id: img.folder_id,
            folder_name: img.folder_name,
            is_favorite: img.is_favorite,
        })
        .collect();

    let summary = GallerySummary {
        total_images: summary_row.total_images,
        local_images: summary_row.local_images,
        r2_images: summary_row.r2_images,
        favorite_images: summary_row.favorite_images,
        uncategorized_images: summary_row.uncategorized_images,
        folder_count: folders.len(),
    };

    envelope::ok(AdminGalleryResponse {
        summary,
        folders,
        images,
        next_cursor: page.next_cursor,
    })
}

#[derive(Deserialize, Serialize)]
pub struct GalleryMoveGroup {
    pub folder_id: i32,
    #[serde(default)]
    pub image_ids: Vec<i32>,
}

#[derive(Deserialize, Serialize)]
pub struct GalleryActionBody {
    pub action: String,
    #[serde(default)]
    pub image_ids: Vec<i32>,
    #[serde(default)]
    pub image_id: Option<i32>,
    #[serde(default)]
    pub folder_id: Option<i32>,
    #[serde(default)]
    pub source_folder_id: Option<i32>,
    #[serde(default)]
    pub moves: Vec<GalleryMoveGroup>,
    #[serde(default)]
    pub parent_id: Option<i32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub is_favorite: Option<bool>,
    #[serde(default)]
    pub article_id: Option<i32>,
    #[serde(default)]
    pub fit: Option<String>,
}

#[derive(Serialize)]
pub struct GalleryActionResult {
    pub action: String,
    pub changed: bool,
    pub affected: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<GalleryFolderDto>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed_ids: Vec<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cleanup_pending_ids: Vec<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub article_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
}

fn resolve_image_ids(body: &GalleryActionBody) -> Vec<i32> {
    if !body.image_ids.is_empty() {
        body.image_ids.clone()
    } else if let Some(id) = body.image_id {
        vec![id]
    } else {
        Vec::new()
    }
}

fn resolve_single_image_id(body: &GalleryActionBody) -> Option<i32> {
    body.image_id.or_else(|| {
        if body.image_ids.len() == 1 {
            Some(body.image_ids[0])
        } else {
            None
        }
    })
}

pub(super) fn map_gallery_action_err(err: ActionError) -> Response {
    match err {
        ActionError::Invalid => envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_gallery_action",
            "图片操作范围或参数无效，请核对后重试",
        ),
        ActionError::Unauthorized => envelope::err(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "请重新登录后操作图库",
        ),
        ActionError::Conflict => envelope::err(
            StatusCode::CONFLICT,
            "gallery_conflict",
            "目标图片或相册目录不存在或已变更，请刷新后重试",
        ),
        ActionError::Expired => envelope::err(
            StatusCode::CONFLICT,
            "gallery_expired",
            "图库操作已超时，请重试",
        ),
        ActionError::Referenced(blocker) => envelope::err(
            StatusCode::CONFLICT,
            "image_referenced",
            format!(
                "图片 #{} 仍被 {} #{} 引用，未删除任何图片",
                blocker.image_id, blocker.resource, blocker.resource_id
            ),
        ),
        ActionError::Storage => envelope::err(
            StatusCode::CONFLICT,
            "gallery_storage_error",
            "图片存储目标不可确认，未删除任何图片",
        ),
        ActionError::Database(e) => envelope::db_err("v1_admin_gallery_action", &e),
    }
}

async fn run_gallery_intent(
    state: &Arc<AppState>,
    actor_id: i32,
    intent: Intent,
) -> Result<(StatusCode, GalleryActionResult), Response> {
    let prepared = gallery::actions::prepare_change(&state.db, actor_id, intent)
        .await
        .map_err(map_gallery_action_err)?;
    let outcome = gallery::actions::execute_change(
        &state.db,
        actor_id,
        GalleryActionChange {
            version: prepared.version,
            expires_at: prepared.expires_at,
            intent: prepared.intent,
        },
    )
    .await
    .map_err(map_gallery_action_err)?;

    if !outcome.cleanup_pending_ids.is_empty() {
        gallery::deletions::wake(Arc::clone(state));
    }

    let affected = outcome.changed_ids.len();
    Ok((
        StatusCode::OK,
        GalleryActionResult {
            action: outcome.action,
            changed: outcome.changed,
            affected,
            folder: None,
            changed_ids: outcome.changed_ids,
            cleanup_pending_ids: outcome.cleanup_pending_ids,
            article_id: None,
            cover_url: None,
        },
    ))
}

async fn handle_create_folder(
    state: &Arc<AppState>,
    name_raw: Option<&str>,
    parent_id: i32,
) -> Result<(StatusCode, GalleryActionResult), Response> {
    let name = name_raw.map(str::trim).unwrap_or("");
    if name.is_empty() || parent_id < 0 {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_folder_name",
            "相册目录名称不能为空且父目录编号必须有效",
        ));
    }

    let txn = state
        .db
        .begin_with_config(Some(IsolationLevel::Serializable), None)
        .await
        .map_err(|e| envelope::db_err("v1_gallery_create_folder_txn", &e))?;

    let input = FolderCreate {
        name: name.to_owned(),
        parent_id,
    };
    if let Err(e) = gallery::folders::creation_name(&txn, &input).await {
        return match e {
            sea_orm::DbErr::Custom(msg) => Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_folder_name",
                format!("相册目录名称或层级无效：{msg}"),
            )),
            other => Err(envelope::db_err("v1_gallery_folder_validate", &other)),
        };
    }

    let duplicate = txn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT id FROM image_folder WHERE COALESCE(parent_id, 0) = $1 AND lower(name) = lower($2)",
            vec![parent_id.into(), name.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_folder_dup", &e))?;
    if duplicate.is_some() {
        return Err(envelope::err(
            StatusCode::CONFLICT,
            "duplicate_folder_name",
            "父目录下已有同名文件夹，请使用现有目录",
        ));
    }

    let created = gallery::folders::create_in(&txn, input)
        .await
        .map_err(|e| envelope::db_err("v1_gallery_folder_insert", &e))?;
    txn.commit()
        .await
        .map_err(|e| envelope::db_err("v1_gallery_folder_commit", &e))?;

    Ok((
        StatusCode::CREATED,
        GalleryActionResult {
            action: "create_folder".to_owned(),
            changed: true,
            affected: 1,
            folder: Some(GalleryFolderDto {
                id: created.id,
                parent_id: created.parent_id,
                name: created.name,
                image_count: created.image_count,
            }),
            changed_ids: Vec::new(),
            cleanup_pending_ids: Vec::new(),
            article_id: None,
            cover_url: None,
        },
    ))
}

async fn handle_delete_folder(
    state: &Arc<AppState>,
    folder_id: Option<i32>,
) -> Result<(StatusCode, GalleryActionResult), Response> {
    let Some(id) = folder_id.filter(|v| *v > 0) else {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_folder_id",
            "删除相册目录必须提供有效的 folder_id",
        ));
    };

    let txn = state
        .db
        .begin_with_config(Some(IsolationLevel::Serializable), None)
        .await
        .map_err(|e| envelope::db_err("v1_gallery_del_folder_txn", &e))?;

    let exists = txn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT id FROM image_folder WHERE id = $1 FOR UPDATE",
            vec![id.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_del_folder_lock", &e))?;
    if exists.is_none() {
        return Err(envelope::err(
            StatusCode::NOT_FOUND,
            "folder_not_found",
            "未找到该相册目录",
        ));
    }

    let counts = txn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT \
                (SELECT COUNT(*)::bigint FROM image_folder WHERE parent_id = $1) AS children, \
                (SELECT COUNT(*)::bigint FROM image_metadata WHERE folder_id = $1) AS images",
            vec![id.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_del_folder_check", &e))?
        .ok_or_else(|| {
            envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "folder_check_failed",
                "检查目录内容失败",
            )
        })?;
    let children: i64 = counts.try_get("", "children").unwrap_or(0);
    let images: i64 = counts.try_get("", "images").unwrap_or(0);
    if children > 0 || images > 0 {
        return Err(envelope::err(
            StatusCode::CONFLICT,
            "folder_not_empty",
            format!(
                "目录 #{id} 不为空（含 {images} 张图片、{children} 个子目录），请先移出内容后再删除"
            ),
        ));
    }

    let removed = txn
        .execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "DELETE FROM image_folder WHERE id = $1",
            vec![id.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_del_folder_exec", &e))?;
    if removed.rows_affected() != 1 {
        return Err(envelope::err(
            StatusCode::CONFLICT,
            "folder_conflict",
            "目录状态已变化，请刷新后重试",
        ));
    }
    txn.commit()
        .await
        .map_err(|e| envelope::db_err("v1_gallery_del_folder_commit", &e))?;

    Ok((
        StatusCode::OK,
        GalleryActionResult {
            action: "delete_folder".to_owned(),
            changed: true,
            affected: 1,
            folder: None,
            changed_ids: vec![id],
            cleanup_pending_ids: Vec::new(),
            article_id: None,
            cover_url: None,
        },
    ))
}

async fn handle_set_article_cover(
    state: &Arc<AppState>,
    actor_id: i32,
    article_id: Option<i32>,
    image_id: Option<i32>,
    fit_raw: Option<&str>,
) -> Result<(StatusCode, GalleryActionResult), Response> {
    let Some(aid) = article_id.filter(|v| *v > 0) else {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_article_id",
            "设置文章封面必须提供有效的 article_id",
        ));
    };
    let Some(iid) = image_id.filter(|v| *v > 0) else {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_image_id",
            "设置文章封面必须提供有效的 image_id",
        ));
    };
    let fit = match fit_raw.map(str::trim).unwrap_or("") {
        "" | "cover" => CoverFit::Cover,
        "contain" => CoverFit::Contain,
        _ => {
            return Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_cover_fit",
                "封面裁切方式仅支持 cover 或 contain",
            ));
        }
    };

    let txn = state
        .db
        .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
        .await
        .map_err(|e| envelope::db_err("v1_gallery_cover_txn", &e))?;

    let target = match gallery::covers::read_target(&txn, aid).await {
        Ok(t) => t,
        Err(DbErr::RecordNotFound(_)) => {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "article_not_found",
                "未找到目标文章",
            ));
        }
        Err(e) => return Err(envelope::db_err("v1_gallery_cover_article", &e)),
    };

    let image = match gallery::read(&txn, actor_id, iid).await {
        Ok(img) => img,
        Err(DbErr::RecordNotFound(_)) => {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "image_not_found",
                "未找到该图库图片",
            ));
        }
        Err(e) => return Err(envelope::db_err("v1_gallery_cover_image", &e)),
    };

    let outcome = gallery::covers::apply(
        &txn,
        actor_id,
        aid,
        CoverChange {
            version: target.version,
            image_id: iid,
            image_version: image.version,
            fit,
        },
    )
    .await
    .map_err(|e| envelope::db_err("v1_gallery_cover_apply", &e))?;

    txn.commit()
        .await
        .map_err(|e| envelope::db_err("v1_gallery_cover_commit", &e))?;

    Ok((
        StatusCode::OK,
        GalleryActionResult {
            action: "set_article_cover".to_owned(),
            changed: outcome.changed,
            affected: usize::from(outcome.changed),
            folder: None,
            changed_ids: vec![iid],
            cleanup_pending_ids: Vec::new(),
            article_id: Some(aid),
            cover_url: outcome.state.cover_url,
        },
    ))
}

async fn handle_batch_move(
    state: &Arc<AppState>,
    moves: &[GalleryMoveGroup],
) -> Result<(StatusCode, GalleryActionResult), Response> {
    if moves.is_empty() || moves.len() > 20 {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_batch_moves",
            "batch_move 需要提供 1 到 20 组移动目标",
        ));
    }
    let mut pairs: Vec<(i32, i32)> = Vec::new();
    let mut seen_images = std::collections::HashSet::new();
    let mut target_folders = std::collections::BTreeSet::new();
    for group in moves {
        if group.folder_id < 0 || group.image_ids.is_empty() {
            return Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_batch_moves",
                "每组移动必须包含有效的 folder_id（>=0）与非空 image_ids",
            ));
        }
        if group.folder_id > 0 {
            target_folders.insert(group.folder_id);
        }
        for &iid in &group.image_ids {
            if iid <= 0 || !seen_images.insert(iid) {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_image_ids",
                    "batch_move 中包含无效或重复的图片编号",
                ));
            }
            pairs.push((iid, group.folder_id));
        }
    }
    if pairs.len() > 200 {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "batch_too_large",
            "单次 batch_move 最多支持 200 张图片",
        ));
    }

    let txn = state
        .db
        .begin_with_config(Some(IsolationLevel::Serializable), None)
        .await
        .map_err(|e| envelope::db_err("v1_gallery_batch_move_txn", &e))?;

    for fid in target_folders {
        let found = txn
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT id FROM image_folder WHERE id = $1",
                vec![fid.into()],
            ))
            .await
            .map_err(|e| envelope::db_err("v1_gallery_batch_move_folder", &e))?;
        if found.is_none() {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "folder_not_found",
                format!("目标相册目录 #{fid} 不存在"),
            ));
        }
    }

    let mut changed_ids = Vec::with_capacity(pairs.len());
    for (iid, fid) in pairs {
        let exists = txn
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT image_key FROM images WHERE image_key = $1 \
                 AND NOT EXISTS (SELECT 1 FROM image_deletion d WHERE d.image_id = image_key)",
                vec![iid.into()],
            ))
            .await
            .map_err(|e| envelope::db_err("v1_gallery_batch_move_check", &e))?;
        if exists.is_none() {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "image_not_found",
                format!("图片 #{iid} 不存在或已删除，已中止整批移动"),
            ));
        }
        txn.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO image_metadata(image_id, display_name, description, folder_id) \
             VALUES ($1, NULL, '', NULLIF($2, 0)) \
             ON CONFLICT (image_id) DO UPDATE SET folder_id = EXCLUDED.folder_id",
            vec![iid.into(), fid.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_batch_move_exec", &e))?;
        changed_ids.push(iid);
    }

    txn.commit()
        .await
        .map_err(|e| envelope::db_err("v1_gallery_batch_move_commit", &e))?;

    Ok((
        StatusCode::OK,
        GalleryActionResult {
            action: "batch_move".to_owned(),
            changed: !changed_ids.is_empty(),
            affected: changed_ids.len(),
            folder: None,
            changed_ids,
            cleanup_pending_ids: Vec::new(),
            article_id: None,
            cover_url: None,
        },
    ))
}

async fn handle_merge_folder(
    state: &Arc<AppState>,
    source_folder_id: Option<i32>,
    target_folder_id: Option<i32>,
) -> Result<(StatusCode, GalleryActionResult), Response> {
    let Some(src) = source_folder_id.filter(|v| *v > 0) else {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_source_folder_id",
            "合并目录必须提供有效的 source_folder_id（>0）",
        ));
    };
    let Some(dst) = target_folder_id.filter(|v| *v >= 0) else {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_folder_id",
            "合并目录必须提供有效的目标 folder_id（0 表示未分类）",
        ));
    };
    if src == dst {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "same_folder",
            "源目录与目标目录不能相同",
        ));
    }

    let txn = state
        .db
        .begin_with_config(Some(IsolationLevel::Serializable), None)
        .await
        .map_err(|e| envelope::db_err("v1_gallery_merge_txn", &e))?;

    let src_row = txn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT id FROM image_folder WHERE id = $1 FOR UPDATE",
            vec![src.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_merge_src", &e))?;
    if src_row.is_none() {
        return Err(envelope::err(
            StatusCode::NOT_FOUND,
            "folder_not_found",
            format!("源相册目录 #{src} 不存在"),
        ));
    }
    if dst > 0 {
        let dst_row = txn
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT id FROM image_folder WHERE id = $1 FOR UPDATE",
                vec![dst.into()],
            ))
            .await
            .map_err(|e| envelope::db_err("v1_gallery_merge_dst", &e))?;
        if dst_row.is_none() {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "folder_not_found",
                format!("目标相册目录 #{dst} 不存在"),
            ));
        }
        let is_descendant = txn
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "WITH RECURSIVE anc AS ( \
                    SELECT id, parent_id, 1 AS depth FROM image_folder WHERE id = $1 \
                    UNION ALL \
                    SELECT f.id, f.parent_id, a.depth + 1 FROM image_folder f \
                    JOIN anc a ON f.id = a.parent_id WHERE a.depth < 16 \
                 ) SELECT 1 FROM anc WHERE id = $2 LIMIT 1",
                vec![dst.into(), src.into()],
            ))
            .await
            .map_err(|e| envelope::db_err("v1_gallery_merge_cycle", &e))?;
        if is_descendant.is_some() {
            return Err(envelope::err(
                StatusCode::CONFLICT,
                "invalid_folder_hierarchy",
                "不能把父目录合并进它的子目录",
            ));
        }
    }

    let child_collision = txn
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT c.name FROM image_folder c \
             JOIN image_folder d ON COALESCE(d.parent_id, 0) = $1 AND lower(d.name) = lower(c.name) \
             WHERE c.parent_id = $2 LIMIT 1",
            vec![dst.into(), src.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_merge_collision", &e))?;
    if let Some(row) = child_collision {
        let name: String = row.try_get("", "name").unwrap_or_default();
        return Err(envelope::err(
            StatusCode::CONFLICT,
            "duplicate_folder_name",
            format!("目标目录下已存在同名子目录「{name}」，请先合并或重命名该子目录"),
        ));
    }

    let moved_rows = txn
        .query_all(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE image_metadata SET folder_id = NULLIF($1, 0) \
             WHERE folder_id = $2 RETURNING image_id",
            vec![dst.into(), src.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_merge_images", &e))?;
    let changed_ids: Vec<i32> = moved_rows
        .into_iter()
        .filter_map(|r| r.try_get("", "image_id").ok())
        .collect();

    let reparented = txn
        .execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE image_folder SET parent_id = NULLIF($1, 0) WHERE parent_id = $2",
            vec![dst.into(), src.into()],
        ))
        .await
        .map_err(|e| envelope::db_err("v1_gallery_merge_children", &e))?;

    txn.commit()
        .await
        .map_err(|e| envelope::db_err("v1_gallery_merge_commit", &e))?;

    let affected = changed_ids.len() + reparented.rows_affected() as usize;
    Ok((
        StatusCode::OK,
        GalleryActionResult {
            action: "merge_folder".to_owned(),
            changed: affected > 0,
            affected,
            folder: None,
            changed_ids,
            cleanup_pending_ids: Vec::new(),
            article_id: None,
            cover_url: None,
        },
    ))
}

/// `POST /api/v1/admin/gallery/actions`
pub async fn gallery_actions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<GalleryActionBody>,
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
        path: "/api/v1/admin/gallery/actions".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, move || async move {
        match body.action.trim() {
            "create_folder" => {
                handle_create_folder(&state_op, body.name.as_deref(), body.parent_id.unwrap_or(0))
                    .await
            }
            "delete_folder" => handle_delete_folder(&state_op, body.folder_id).await,
            "move" => {
                let image_ids = resolve_image_ids(&body);
                let Some(folder_id) = body.folder_id.filter(|v| *v >= 0) else {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "invalid_folder_id",
                        "移动图片必须提供有效的目标 folder_id（0 表示未分类）",
                    ));
                };
                if image_ids.is_empty() {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "empty_image_ids",
                        "请至少指定一张图片编号",
                    ));
                }
                run_gallery_intent(
                    &state_op,
                    actor.id,
                    Intent::Move {
                        image_ids,
                        folder_id,
                    },
                )
                .await
            }
            "batch_move" => handle_batch_move(&state_op, &body.moves).await,
            "merge_folder" => {
                handle_merge_folder(&state_op, body.source_folder_id, body.folder_id).await
            }
            "favorite" => {
                let image_ids = resolve_image_ids(&body);
                let Some(is_favorite) = body.is_favorite else {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "missing_is_favorite",
                        "收藏操作必须显式指定 is_favorite（true 或 false）",
                    ));
                };
                if image_ids.is_empty() {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "empty_image_ids",
                        "请至少指定一张图片编号",
                    ));
                }
                run_gallery_intent(
                    &state_op,
                    actor.id,
                    Intent::Favorite {
                        image_ids,
                        is_favorite,
                    },
                )
                .await
            }
            "update_metadata" => {
                let Some(image_id) = resolve_single_image_id(&body).filter(|v| *v > 0) else {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "invalid_image_id",
                        "更新图片元数据必须指定单张有效的 image_id",
                    ));
                };
                let patch = Patch {
                    display_name: body.display_name,
                    description: body.description,
                    folder_id: body.folder_id,
                    is_favorite: body.is_favorite,
                };
                run_gallery_intent(
                    &state_op,
                    actor.id,
                    Intent::Metadata {
                        items: vec![Item {
                            image_id,
                            changes: patch,
                        }],
                    },
                )
                .await
            }
            "delete_images" => {
                let image_ids = resolve_image_ids(&body);
                if image_ids.is_empty() {
                    return Err(envelope::err(
                        StatusCode::BAD_REQUEST,
                        "empty_image_ids",
                        "删除图片请至少指定一张图片编号",
                    ));
                }
                run_gallery_intent(&state_op, actor.id, Intent::Delete { image_ids }).await
            }
            "set_article_cover" => {
                handle_set_article_cover(
                    &state_op,
                    actor.id,
                    body.article_id,
                    resolve_single_image_id(&body),
                    body.fit.as_deref(),
                )
                .await
            }
            _ => Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_gallery_action",
                "不支持的图库操作类型",
            )),
        }
    })
    .await
}
