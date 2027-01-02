use crate::entity::user;
use crate::routes::AppState;
use axum::{
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::Response,
};
use sea_orm::EntityTrait;
use sha2::{Digest, Sha256};
use std::sync::Arc;

const PUBLIC_CACHE_MAX_BYTES: usize = 4 * 1024 * 1024;
const PUBLIC_CACHE_CONTROL: &str = "public, max-age=30, stale-while-revalidate=60";

/// Public read-only JSON paths eligible for weak ETag + short `Cache-Control`.
/// Excludes viewer-dependent (`/stats`, `/comments`), media streams, and large exports.
pub fn is_cacheable_public_path(path: &str) -> bool {
    if path.starts_with("/api/v1/public/") {
        return true;
    }
    if matches!(
        path,
        "/api/public/notes"
            | "/api/public/notes/page"
            | "/api/public/notes/feed"
            | "/api/public/topnotes"
            | "/api/public/articles"
            | "/api/public/categories"
            | "/api/public/category"
            | "/api/public/tags"
            | "/api/public/tagone"
            | "/api/public/tagtwo"
            | "/api/public/archive"
            | "/api/public/talk"
            | "/api/public/talk/feed"
            | "/api/public/user"
            | "/api/public/social"
            | "/api/public/announcements"
            | "/api/public/pinned-announcements"
            | "/api/public/graph/manifest"
    ) {
        return true;
    }
    if let Some(rest) = path.strip_prefix("/api/public/notes/") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(rest) = path.strip_prefix("/api/public/talk/") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

fn normalize_etag(raw: &str) -> &str {
    let trimmed = raw.trim();
    trimmed.strip_prefix("W/").unwrap_or(trimmed)
}

fn weak_etag_match(if_none_match: &str, etag: &str) -> bool {
    let target = normalize_etag(etag);
    if_none_match.split(',').any(|candidate| {
        let trimmed = candidate.trim();
        trimmed == "*" || normalize_etag(trimmed) == target
    })
}

pub async fn public_read_cache(req: Request, next: Next) -> Response {
    let eligible = req.method() == Method::GET
        && !req.headers().contains_key(header::AUTHORIZATION)
        && crate::auth_jwt::extract_cookie(req.headers(), crate::auth_jwt::AUTH_COOKIE_NAME)
            .is_none()
        && is_cacheable_public_path(req.uri().path());
    if !eligible {
        return next.run(req).await;
    }

    let if_none_match = req
        .headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);

    let resp = next.run(req).await;
    if resp.status() != StatusCode::OK {
        return resp;
    }
    let has_cache_hdr = resp.headers().contains_key(header::CACHE_CONTROL)
        || resp.headers().contains_key(header::ETAG);
    let is_json = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.starts_with("application/json"));
    let too_large = resp
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok())
        .is_some_and(|n| n > PUBLIC_CACHE_MAX_BYTES);
    if has_cache_hdr || !is_json || too_large {
        return resp;
    }

    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = to_bytes(body, PUBLIC_CACHE_MAX_BYTES).await else {
        parts.status = StatusCode::INTERNAL_SERVER_ERROR;
        return Response::from_parts(parts, Body::empty());
    };
    let digest = Sha256::digest(&bytes);
    let etag_str = format!("W/\"{}\"", hex::encode(&digest[..16]));
    let Ok(etag_val) = HeaderValue::from_str(&etag_str) else {
        return Response::from_parts(parts, Body::from(bytes));
    };

    parts.headers.insert(header::ETAG, etag_val.clone());
    parts.headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(PUBLIC_CACHE_CONTROL),
    );
    parts.headers.insert(
        header::VARY,
        HeaderValue::from_static("Authorization, Cookie"),
    );

    if if_none_match
        .as_deref()
        .is_some_and(|hdr| weak_etag_match(hdr, &etag_str))
    {
        parts.status = StatusCode::NOT_MODIFIED;
        parts.headers.remove(header::CONTENT_LENGTH);
        return Response::from_parts(parts, Body::empty());
    }

    Response::from_parts(parts, Body::from(bytes))
}

fn percent_decode_once(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_forbidden_download_path(raw_path: &str) -> bool {
    let once = percent_decode_once(raw_path);
    let decoded = percent_decode_once(&once);
    for candidate in [raw_path, once.as_str(), decoded.as_str()] {
        for seg in candidate.split(['/', '\\']) {
            let lower = seg.trim().to_ascii_lowercase();
            if lower.is_empty() || lower == "." {
                continue;
            }
            if lower == ".." || lower == "support-feedback" || lower == ".thumbs" {
                return true;
            }
        }
    }
    false
}

pub async fn download_headers(req: Request, next: Next) -> Response {
    let req_path = req.uri().path();
    // Private support screenshots must be fetched via the authenticated `/api/v1/me/support/attachments/{name}` route.
    if is_forbidden_download_path(req_path) {
        return axum::response::IntoResponse::into_response((
            StatusCode::FORBIDDEN,
            "support attachments require authentication",
        ));
    }
    let is_image = crate::utils::is_image_path(req_path);
    let mut resp = next.run(req).await;
    let status = resp.status();
    let headers = resp.headers_mut();
    if !is_image {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
        headers.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment"),
        );
    } else if status.is_success() && !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp
}

/// Enforce double-submit CSRF validation for state-changing requests authenticated via cookie.
pub async fn csrf_guard(req: Request<Body>, next: Next) -> Result<Response, StatusCode> {
    let is_mutation = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if is_mutation
        && !req.headers().contains_key(header::AUTHORIZATION)
        && crate::auth_jwt::extract_cookie(req.headers(), crate::auth_jwt::AUTH_COOKIE_NAME)
            .is_some()
        && !crate::auth_jwt::verify_cookie_csrf(req.headers())
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(req).await)
}

pub async fn auth_guard(
    State(state): State<Arc<AppState>>,
    req: Request<Body>,
    next: Next,
) -> Result<Response, StatusCode> {
    let clean_token = crate::auth_jwt::extract_token(req.headers());

    match clean_token {
        Some(clean_token) => {
            if let Some(claims) = crate::auth_jwt::verify_token(clean_token) {
                let user_db = user::Entity::find_by_id(claims.sub)
                    .one(&state.db)
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                match user_db {
                    Some(u) => {
                        if crate::authz::check_token(u.status, u.token_version, claims.ver).is_err()
                        {
                            return Err(StatusCode::UNAUTHORIZED);
                        }
                        if crate::authz::can_access_console(&u.role) {
                            Ok(next.run(req).await)
                        } else {
                            Err(StatusCode::FORBIDDEN)
                        }
                    }
                    None => Err(StatusCode::UNAUTHORIZED),
                }
            } else {
                Err(StatusCode::UNAUTHORIZED)
            }
        }
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::get};
    use tower::ServiceExt;

    fn test_router() -> Router {
        Router::new()
            .route(
                "/api/public/notes/42",
                get(|| async { Json(serde_json::json!({"code": 200, "data": {"id": 42}})) }),
            )
            .route(
                "/api/public/notes/42/stats",
                get(|| async { Json(serde_json::json!({"code": 200, "data": {"views": 9}})) }),
            )
            .route(
                "/api/v1/public/articles",
                get(|| async { Json(serde_json::json!({"ok": true, "data": []})) }),
            )
            .layer(axum::middleware::from_fn(public_read_cache))
    }

    #[tokio::test]
    async fn public_get_emits_etag_and_returns_304_on_if_none_match() {
        let app = test_router();
        let req1 = Request::builder()
            .uri("/api/public/notes/42")
            .body(Body::empty())
            .unwrap();
        let res1 = app.clone().oneshot(req1).await.unwrap();
        assert_eq!(res1.status(), StatusCode::OK);
        let etag = res1
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(etag.starts_with("W/\""));
        assert_eq!(
            res1.headers().get(header::CACHE_CONTROL).unwrap(),
            PUBLIC_CACHE_CONTROL
        );
        assert_eq!(
            res1.headers().get(header::VARY).unwrap(),
            "Authorization, Cookie"
        );

        let req2 = Request::builder()
            .uri("/api/public/notes/42")
            .header(header::IF_NONE_MATCH, etag)
            .body(Body::empty())
            .unwrap();
        let res2 = app.oneshot(req2).await.unwrap();
        assert_eq!(res2.status(), StatusCode::NOT_MODIFIED);
        let body2 = to_bytes(res2.into_body(), 1024).await.unwrap();
        assert!(body2.is_empty());
    }

    #[tokio::test]
    async fn authenticated_or_stats_requests_bypass_public_cache() {
        let app = test_router();
        let auth_req = Request::builder()
            .uri("/api/public/notes/42")
            .header(header::AUTHORIZATION, "Bearer secret-jwt")
            .body(Body::empty())
            .unwrap();
        let auth_res = app.clone().oneshot(auth_req).await.unwrap();
        assert_eq!(auth_res.status(), StatusCode::OK);
        assert!(auth_res.headers().get(header::CACHE_CONTROL).is_none());

        let stats_req = Request::builder()
            .uri("/api/public/notes/42/stats")
            .body(Body::empty())
            .unwrap();
        let stats_res = app.oneshot(stats_req).await.unwrap();
        assert_eq!(stats_res.status(), StatusCode::OK);
        assert!(stats_res.headers().get(header::ETAG).is_none());
    }

    #[test]
    fn path_filter_allows_public_reads_and_blocks_private_or_stats() {
        assert!(is_cacheable_public_path("/api/public/notes/132"));
        assert!(is_cacheable_public_path("/api/public/notes/feed"));
        assert!(is_cacheable_public_path("/api/v1/public/articles"));
        assert!(!is_cacheable_public_path("/api/public/notes/132/stats"));
        assert!(!is_cacheable_public_path("/api/public/notes/132/comments"));
        assert!(!is_cacheable_public_path("/api/protected/notes"));
    }

    #[test]
    fn forbidden_download_path_blocks_percent_encoding_and_normalization_bypasses() {
        assert!(is_forbidden_download_path("/support-feedback/1_abc.png"));
        assert!(is_forbidden_download_path("/%73upport-feedback/1_abc.png"));
        assert!(is_forbidden_download_path(
            "/%2573upport-feedback/1_abc.png"
        ));
        assert!(is_forbidden_download_path("//support-feedback/1_abc.png"));
        assert!(is_forbidden_download_path("/./support-feedback/1_abc.png"));
        assert!(is_forbidden_download_path("/.thumbs/cover.webp"));
        assert!(is_forbidden_download_path("/foo/../bar.png"));
        assert!(!is_forbidden_download_path("/2026/cover.webp"));
    }

    #[test]
    fn empty_authorization_header_does_not_fall_back_to_cookie() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer   "));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("saudade_auth=cookie-jwt-value"),
        );
        assert!(crate::auth_jwt::extract_token(&headers).is_none());
    }
}
