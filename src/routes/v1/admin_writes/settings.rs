use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use serde::Serialize;
use std::sync::Arc;

use crate::routes::{
    web_info::{apply_web_settings, load_web_settings, WebSettingError, WebSettingPayload},
    AppState,
};

use super::super::{
    auth::require_admin,
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
};

#[derive(Serialize)]
pub struct SettingsUpdatedResult {
    pub updated: bool,
}

/// `GET /api/v1/admin/settings`
pub async fn get_settings(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match load_web_settings(&state.db).await {
        Ok(payload) => envelope::ok(payload),
        Err(e) => envelope::db_err("v1_admin_settings_get", &e),
    }
}

/// `PATCH /api/v1/admin/settings`
pub async fn patch_settings(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<WebSettingPayload>,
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
        method: "PATCH",
        path: "/api/v1/admin/settings".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });
    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        match apply_web_settings(&state_op.db, body).await {
            Ok(()) => Ok((StatusCode::OK, SettingsUpdatedResult { updated: true })),
            Err(WebSettingError::Invalid(msg)) => Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_setting",
                msg,
            )),
            Err(WebSettingError::Db(e)) => Err(envelope::db_err("v1_admin_settings_patch", &e)),
        }
    })
    .await
}
