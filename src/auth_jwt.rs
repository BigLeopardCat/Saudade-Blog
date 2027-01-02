use axum::http::{header, HeaderMap};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use sea_orm::{DatabaseConnection, EntityTrait};
use serde::{Deserialize, Serialize};
use std::env;
pub mod delegation;
pub mod secret;

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: i32,
    pub exp: usize,
    pub role: String,
    #[serde(default)]
    pub ver: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aud: Option<String>,
}

pub const AUTH_COOKIE_NAME: &str = "saudade_auth";
pub const CSRF_COOKIE_NAME: &str = "saudade_csrf";
pub const CSRF_HEADER_NAME: &str = "x-csrf-token";

/// Extract a named cookie value from the `Cookie` request header.
pub fn extract_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in raw.split(';') {
        let trimmed = pair.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == name {
                let val = v.trim();
                if !val.is_empty() {
                    return Some(val);
                }
            }
    }
    None
}

/// Extract the bearer token from `Authorization` header (preferred) or `saudade_auth` HttpOnly cookie.
///
/// If an `Authorization` header is present (even empty), we intentionally do NOT fall back to the
/// session cookie so `csrf_guard` and `delegation::boundary` see the exact same auth source.
pub fn extract_token(headers: &HeaderMap) -> Option<&str> {
    if let Some(raw) = headers.get(header::AUTHORIZATION) {
        let value = raw.to_str().ok()?;
        let token = value.strip_prefix("Bearer ").unwrap_or(value).trim();
        return (!token.is_empty()).then_some(token);
    }
    extract_cookie(headers, AUTH_COOKIE_NAME)
}

/// Build an unsigned, non-secret session marker (`cookie.<base64url_payload>.session`)
/// for browser UI state. Contains only the public payload segment (`sub`, `role`, `exp`)
/// with no header or HMAC signature, so `verify_token()` rejects it if stolen or replayed.
/// The real signed JWT lives exclusively in the `HttpOnly` `saudade_auth` cookie.
pub fn build_session_marker(jwt: &str) -> String {
    let payload = jwt.split('.').nth(1).unwrap_or("");
    format!("cookie.{payload}.session")
}

/// Build `(auth_cookie, csrf_cookie)` `Set-Cookie` header values for browser sessions.
pub fn build_auth_cookies(token: &str, secure: bool) -> (String, String) {
    let secure_flag = if secure { "; Secure" } else { "" };
    let csrf = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let auth_cookie = format!(
        "{AUTH_COOKIE_NAME}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age=604800{secure_flag}"
    );
    let csrf_cookie =
        format!("{CSRF_COOKIE_NAME}={csrf}; SameSite=Lax; Path=/; Max-Age=604800{secure_flag}");
    (auth_cookie, csrf_cookie)
}

/// Build `Set-Cookie` header values that immediately expire the session and CSRF cookies.
pub fn build_clear_auth_cookies(secure: bool) -> (String, String) {
    let secure_flag = if secure { "; Secure" } else { "" };
    let auth_cookie =
        format!("{AUTH_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{secure_flag}");
    let csrf_cookie = format!("{CSRF_COOKIE_NAME}=; SameSite=Lax; Path=/; Max-Age=0{secure_flag}");
    (auth_cookie, csrf_cookie)
}

/// Constant-time double-submit CSRF verification for cookie-authenticated mutations.
pub fn verify_cookie_csrf(headers: &HeaderMap) -> bool {
    let Some(cookie_val) = extract_cookie(headers, CSRF_COOKIE_NAME) else {
        return false;
    };
    let Some(header_val) = headers
        .get(CSRF_HEADER_NAME)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    else {
        return false;
    };
    aws_lc_rs::constant_time::verify_slices_are_equal(cookie_val.as_bytes(), header_val.as_bytes())
        .is_ok()
}

/// Parse a validated login token for transaction services that recheck the locked actor row.
/// This does not replace the subsequent database token-generation and role checks.
pub fn claims_from_headers(headers: &HeaderMap) -> Option<Claims> {
    let token = extract_token(headers)?;
    verify_token(token)
}

pub fn create_token(user_id: i32, role: &str, token_version: i32) -> String {
    let secret = env::var("JWT_SECRET").expect("JWT_SECRET must be set in environment");
    let expiration = chrono::Utc::now()
        .checked_add_signed(chrono::Duration::days(7))
        .expect("valid timestamp")
        .timestamp() as usize;

    let claims = Claims {
        sub: user_id,
        exp: expiration,
        role: role.to_string(),
        // 登录令牌始终绑定当前账号代次。
        ver: Some(token_version),
        aud: Some("blog-session".into()),
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_ref()),
    )
    .unwrap()
}

#[derive(Debug, Serialize)]
struct AssertionClaims {
    sub: i32,
    aud: String,
    exp: usize,
    iat: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    delegation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    background_delegation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkpoint: Option<CheckpointGrant>,
}

#[derive(Debug, Serialize)]
struct CheckpointGrant {
    conversation_id: i32,
    operation: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    turn_id: Option<String>,
}

/// Issued only for an owned target persisted in the transactional cleanup outbox.
pub(crate) fn create_checkpoint_assertion(
    user_id: i32,
    conversation_id: i32,
    turn_id: &str,
) -> String {
    if user_id <= 0 || conversation_id <= 0 {
        return String::new();
    }
    let checkpoint = CheckpointGrant {
        conversation_id,
        operation: if turn_id.is_empty() {
            "delete_conversation"
        } else {
            "drop_turn"
        },
        turn_id: (!turn_id.is_empty()).then(|| turn_id.to_owned()),
    };
    sign_assertion(user_id, None, String::new(), None, Some(checkpoint))
}

pub fn create_agent_assertion(user_id: i32, role: Option<&str>) -> String {
    sign_assertion(user_id, role, String::new(), None, None)
}

pub async fn create_chat_assertion(
    db: &DatabaseConnection,
    user_id: i32,
    role: Option<&str>,
    expected_version: i32,
) -> String {
    let Some(actor) = crate::entity::user::Entity::find_by_id(user_id)
        .one(db)
        .await
        .ok()
        .flatten()
        .filter(|u| !crate::authz::is_frozen(u.status) && u.token_version == expected_version)
    else {
        return String::new();
    };
    create_tool_assertion(
        user_id,
        role.map(|_| actor.role.as_str()),
        actor.token_version,
    )
}

/// Only call after validating a real browser session against the current actor row.
/// Delegated credentials cannot reach chat/task proxy routes to renew themselves.
pub(crate) fn create_tool_assertion(user_id: i32, role: Option<&str>, version: i32) -> String {
    let now = chrono::Utc::now().timestamp() as usize;
    let Some(token) = delegation::issue(
        user_id,
        role.unwrap_or("user"),
        version,
        delegation::Scope::Tools,
        now,
    ) else {
        return String::new();
    };
    let background = role
        .filter(|role| crate::authz::can_access_console(role))
        .and_then(|role| {
            delegation::issue(user_id, role, version, delegation::Scope::Background, now)
        });
    sign_assertion(user_id, role, token, background, None)
}

fn sign_assertion(
    user_id: i32,
    role: Option<&str>,
    delegation: String,
    background_delegation: Option<String>,
    checkpoint: Option<CheckpointGrant>,
) -> String {
    let Some(secret) = env::var("AGENT_ASSERTION_SECRET")
        .ok()
        .filter(|s| s.len() >= 32)
    else {
        return String::new();
    };
    let now = chrono::Utc::now().timestamp() as usize;
    let claims = AssertionClaims {
        sub: user_id,
        aud: if checkpoint.is_some() {
            "agent-checkpoint"
        } else {
            "agent"
        }
        .to_string(),
        exp: now + 60,
        iat: now,
        role: role.map(str::to_string),
        delegation,
        background_delegation,
        checkpoint,
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .expect("assertion signing failed")
}

pub fn verify_token(token: &str) -> Option<Claims> {
    let secret = env::var("JWT_SECRET").ok()?;
    let mut validation = Validation::default();
    validation.set_audience(&["blog-session"]);
    // Existing seven-day sessions have ver but no aud; they expire naturally.
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_ref()),
        &validation,
    )
    .map(|data| data.claims)
    .ok()
    .filter(|claims| claims.sub > 0 && claims.ver.is_some())
    .or_else(|| delegation::verify(token).map(|grant| grant.claims()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthError {
    /// 没令牌 / 令牌无效或已过期 / 账号已不存在 / 数据库不可用
    Missing,
    /// 账号被冻结
    Frozen,
    /// 令牌已被收回（改密码、管理员重置、紧急收回）
    Revoked,
}

impl AuthError {
    /// 直接回给前端的 message。**话术只在这里写一份**——同一个原因在十几个接口上
    /// 应该长得一样，各 handler 各编一句就会漂移。
    pub fn message(self) -> &'static str {
        match self {
            AuthError::Missing => "未登录",
            AuthError::Frozen => "账号已被冻结，请联系管理员",
            AuthError::Revoked => "登录状态已失效，请重新登录",
        }
    }
}

pub async fn auth_uid(db: &DatabaseConnection, headers: &HeaderMap) -> Result<i32, AuthError> {
    let claims = extract_token(headers)
        .and_then(verify_token)
        .ok_or(AuthError::Missing)?;
    // 查不到人（token 有效但账号已删）与查库失败都按 `Missing` 处理：
    // 前者是真实情况，后者**必须失败关闭**——数据库不可用时不放行任何身份。
    let user = crate::entity::user::Entity::find_by_id(claims.sub)
        .one(db)
        .await
        .ok()
        .flatten()
        .ok_or(AuthError::Missing)?;
    crate::authz::check_token(user.status, user.token_version, claims.ver).map_err(|denial| {
        match denial {
            crate::authz::TokenDenial::Frozen => AuthError::Frozen,
            crate::authz::TokenDenial::Revoked => AuthError::Revoked,
        }
    })?;
    Ok(claims.sub)
}

#[cfg(test)]
mod cookie_csrf_tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn extract_token_prefers_authorization_and_falls_back_to_httponly_cookie() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("foo=1; saudade_auth=cookie.jwt.tok; saudade_csrf=abc"),
        );
        assert_eq!(extract_token(&h), Some("cookie.jwt.tok"));

        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer header.jwt.tok"),
        );
        assert_eq!(extract_token(&h), Some("header.jwt.tok"));
    }

    #[test]
    fn build_auth_cookies_sets_httponly_samesite_and_secure_flags() {
        let (auth, csrf) = build_auth_cookies("tok123", true);
        assert!(auth.contains("saudade_auth=tok123"));
        assert!(auth.contains("HttpOnly"));
        assert!(auth.contains("SameSite=Lax"));
        assert!(auth.contains("Secure"));
        assert!(csrf.contains("saudade_csrf="));
        assert!(!csrf.contains("HttpOnly"));
        assert!(csrf.contains("SameSite=Lax"));
        assert!(csrf.contains("Secure"));
    }

    #[test]
    fn verify_cookie_csrf_enforces_matching_double_submit_token() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("saudade_csrf=secret_nonce_123"),
        );
        assert!(!verify_cookie_csrf(&h));

        h.insert(CSRF_HEADER_NAME, HeaderValue::from_static("wrong_nonce"));
        assert!(!verify_cookie_csrf(&h));

        h.insert(
            CSRF_HEADER_NAME,
            HeaderValue::from_static("secret_nonce_123"),
        );
        assert!(verify_cookie_csrf(&h));
    }

    #[test]
    fn session_marker_strips_signature_and_cannot_authenticate() {
        // SAFETY: unit test sets deterministic secret before signing
        unsafe {
            env::set_var("JWT_SECRET", "test-session-marker-secret-32-bytes!");
        }
        let jwt = create_token(42, "admin", 3);
        let marker = build_session_marker(&jwt);
        assert!(marker.starts_with("cookie."));
        assert!(marker.ends_with(".session"));
        assert_ne!(marker, jwt);
        let sig = jwt.split('.').nth(2).unwrap();
        assert!(!marker.contains(sig));
        assert!(verify_token(&jwt).is_some());
        assert!(verify_token(&marker).is_none());
    }
}
