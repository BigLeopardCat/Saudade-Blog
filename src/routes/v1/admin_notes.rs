//! Admin notes, editor drafts, and paginated moderation list endpoints (`/api/v1/admin/*`).

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use std::sync::Arc;

use crate::routes::{
    comments::CommentAdminQuery,
    notes::{
        admin_list::ListQuery as AdminNotesListQuery, drafts::AutosaveDraftRequest,
        UpsertNoteRequest,
    },
    talks::BoardAdminQuery,
    AppState,
};

use super::{auth::require_admin, envelope};

/// `GET /api/v1/admin/notes`
pub async fn list_notes(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    query: Query<AdminNotesListQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match crate::routes::notes::admin_list::list(State(state), query).await {
        Ok(resp) => envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "admin_notes_failed"),
        Err(StatusCode::BAD_REQUEST) => {
            envelope::err(StatusCode::BAD_REQUEST, "invalid_query", "文章筛选参数无效")
        }
        Err(_) => envelope::err(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            "文章列表加载失败，请重试",
        ),
    }
}

/// `GET /api/v1/admin/notes/count`
pub async fn count_notes(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match crate::routes::notes::admin_list::count(State(state)).await {
        Ok(resp) => envelope::from_legacy(
            resp,
            StatusCode::INTERNAL_SERVER_ERROR,
            "admin_notes_count_failed",
        ),
        Err(_) => envelope::err(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            "文章数量加载失败，请重试",
        ),
    }
}

/// `POST /api/v1/admin/notes`
pub async fn create_note(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    payload: Json<UpsertNoteRequest>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::notes::create_note(State(state), headers, payload).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "create_note_failed")
}

/// `PUT /api/v1/admin/notes/{id}`
pub async fn update_note(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<i32>,
    payload: Json<UpsertNoteRequest>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::notes::update_note(State(state), path, headers, payload).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "update_note_failed")
}

/// `POST /api/v1/admin/notes/drafts/autosave`
pub async fn autosave_note(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    payload: Json<AutosaveDraftRequest>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::notes::autosave_note(State(state), headers, payload).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "autosave_draft_failed")
}

/// `GET /api/v1/admin/notes/{id}/editor`
pub async fn get_note_for_edit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match crate::routes::notes::drafts::load_note_for_edit(&state.db, id).await {
        Ok(dto) => envelope::ok(dto),
        Err(sea_orm::DbErr::RecordNotFound(_)) => {
            envelope::err(StatusCode::NOT_FOUND, "not_found", "文章不存在")
        }
        Err(e) => envelope::db_err("v1_admin_note_editor", &e),
    }
}

/// `GET /api/v1/admin/board`
pub async fn list_board_admin(
    State(state): State<Arc<AppState>>,
    query: Query<BoardAdminQuery>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::talks::list_board_admin(State(state), query, headers).await;
    envelope::from_legacy_page(resp, StatusCode::BAD_REQUEST, "admin_board_query_failed")
}

/// `GET /api/v1/admin/comments`
pub async fn list_comments_admin(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    query: Query<CommentAdminQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::comments::list_comments_admin(State(state), headers, query).await;
    envelope::from_legacy_page(resp, StatusCode::BAD_REQUEST, "admin_comments_query_failed")
}
