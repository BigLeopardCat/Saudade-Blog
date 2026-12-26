//! Admin statistics report endpoints (`/api/v1/admin/stats/*`).

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use std::{collections::HashMap, sync::Arc};

use crate::routes::AppState;

use super::{auth::require_admin, envelope};

/// `GET /api/v1/admin/stats/notes`
pub async fn note_report(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::note_stats::note_report(State(state)).await;
    envelope::from_legacy(resp, StatusCode::INTERNAL_SERVER_ERROR, "note_stats_failed")
}

/// `GET /api/v1/admin/stats/notes/periods`
pub async fn note_period_report(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    query: Query<HashMap<String, String>>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::note_stats::note_period_report(State(state), query).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "note_period_stats_failed")
}

/// `GET /api/v1/admin/stats/users`
pub async fn user_stats(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::stats::user_stats(State(state)).await;
    envelope::from_legacy(resp, StatusCode::INTERNAL_SERVER_ERROR, "user_stats_failed")
}

/// `GET /api/v1/admin/stats/support`
pub async fn support_stats(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::stats::support_stats(State(state)).await;
    envelope::from_legacy(
        resp,
        StatusCode::INTERNAL_SERVER_ERROR,
        "support_stats_failed",
    )
}
