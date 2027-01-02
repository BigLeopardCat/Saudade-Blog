//! Admin gallery console, folder/transfer management, and image upload endpoints (`/api/v1/admin/*`).

use axum::{
    extract::{Multipart, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use std::sync::Arc;

use crate::routes::{
    gallery::{
        self,
        actions::{Change as ImageActionChange, Intent as ImageActionIntent},
        folders::{Create as FolderCreate, ListQuery as FolderListQuery},
        metadata::Change as ImageMetadataChange,
        transfers::{Approval as TransferApproval, Intent as TransferIntent},
        ListQuery as GalleryListQuery,
    },
    upload::R2UsageQuery,
    AppState,
};

use super::{admin_gallery::map_gallery_action_err, auth::require_admin, envelope};

const TRANSFER_CONFLICT_MSG: &str = "图片或存储目标暂不可确认，请刷新后重试";

/// `POST /api/v1/admin/uploads`
pub async fn upload_image(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match crate::routes::upload::upload_image_detailed(state, multipart).await {
        Ok(uploaded) => envelope::ok_with_meta(
            uploaded.url,
            envelope::V1Meta {
                image_id: Some(uploaded.id),
                storage: Some(uploaded.storage.to_owned()),
                ..Default::default()
            },
        ),
        Err(resp) => envelope::from_legacy(Json(resp), StatusCode::BAD_REQUEST, "upload_failed"),
    }
}

/// `GET /api/v1/admin/images/r2`
pub async fn r2_usage(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    query: Query<R2UsageQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::upload::r2_usage(State(state), query).await;
    envelope::from_legacy(resp, StatusCode::SERVICE_UNAVAILABLE, "r2_usage_failed")
}

/// `GET /api/v1/admin/gallery/images`
pub async fn list_images(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    query: Query<GalleryListQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = gallery::list(State(state), headers, query).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "gallery_list_failed")
}

/// `PUT /api/v1/admin/gallery/images/{id}`
pub async fn update_image(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<i32>,
    payload: Json<ImageMetadataChange>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = gallery::metadata::change(State(state), headers, path, payload).await;
    envelope::from_legacy(resp, StatusCode::CONFLICT, "gallery_update_failed")
}

/// `GET /api/v1/admin/gallery/folders`
pub async fn list_folders(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    query: Query<FolderListQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = gallery::folders::list(State(state), query).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "gallery_folders_failed")
}

/// `POST /api/v1/admin/gallery/folders`
pub async fn create_folder(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    payload: Json<FolderCreate>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = gallery::folders::create(State(state), payload).await;
    envelope::from_legacy(
        resp,
        StatusCode::BAD_REQUEST,
        "gallery_folder_create_failed",
    )
}

/// `DELETE /api/v1/admin/gallery/folders/{id}`
pub async fn delete_folder(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<i32>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = gallery::folders::remove(State(state), path).await;
    envelope::from_legacy(resp, StatusCode::CONFLICT, "gallery_folder_delete_failed")
}

/// `GET /api/v1/admin/gallery/transfers`
pub async fn list_transfers(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match gallery::transfers::list_for(&state.db, actor.id).await {
        Ok(jobs) => envelope::ok(jobs),
        Err(_) => envelope::err(
            StatusCode::CONFLICT,
            "gallery_transfer_conflict",
            TRANSFER_CONFLICT_MSG,
        ),
    }
}

/// `POST /api/v1/admin/gallery/transfers/prepare`
pub async fn prepare_transfer(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(intent): Json<TransferIntent>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match gallery::transfers::prepare_in(&state.db, actor.id, intent).await {
        Ok(preview) => envelope::ok(preview),
        Err(_) => envelope::err(
            StatusCode::CONFLICT,
            "gallery_transfer_conflict",
            TRANSFER_CONFLICT_MSG,
        ),
    }
}

/// `POST /api/v1/admin/gallery/transfers`
pub async fn execute_transfer(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(input): Json<TransferApproval>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match gallery::transfers::enqueue(&state.db, actor.id, input).await {
        Ok(job) => envelope::ok(job),
        Err(_) => envelope::err(
            StatusCode::CONFLICT,
            "gallery_transfer_conflict",
            TRANSFER_CONFLICT_MSG,
        ),
    }
}

/// `POST /api/v1/admin/gallery/image-actions/prepare`
pub async fn prepare_image_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(intent): Json<ImageActionIntent>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match gallery::actions::prepare_change(&state.db, actor.id, intent).await {
        Ok(prepared) => envelope::ok(prepared),
        Err(err) => map_gallery_action_err(err),
    }
}

/// `POST /api/v1/admin/gallery/image-actions`
pub async fn execute_image_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(input): Json<ImageActionChange>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match gallery::actions::execute_change(&state.db, actor.id, input).await {
        Ok(outcome) => {
            if !outcome.cleanup_pending_ids.is_empty() {
                gallery::deletions::wake(state.clone());
            }
            envelope::ok(outcome)
        }
        Err(err) => map_gallery_action_err(err),
    }
}
