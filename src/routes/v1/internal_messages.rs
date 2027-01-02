//! Generic internal message & sensitive notification delivery endpoint (`POST /api/v1/internal/messages`).
//!
//! Allows trusted internal/out-of-process fulfillment services to deliver private inbox
//! messages and/or sensitive notifications (up to 4000 chars, title-only to Agent) idempotently.

use axum::{
    body::Bytes,
    extract::{OriginalUri, State},
    http::{HeaderMap, Method, StatusCode},
    response::Response,
};
use sea_orm::{ActiveModelTrait, EntityTrait, Set, TransactionTrait};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::{
    entity::{user, user_message},
    routes::{notice, AppState},
};

use super::{
    auth::now_local,
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
    rag_webhook,
};

const TITLE_MAX: usize = 60;
const CONTENT_MAX: usize = 4000;
const LINK_MAX: usize = 200;

#[derive(Deserialize, Serialize)]
pub struct InternalMessageBody {
    pub from_user_id: i32,
    pub to_user_id: i32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub content: String,
    /// Whether to write a `user_message` row (defaults to `true` for backwards compatibility).
    #[serde(default)]
    pub deliver_message: Option<bool>,
    #[serde(default)]
    pub notify: Option<bool>,
    #[serde(default)]
    pub notify_title: Option<String>,
    #[serde(default)]
    pub notify_content: Option<String>,
    #[serde(default)]
    pub notify_link: Option<String>,
    /// Mark delivered message/notification as sensitive (title-only to Agent `/api/v1/me/inbox`,
    /// full content in Web UI). Defaults to `true` for internal deliveries.
    #[serde(default)]
    pub sensitive: Option<bool>,
    /// Optional separate confidentiality flag for the notification (defaults to `sensitive`).
    #[serde(default)]
    pub notify_sensitive: Option<bool>,
}

#[derive(Serialize)]
pub struct InternalMessageReceipt {
    pub id: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_id: Option<i32>,
    pub from_user_id: i32,
    pub to_user_id: i32,
    pub title: String,
    pub is_sensitive: bool,
    pub notify_sensitive: bool,
    pub created_at: String,
}

#[derive(Debug, PartialEq, Eq)]
struct ValidatedDelivery {
    deliver_message: bool,
    title: String,
    content: String,
    is_sensitive: bool,
    notify: bool,
    notify_sensitive: bool,
    notify_title: String,
    notify_content: Option<String>,
    notify_link: Option<String>,
}

fn validate_body(
    body: &InternalMessageBody,
) -> Result<ValidatedDelivery, (&'static str, &'static str)> {
    if body.from_user_id <= 0 || body.to_user_id <= 0 {
        return Err(("invalid_user_id", "发件人与收件人用户编号必须为正整数"));
    }
    let deliver_message = body.deliver_message.unwrap_or(true);
    let notify = body.notify.unwrap_or(false);
    if !deliver_message && !notify {
        return Err(("empty_delivery", "至少需要启用站内信或通知投递之一"));
    }

    let title = body.title.trim();
    let content = body.content.trim();
    if deliver_message {
        if title.is_empty() || title.chars().count() > TITLE_MAX || title.contains('\0') {
            return Err(("invalid_title", "站内信标题须为 1 至 60 字"));
        }
        if content.is_empty() || content.chars().count() > CONTENT_MAX || content.contains('\0') {
            return Err(("invalid_content", "站内信正文须为 1 至 4000 字"));
        }
    }

    let notify_title = body
        .notify_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(title);
    if notify
        && (notify_title.is_empty()
            || notify_title.chars().count() > notice::TITLE_MAX
            || notify_title.contains('\0'))
    {
        return Err(("invalid_notify_title", "通知标题须为 1 至 128 字"));
    }

    let notify_content = match body
        .notify_content
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(text) => {
            if text.chars().count() > notice::SENSITIVE_CONTENT_MAX || text.contains('\0') {
                return Err(("invalid_notify_content", "通知正文须在 4000 字以内"));
            }
            Some(text.to_owned())
        }
        None => None,
    };

    let notify_link = match body
        .notify_link
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(link) => {
            if !link.starts_with('/')
                || link.starts_with("//")
                || link.chars().count() > LINK_MAX
                || link.contains('\0')
            {
                return Err(("invalid_notify_link", "通知跳转链接须为合法站内相对路径"));
            }
            Some(link.to_owned())
        }
        None => None,
    };

    let is_sensitive = body.sensitive.unwrap_or(true);
    let notify_sensitive = body.notify_sensitive.unwrap_or(is_sensitive);

    Ok(ValidatedDelivery {
        deliver_message,
        title: if deliver_message {
            title.to_owned()
        } else {
            notify_title.to_owned()
        },
        content: content.to_owned(),
        is_sensitive,
        notify,
        notify_sensitive,
        notify_title: notify_title.to_owned(),
        notify_content,
        notify_link,
    })
}

/// `POST /api/v1/internal/messages`
pub async fn create_internal_message(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    body_bytes: Bytes,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/api/v1/internal/messages");
    if !rag_webhook::verify_internal_message_signature(
        &headers,
        &Method::POST,
        path_and_query,
        &body_bytes,
    ) {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部投递凭据无效");
    }
    let body: InternalMessageBody = match serde_json::from_slice(&body_bytes) {
        Ok(parsed) => parsed,
        Err(_) => {
            return envelope::err(StatusCode::BAD_REQUEST, "invalid_payload", "请求体格式无效");
        }
    };

    let key = match parse_key(&headers) {
        Ok(Some(k)) => k,
        Ok(None) => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "missing_idempotency_key",
                "内部投递接口必须提供 Idempotency-Key 请求头",
            );
        }
        Err(resp) => return *resp,
    };

    let validated = match validate_body(&body) {
        Ok(v) => v,
        Err((code, msg)) => return envelope::err(StatusCode::BAD_REQUEST, code, msg),
    };

    let ctx = IdempotencyContext {
        actor_id: body.from_user_id,
        method: "POST",
        path: "/api/v1/internal/messages".to_owned(),
        key,
        request_hash: hash_payload(&body),
    };

    let from_user_id = body.from_user_id;
    let to_user_id = body.to_user_id;
    let state_op = Arc::clone(&state);

    run_idempotent(&state.db, Some(ctx), || async move {
        let db = &state_op.db;
        let sender_exists = user::Entity::find_by_id(from_user_id)
            .one(db)
            .await
            .map_err(|e| envelope::db_err("internal_msg_check_sender", &e))?
            .is_some();
        if !sender_exists {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "sender_not_found",
                "发件人账号不存在",
            ));
        }

        let recipient_exists = user::Entity::find_by_id(to_user_id)
            .one(db)
            .await
            .map_err(|e| envelope::db_err("internal_msg_check_recipient", &e))?
            .is_some();
        if !recipient_exists {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "recipient_not_found",
                "收件人账号不存在",
            ));
        }

        let now = now_local();
        let txn = db
            .begin()
            .await
            .map_err(|e| envelope::db_err("internal_msg_begin_tx", &e))?;

        let message_id = if validated.deliver_message {
            let inserted = user_message::ActiveModel {
                from_user_id: Set(from_user_id),
                to_user_id: Set(to_user_id),
                title: Set(Some(validated.title.clone())),
                content: Set(validated.content),
                is_read: Set(false),
                is_sensitive: Set(validated.is_sensitive),
                created_at: Set(now),
                ..Default::default()
            }
            .insert(&txn)
            .await
            .map_err(|e| envelope::db_err("internal_msg_insert", &e))?;
            Some(inserted.id)
        } else {
            None
        };

        let notification_id = if validated.notify {
            let nid = notice::push_notice_sensitive_checked(
                &txn,
                to_user_id,
                &validated.notify_title,
                validated.notify_content,
                validated.notify_link,
                validated.notify_sensitive,
            )
            .await
            .map_err(|err| {
                tracing::error!(
                    ?message_id,
                    to_user_id,
                    error = %err,
                    "internal message notification push failed; rolling back transaction"
                );
                envelope::err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "notification_delivery_failed",
                    "内部消息与通知写入失败",
                )
            })?;
            Some(nid)
        } else {
            None
        };

        txn.commit()
            .await
            .map_err(|e| envelope::db_err("internal_msg_commit_tx", &e))?;

        Ok((
            StatusCode::CREATED,
            InternalMessageReceipt {
                id: message_id.or(notification_id).unwrap_or(0),
                message_id,
                notification_id,
                from_user_id,
                to_user_id,
                title: validated.title,
                is_sensitive: validated.is_sensitive,
                notify_sensitive: validated.notify_sensitive,
                created_at: now.format("%Y-%m-%dT%H:%M:%S").to_string(),
            },
        ))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_body() -> InternalMessageBody {
        InternalMessageBody {
            from_user_id: 1,
            to_user_id: 2,
            title: "凭证已发放".to_owned(),
            content: "x".repeat(1200),
            deliver_message: None,
            notify: Some(true),
            notify_title: Some("新私密通知".to_owned()),
            notify_content: Some("请前往通知详情查收".to_owned()),
            notify_link: Some("/support".to_owned()),
            sensitive: None,
            notify_sensitive: None,
        }
    }

    #[test]
    fn accepts_4000_char_content_and_defaults_sensitive_true() {
        let mut body = sample_body();
        body.content = "测".repeat(4000);
        let v = validate_body(&body).expect("should pass");
        assert!(v.deliver_message);
        assert!(v.is_sensitive);
        assert!(v.notify);
        assert!(v.notify_sensitive);
        assert_eq!(v.notify_link.as_deref(), Some("/support"));
    }

    #[test]
    fn supports_notification_only_sensitive_delivery_up_to_4000_chars() {
        let body = InternalMessageBody {
            from_user_id: 1,
            to_user_id: 2,
            title: String::new(),
            content: String::new(),
            deliver_message: Some(false),
            notify: Some(true),
            notify_title: Some("私密凭证已发放".to_owned()),
            notify_content: Some("密".repeat(4000)),
            notify_link: None,
            sensitive: Some(true),
            notify_sensitive: None,
        };
        let v = validate_body(&body).expect("notification-only delivery should pass");
        assert!(!v.deliver_message);
        assert!(v.notify);
        assert!(v.notify_sensitive);
        assert_eq!(v.notify_link, None);
    }

    #[test]
    fn rejects_invalid_bounds_and_external_links() {
        let mut too_long = sample_body();
        too_long.content = "a".repeat(4001);
        assert_eq!(validate_body(&too_long).unwrap_err().0, "invalid_content");

        let mut bad_title = sample_body();
        bad_title.title = "t".repeat(61);
        assert_eq!(validate_body(&bad_title).unwrap_err().0, "invalid_title");

        let mut bad_link = sample_body();
        bad_link.notify_link = Some("https://evil.example/".to_owned());
        assert_eq!(
            validate_body(&bad_link).unwrap_err().0,
            "invalid_notify_link"
        );

        let mut bad_uid = sample_body();
        bad_uid.to_user_id = 0;
        assert_eq!(validate_body(&bad_uid).unwrap_err().0, "invalid_user_id");
    }

    #[test]
    fn allows_explicit_non_sensitive_flag() {
        let mut body = sample_body();
        body.sensitive = Some(false);
        let v = validate_body(&body).expect("should pass");
        assert!(!v.is_sensitive);
        assert!(!v.notify_sensitive);
    }
}
