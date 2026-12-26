//! Admin AI image generation workbench and automation result delivery endpoints (`/api/v1/admin/*`).

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use std::sync::Arc;

use crate::routes::{
    automation_results::Delivery as AutomationDelivery,
    image_generation::{self, errors::JobError, Acceptance, Approval, Draft},
    AppState,
};

use super::{auth::require_admin, envelope};

fn map_job_error(err: JobError) -> Response {
    match err {
        JobError::Invalid(msg) => envelope::err(StatusCode::BAD_REQUEST, "invalid_image_job", msg),
        JobError::Conflict(msg) => envelope::err(StatusCode::CONFLICT, "image_job_conflict", msg),
        JobError::Missing => envelope::err(StatusCode::NOT_FOUND, "not_found", "生图记录不存在"),
        JobError::Unauthorized => envelope::err(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "登录状态不可用，请重新登录",
        ),
        JobError::Database(e) => envelope::db_err("v1_admin_image_generation", &e),
    }
}

/// `GET /api/v1/admin/image-generation/options`
pub async fn options(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = image_generation::options().await;
    envelope::from_legacy(
        resp,
        StatusCode::SERVICE_UNAVAILABLE,
        "image_gen_options_failed",
    )
}

/// `GET /api/v1/admin/image-generation/articles/{id}`
pub async fn article_context(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<i32>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = image_generation::article_context(State(state), path).await;
    envelope::from_legacy(resp, StatusCode::NOT_FOUND, "image_gen_article_not_found")
}

/// `GET /api/v1/admin/image-generation/jobs`
pub async fn list_jobs(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = image_generation::list(State(state), headers).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "image_gen_list_failed")
}

/// `POST /api/v1/admin/image-generation/jobs`
pub async fn create_job(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    payload: Json<Draft>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = image_generation::create(State(state), headers, payload).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "image_gen_create_failed")
}

/// `GET /api/v1/admin/image-generation/jobs/{id}`
pub async fn get_job(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<String>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = image_generation::detail(State(state), headers, path).await;
    envelope::from_legacy(resp, StatusCode::NOT_FOUND, "image_gen_not_found")
}

/// `DELETE /api/v1/admin/image-generation/jobs/{id}`
pub async fn delete_job(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<String>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match image_generation::remove(State(state), headers, path).await {
        Ok(resp) => envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "image_gen_delete_failed"),
        Err(err) => map_job_error(err),
    }
}

/// `POST /api/v1/admin/image-generation/jobs/{id}/approve`
pub async fn approve_job(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<String>,
    payload: Json<Approval>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = image_generation::approve(State(state), headers, path, payload).await;
    envelope::from_legacy(resp, StatusCode::CONFLICT, "image_gen_approve_failed")
}

/// `POST /api/v1/admin/image-generation/jobs/{id}/accept`
pub async fn accept_job(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<String>,
    payload: Json<Acceptance>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match image_generation::accept(State(state), headers, path, payload).await {
        Ok(resp) => envelope::from_legacy(resp, StatusCode::CONFLICT, "image_gen_accept_failed"),
        Err(err) => map_job_error(err),
    }
}

/// `POST /api/v1/admin/image-generation/jobs/{id}/reject`
pub async fn reject_job(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<String>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = image_generation::reject(State(state), headers, path).await;
    envelope::from_legacy(resp, StatusCode::CONFLICT, "image_gen_reject_failed")
}

/// `POST /api/v1/admin/image-generation/jobs/{id}/retry`
pub async fn retry_job(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<String>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match image_generation::retry(State(state), headers, path).await {
        Ok(resp) => envelope::from_legacy(resp, StatusCode::CONFLICT, "image_gen_retry_failed"),
        Err(err) => map_job_error(err),
    }
}

/// `POST /api/v1/admin/automation-results`
pub async fn deliver_automation_result(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    payload: Json<AutomationDelivery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match crate::routes::automation_results::deliver(State(state), headers, payload).await {
        Ok(resp) => {
            envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "automation_result_failed")
        }
        Err((status, Json(err_resp))) => {
            envelope::err(status, "automation_result_failed", err_resp.message)
        }
    }
}
