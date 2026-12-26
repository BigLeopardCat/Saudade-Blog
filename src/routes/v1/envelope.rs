//! Uniform HTTP status and JSON response envelope for `/api/v1/*`.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct V1Meta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotent_replay: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct V1Success<T: Serialize> {
    pub data: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<V1Meta>,
}

#[derive(Debug, Serialize)]
pub struct V1ErrorBody {
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct V1Error {
    pub error: V1ErrorBody,
}

pub fn ok<T: Serialize>(data: T) -> Response {
    (StatusCode::OK, Json(V1Success { data, meta: None })).into_response()
}

pub fn ok_with_meta<T: Serialize>(data: T, meta: V1Meta) -> Response {
    (
        StatusCode::OK,
        Json(V1Success {
            data,
            meta: Some(meta),
        }),
    )
        .into_response()
}

pub fn created<T: Serialize>(data: T) -> Response {
    (StatusCode::CREATED, Json(V1Success { data, meta: None })).into_response()
}

pub fn ok_paged<T: Serialize>(data: T, total: i64, page: u64, page_size: u64) -> Response {
    (
        StatusCode::OK,
        Json(V1Success {
            data,
            meta: Some(V1Meta {
                total: Some(total),
                page: Some(page),
                page_size: Some(page_size),
                ..Default::default()
            }),
        }),
    )
        .into_response()
}

pub fn err(status: StatusCode, code: &'static str, message: impl Into<String>) -> Response {
    (
        status,
        Json(V1Error {
            error: V1ErrorBody {
                code,
                message: message.into(),
            },
        }),
    )
        .into_response()
}

pub fn db_err(context: &str, error: &sea_orm::DbErr) -> Response {
    tracing::error!(context, error = %error, "v1 database error");
    err(
        StatusCode::SERVICE_UNAVAILABLE,
        "service_unavailable",
        "服务暂时不可用，请稍后重试",
    )
}

pub fn from_legacy<T: Serialize>(
    Json(resp): Json<crate::utils::ApiResponse<T>>,
    err_status: StatusCode,
    err_code: &'static str,
) -> Response {
    if resp.code == 200 {
        ok(resp.data)
    } else {
        let status = match resp.code {
            400 => StatusCode::BAD_REQUEST,
            403 => StatusCode::FORBIDDEN,
            404 => StatusCode::NOT_FOUND,
            409 => StatusCode::CONFLICT,
            429 => StatusCode::TOO_MANY_REQUESTS,
            _ => err_status,
        };
        let code = match resp.code {
            404 => "not_found",
            409 => "conflict",
            429 => "rate_limited",
            _ => err_code,
        };
        err(status, code, resp.message)
    }
}

pub fn from_legacy_page<T: Serialize>(
    Json(resp): Json<crate::utils::ApiResponsePage<T>>,
    err_status: StatusCode,
    err_code: &'static str,
) -> Response {
    if resp.base.code == 200 {
        (
            StatusCode::OK,
            Json(V1Success {
                data: resp.base.data,
                meta: resp.total.map(|total| V1Meta {
                    total: Some(total),
                    ..Default::default()
                }),
            }),
        )
            .into_response()
    } else {
        err(err_status, err_code, resp.base.message)
    }
}
