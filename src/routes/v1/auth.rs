//! Shared actor authentication and local-clock helpers for `/api/v1/*`.

use axum::{
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono::{FixedOffset, NaiveDateTime, Utc};
use sea_orm::{DatabaseConnection, EntityTrait};

use crate::{auth_jwt, authz, entity::user};

use super::envelope;

#[derive(Debug, Clone)]
pub struct Actor {
    pub id: i32,
    pub role: String,
    pub token_version: i32,
    pub chat_quota_used: i32,
}

/// Return current `+08:00` local wall-clock time matching all database timestamp columns.
pub fn now_local() -> NaiveDateTime {
    let offset = FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset");
    Utc::now().with_timezone(&offset).naive_local()
}

pub async fn require_user(
    db: &DatabaseConnection,
    headers: &HeaderMap,
) -> Result<Actor, Box<Response>> {
    let uid = match auth_jwt::auth_uid(db, headers).await {
        Ok(id) => id,
        Err(auth_jwt::AuthError::Missing) => {
            return Err(Box::new(envelope::err(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                auth_jwt::AuthError::Missing.message(),
            )));
        }
        Err(err @ (auth_jwt::AuthError::Frozen | auth_jwt::AuthError::Revoked)) => {
            return Err(Box::new(envelope::err(
                StatusCode::FORBIDDEN,
                "account_restricted",
                err.message(),
            )));
        }
    };

    let Some(row) = user::Entity::find_by_id(uid)
        .one(db)
        .await
        .map_err(|e| Box::new(envelope::db_err("load_actor", &e)))?
    else {
        return Err(Box::new(envelope::err(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "未登录",
        )));
    };

    if !authz::is_known_role(&row.role) {
        return Err(Box::new(envelope::err(
            StatusCode::FORBIDDEN,
            "unknown_role",
            "当前账号角色不受支持",
        )));
    }

    Ok(Actor {
        id: row.id,
        role: row.role,
        token_version: row.token_version,
        chat_quota_used: row.chat_quota_used,
    })
}

pub async fn require_admin(
    db: &DatabaseConnection,
    headers: &HeaderMap,
) -> Result<Actor, Box<Response>> {
    let actor = require_user(db, headers).await?;
    if !authz::can_access_console(&actor.role) {
        return Err(Box::new(envelope::err(
            StatusCode::FORBIDDEN,
            "admin_required",
            "该操作仅限管理员执行",
        )));
    }
    Ok(actor)
}
