use super::Claims;
use axum::{
    extract::Request,
    http::{Method, StatusCode},
    middleware::Next,
    response::Response,
};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};

pub const BACKGROUND_TTL_SECS: usize = 14 * 86400;
pub const SHORT_TTL_SECS: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Tools,
    Background,
    Steward,
}

#[derive(Serialize, Deserialize)]
pub struct Grant {
    pub sub: i32,
    pub exp: usize,
    pub role: String,
    pub ver: i32,
    aud: String,
    pub scope: Scope,
}

pub fn issue(uid: i32, role: &str, version: i32, scope: Scope, now: usize) -> Option<String> {
    let secret = std::env::var("BLOG_DELEGATION_SECRET")
        .ok()
        .filter(|s| s.len() >= 32)?;
    let grant = Grant {
        sub: uid,
        role: role.into(),
        ver: version,
        exp: now
            + if scope == Scope::Background {
                BACKGROUND_TTL_SECS
            } else {
                SHORT_TTL_SECS
            },
        aud: "blog-tools".into(),
        scope,
    };
    encode(
        &Header::default(),
        &grant,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .ok()
}

pub fn verify(token: &str) -> Option<Grant> {
    let secret = std::env::var("BLOG_DELEGATION_SECRET")
        .ok()
        .filter(|s| s.len() >= 32)?;
    let mut validation = Validation {
        leeway: 0,
        ..Default::default()
    };
    validation.set_audience(&["blog-tools"]);
    // Numeric sub is mandatory through Grant deserialization, not the library string-sub parser.
    validation.set_required_spec_claims(&["exp", "aud"]);
    let grant = decode::<Grant>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )
    .ok()?
    .claims;
    (grant.sub > 0).then_some(grant)
}

impl Grant {
    pub fn claims(self) -> Claims {
        Claims {
            sub: self.sub,
            exp: self.exp,
            role: self.role,
            ver: Some(self.ver),
            aud: Some(self.aud),
        }
    }
}

mod permissions;
pub fn allows(scope: Scope, method: &Method, path: &str) -> bool {
    permissions::allows(scope, method, path)
}

pub async fn boundary(request: Request, next: Next) -> Result<Response, StatusCode> {
    // Reject delegation tokens smuggled via browser session cookie (defense-in-depth).
    if let Some(cookie_tok) = super::extract_cookie(request.headers(), super::AUTH_COOKIE_NAME)
        && verify(cookie_tok).is_some()
    {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(token) = request
        .headers()
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .map(|v| v.strip_prefix("Bearer ").unwrap_or(v).trim())
        .filter(|t| !t.is_empty())
        && let Some(grant) = verify(token)
        && !allows(grant.scope, request.method(), request.uri().path())
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(request).await)
}

pub async fn exchange(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::routes::AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<
    (
        [(axum::http::header::HeaderName, &'static str); 1],
        axum::Json<crate::utils::ApiResponse<serde_json::Value>>,
    ),
    StatusCode,
> {
    use sea_orm::EntityTrait;
    let claims = super::claims_from_headers(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let actor = crate::entity::user::Entity::find_by_id(claims.sub)
        .one(&state.db)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    crate::authz::check_token(actor.status, actor.token_version, claims.ver)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;
    let token = issue(
        actor.id,
        &actor.role,
        actor.token_version,
        Scope::Tools,
        chrono::Utc::now().timestamp() as usize,
    )
    .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        axum::Json(crate::utils::ApiResponse::success(
            serde_json::json!({"uid": actor.id, "token": token, "expiresIn": 300}),
        )),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_only_writes_bounded_automation_effects() {
        assert!(allows(
            Scope::Background,
            &Method::GET,
            "/api/protected/automation-actor"
        ));
        assert!(allows(
            Scope::Background,
            &Method::POST,
            "/api/protected/automation-results"
        ));
        assert!(allows(
            Scope::Background,
            &Method::POST,
            "/api/protected/automation-announcements"
        ));
        assert!(!allows(
            Scope::Background,
            &Method::POST,
            "/api/protected/announcements"
        ));
        assert!(!allows(
            Scope::Background,
            &Method::DELETE,
            "/api/protect/delImg"
        ));
        assert!(!allows(
            Scope::Background,
            &Method::POST,
            "/api/chat/stream"
        ));
        assert!(!allows(Scope::Tools, &Method::POST, "/api/login"));
        assert!(!allows(
            Scope::Tools,
            &Method::POST,
            "/api/protected/auth/password"
        ));
    }
}
