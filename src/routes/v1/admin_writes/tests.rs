#![allow(unused_imports)]
use super::super::{auth::now_local, envelope, me::IdsBody};
use super::accounts::account_change_notice;
use super::*;
use crate::entity::user_notification;
use crate::{
    authz,
    entity::{
        announcement, category, dashboard_todo, note, note_comment, tag_one, tag_two, talk, user,
    },
    routes::{notice, AppState},
};
use axum::body::to_bytes;
use axum::http::header::{HeaderName, AUTHORIZATION};
use axum::http::HeaderValue;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use chrono::{Duration, NaiveDate};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, EntityTrait, IsolationLevel, QueryFilter, Set,
    TransactionTrait,
};
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, Statement};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

fn sample_user(role: &str) -> user::Model {
    user::Model {
        id: 42,
        username: "alice".to_owned(),
        nickname: "Alice".to_owned(),
        nickname_auto_renamed: 0,
        avatar: None,
        password: String::new(),
        role: role.to_owned(),
        status: authz::STATUS_ACTIVE,
        token_version: 0,
        chat_quota_used: 0,
        muted_until: None,
    }
}

#[test]
fn account_change_notice_covers_all_mutating_actions() {
    let u = sample_user("admin");
    for (act, expected_title) in [
        ("freeze", "账号已被冻结"),
        ("unfreeze", "账号已解冻"),
        ("mute", "账号已被禁言"),
        ("unmute", "账号已解除禁言"),
        ("set_role", "账号身份已变更"),
    ] {
        let (title, body) = account_change_notice(act, "user", &u)
            .expect("mutating account action should emit a user notice");
        assert_eq!(title, expected_title);
        assert!(!body.is_empty());
    }
    assert!(account_change_notice("notify", "user", &u).is_none());
}

fn test_state(db: sea_orm::DatabaseConnection) -> Arc<AppState> {
    Arc::new(AppState {
        db,
        rate_limiter: crate::rate_limiter::LoginRateLimiter::new(5, 60, 300),
        post_limiter: crate::risk::PostRateLimiter::default(),
        report_limiter: crate::rate_limiter::LoginRateLimiter::new(120, 60, 300),
    })
}

fn bearer_headers(uid: i32, role: &str, idem_key: Option<&str>) -> HeaderMap {
    let token = crate::auth_jwt::create_token(uid, role, 0);
    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    if let Some(key) = idem_key {
        headers.insert(
            HeaderName::from_static("idempotency-key"),
            HeaderValue::from_str(key).unwrap(),
        );
    }
    headers
}

async fn insert_test_user(db: &sea_orm::DatabaseConnection, role: &str) -> i32 {
    let name = format!("v1test_{}", uuid::Uuid::new_v4().simple());
    db.query_one(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO \"user\" (username, nickname, password, role, status, token_version) \
         VALUES ($1, $1, 'fixture', $2, 0, 0) RETURNING id",
        vec![name.into(), role.into()],
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "id")
    .unwrap()
}

async fn response_json(resp: Response) -> (StatusCode, Value) {
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, val)
}

#[tokio::test]
async fn postgres_v1_announcement_fanout_idempotency_and_delete_cleanup() {
    let Ok(url) = std::env::var("TEST_PG_URL") else {
        return;
    };
    let db = Database::connect(url).await.unwrap();
    let state = test_state(db);
    let admin_id = insert_test_user(&state.db, "admin").await;
    let member_id = insert_test_user(&state.db, "user").await;
    let idem_key = format!("idem-ann-{}", uuid::Uuid::new_v4().simple());
    let title = format!("v1_ann_{}", uuid::Uuid::new_v4().simple());

    // Non-admin caller must be rejected with 403.
    let (st_forbid, _) = response_json(
        create_announcement(
            State(Arc::clone(&state)),
            bearer_headers(member_id, "user", None),
            Json(AnnouncementBody {
                title: title.clone(),
                content: "forbidden".to_owned(),
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st_forbid, StatusCode::FORBIDDEN);

    // Admin creation writes announcement + fans out user_notification atomically.
    let (st1, body1) = response_json(
        create_announcement(
            State(Arc::clone(&state)),
            bearer_headers(admin_id, "admin", Some(&idem_key)),
            Json(AnnouncementBody {
                title: title.clone(),
                content: "全站测试公告正文".to_owned(),
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st1, StatusCode::CREATED, "body={body1}");
    let ann_id = body1["data"]["id"].as_i64().unwrap() as i32;

    // Idempotent replay with same key returns the same id without duplicating announcements.
    let (st2, body2) = response_json(
        create_announcement(
            State(Arc::clone(&state)),
            bearer_headers(admin_id, "admin", Some(&idem_key)),
            Json(AnnouncementBody {
                title: title.clone(),
                content: "全站测试公告正文".to_owned(),
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st2, StatusCode::CREATED);
    assert_eq!(body2["data"]["id"].as_i64().unwrap() as i32, ann_id);

    let copies = user_notification::Entity::find()
        .filter(user_notification::Column::AnnouncementId.eq(ann_id))
        .filter(user_notification::Column::Kind.eq("announcement"))
        .all(&state.db)
        .await
        .unwrap();
    assert!(copies.iter().any(|n| n.user_id == member_id && !n.is_read));

    // Deletion via v1 removes the announcement and cascades its notification copies.
    let (st_del, body_del) = response_json(
        delete_announcements(
            State(Arc::clone(&state)),
            bearer_headers(admin_id, "admin", None),
            Json(IdsBody { ids: vec![ann_id] }),
        )
        .await,
    )
    .await;
    assert_eq!(st_del, StatusCode::OK, "body={body_del}");
    assert_eq!(body_del["data"]["affected"].as_u64(), Some(1));
    let remaining = user_notification::Entity::find()
        .filter(user_notification::Column::AnnouncementId.eq(ann_id))
        .all(&state.db)
        .await
        .unwrap();
    assert!(remaining.is_empty());

    // Cleanup test accounts and idempotency record.
    let _ = state
        .db
        .execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "DELETE FROM api_idempotency_key WHERE actor_id = $1",
            vec![admin_id.into()],
        ))
        .await;
    let _ = user::Entity::delete_many()
        .filter(user::Column::Id.is_in(vec![admin_id, member_id]))
        .exec(&state.db)
        .await;
}

#[tokio::test]
async fn postgres_v1_moderation_and_account_actions_emit_user_notices() {
    let Ok(url) = std::env::var("TEST_PG_URL") else {
        return;
    };
    let db = Database::connect(url).await.unwrap();
    let state = test_state(db);
    let admin_id = insert_test_user(&state.db, "admin").await;
    let author_id = insert_test_user(&state.db, "user").await;

    let lantern_id: i32 = state
        .db
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO talk (title, content, cat, v, author, user_id, src, approved, created_at, updated_at) \
             VALUES ('', '测试河灯内容', '愿', 0, 'tester', $1, 'board', 0, localtimestamp, localtimestamp) RETURNING id",
            vec![author_id.into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "id")
        .unwrap();

    let (st_mod, body_mod) = response_json(
        moderation_actions(
            State(Arc::clone(&state)),
            bearer_headers(admin_id, "admin", None),
            Json(ModerationActionBody {
                resource: "guestbook".to_owned(),
                action: "approve".to_owned(),
                ids: vec![lantern_id],
                reason: None,
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st_mod, StatusCode::OK, "body={body_mod}");

    let (st_notify, body_notify) = response_json(
        account_action(
            State(Arc::clone(&state)),
            bearer_headers(admin_id, "admin", None),
            Path(author_id),
            Json(AccountActionBody {
                action: "notify".to_owned(),
                role: None,
                duration_hours: None,
                title: Some("站务测试".to_owned()),
                content: Some("请查收消息".to_owned()),
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st_notify, StatusCode::OK, "body={body_notify}");

    let (st_mute, body_mute) = response_json(
        account_action(
            State(Arc::clone(&state)),
            bearer_headers(admin_id, "admin", None),
            Path(author_id),
            Json(AccountActionBody {
                action: "mute".to_owned(),
                role: None,
                duration_hours: Some(12),
                title: None,
                content: None,
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st_mute, StatusCode::OK, "body={body_mute}");

    // Freeze sets STATUS_FROZEN (1) and blocks the target's JWT; unfreeze restores STATUS_ACTIVE (0).
    let (st_freeze, body_freeze) = response_json(
        account_action(
            State(Arc::clone(&state)),
            bearer_headers(admin_id, "admin", None),
            Path(author_id),
            Json(AccountActionBody {
                action: "freeze".to_owned(),
                role: None,
                duration_hours: None,
                title: None,
                content: None,
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st_freeze, StatusCode::OK, "body={body_freeze}");
    assert_eq!(
        body_freeze["data"]["status"].as_i64(),
        Some(i64::from(authz::STATUS_FROZEN))
    );
    let frozen_check =
        crate::routes::v1::auth::require_user(&state.db, &bearer_headers(author_id, "user", None))
            .await;
    assert!(frozen_check.is_err(), "frozen account JWT must be rejected");

    let (st_unfreeze, body_unfreeze) = response_json(
        account_action(
            State(Arc::clone(&state)),
            bearer_headers(admin_id, "admin", None),
            Path(author_id),
            Json(AccountActionBody {
                action: "unfreeze".to_owned(),
                role: None,
                duration_hours: None,
                title: None,
                content: None,
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st_unfreeze, StatusCode::OK, "body={body_unfreeze}");
    assert_eq!(
        body_unfreeze["data"]["status"].as_i64(),
        Some(i64::from(authz::STATUS_ACTIVE))
    );

    let notices = user_notification::Entity::find()
        .filter(user_notification::Column::UserId.eq(author_id))
        .filter(user_notification::Column::Kind.eq(notice::KIND_NOTICE))
        .all(&state.db)
        .await
        .unwrap();
    assert_eq!(
        notices.len(),
        5,
        "expected 5 KIND_NOTICE notifications for author_id"
    );
    assert!(notices
        .iter()
        .any(|n| n.link.as_deref() == Some(format!("/guestbook?lid={lantern_id}").as_str())));
    assert!(notices.iter().any(|n| n.title == "站务测试"));
    assert!(notices.iter().any(|n| n.title == "账号已被禁言"));
    assert!(notices.iter().any(|n| n.title == "账号已被冻结"));
    assert!(notices.iter().any(|n| n.title == "账号已解冻"));

    // Cleanup test records.
    let _ = talk::Entity::delete_by_id(lantern_id).exec(&state.db).await;
    let _ = user_notification::Entity::delete_many()
        .filter(user_notification::Column::UserId.eq(author_id))
        .exec(&state.db)
        .await;
    let _ = user::Entity::delete_many()
        .filter(user::Column::Id.is_in(vec![admin_id, author_id]))
        .exec(&state.db)
        .await;
}
