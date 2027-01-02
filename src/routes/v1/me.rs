//! Authenticated user personal endpoints (`/api/v1/me/*`).

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use sea_orm::{
    sea_query::{extension::postgres::PgExpr, Expr},
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::{
    entity::{note, quota_request, talk, user, user_favorite, user_message, user_notification},
    routes::{notes::public_condition, quota as quota_route, AppState},
};

use super::{
    auth::{now_local, require_user},
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
};

#[derive(Default, Deserialize)]
pub struct InboxQuery {
    pub kind: Option<String>,
    pub unread_only: Option<bool>,
    pub important_only: Option<bool>,
    pub notice_type: Option<String>,
    pub query: Option<String>,
    pub page: Option<u64>,
    pub limit: Option<u64>,
}

pub const SENSITIVE_NOTICE_MASK: &str =
    "[私密通知内容已隐藏（内容AI不可读），请登录个人中心「通知」查看]";

#[derive(Serialize)]
pub struct NotificationDto {
    pub id: i32,
    pub kind: String,
    pub title: String,
    pub content: Option<String>,
    pub link: Option<String>,
    pub is_read: bool,
    pub is_important: bool,
    pub is_sensitive: bool,
    pub created_at: String,
}

fn project_inbox_notification(n: user_notification::Model) -> NotificationDto {
    let content = if n.is_sensitive {
        Some(SENSITIVE_NOTICE_MASK.to_owned())
    } else {
        n.content
    };
    NotificationDto {
        id: n.id,
        kind: n.kind,
        title: n.title,
        content,
        link: n.link,
        is_read: n.is_read,
        is_important: n.is_important,
        is_sensitive: n.is_sensitive,
        created_at: n.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
    }
}

pub const SENSITIVE_MESSAGE_MASK: &str =
    "[私密信件内容已隐藏（内容AI不可读），请登录个人中心「站内信箱」查看]";

#[derive(Serialize)]
pub struct MessageDto {
    pub id: i32,
    pub from_user_id: i32,
    pub title: Option<String>,
    pub content: String,
    pub is_read: bool,
    pub is_important: bool,
    pub is_sensitive: bool,
    pub created_at: String,
}

fn project_inbox_message(m: user_message::Model) -> MessageDto {
    let content = if m.is_sensitive {
        SENSITIVE_MESSAGE_MASK.to_owned()
    } else {
        m.content
    };
    MessageDto {
        id: m.id,
        from_user_id: m.from_user_id,
        title: m.title,
        content,
        is_read: m.is_read,
        is_important: m.is_important,
        is_sensitive: m.is_sensitive,
        created_at: m.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
    }
}

#[derive(Serialize)]
pub struct InboxResponse {
    pub unread_notifications: i64,
    pub unread_messages: i64,
    pub page: u64,
    pub limit: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notifications_total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notifications_has_more: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub messages_total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub messages_has_more: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notifications: Option<Vec<NotificationDto>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<MessageDto>>,
}

fn escape_ilike(term: &str) -> String {
    format!(
        "%{}%",
        term.trim()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

/// `GET /api/v1/me/inbox`
pub async fn get_inbox(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<InboxQuery>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let kind = query.kind.as_deref().unwrap_or("overview");
    let unread_only = query.unread_only.unwrap_or(false);
    let important_only = query.important_only.unwrap_or(false);
    let page = query.page.unwrap_or(1).clamp(1, 1000);
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = (page - 1) * limit;
    let notice_type = query
        .notice_type
        .as_deref()
        .map(str::trim)
        .filter(|v| matches!(*v, "announcement" | "notice"));
    let search_pattern = query
        .query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 120)
        .map(escape_ilike);

    let unread_notif_fut = user_notification::Entity::find()
        .filter(user_notification::Column::UserId.eq(actor.id))
        .filter(user_notification::Column::DeletedAt.is_null())
        .filter(user_notification::Column::IsRead.eq(false))
        .count(&state.db);

    let unread_msg_fut = user_message::Entity::find()
        .filter(user_message::Column::ToUserId.eq(actor.id))
        .filter(user_message::Column::RecipientDeletedAt.is_null())
        .filter(user_message::Column::IsRead.eq(false))
        .count(&state.db);

    let notif_fut = async {
        if matches!(kind, "overview" | "notifications") {
            let mut q = user_notification::Entity::find()
                .filter(user_notification::Column::UserId.eq(actor.id))
                .filter(user_notification::Column::DeletedAt.is_null());
            if unread_only {
                q = q.filter(user_notification::Column::IsRead.eq(false));
            }
            if important_only {
                q = q.filter(user_notification::Column::IsImportant.eq(true));
            }
            if let Some(nt) = notice_type {
                q = q.filter(user_notification::Column::Kind.eq(nt));
            }
            if let Some(ref pat) = search_pattern {
                q = q.filter(
                    Condition::any()
                        .add(Expr::col(user_notification::Column::Title).ilike(pat))
                        .add(
                            Condition::all()
                                .add(user_notification::Column::IsSensitive.eq(false))
                                .add(Expr::col(user_notification::Column::Content).ilike(pat)),
                        ),
                );
            }
            let (total_res, rows_res) = tokio::join!(
                q.clone().count(&state.db),
                q.order_by_desc(user_notification::Column::CreatedAt)
                    .order_by_desc(user_notification::Column::Id)
                    .offset(offset)
                    .limit(limit)
                    .all(&state.db),
            );
            let total = total_res.map_err(|e| ("v1_me_notifications_count", e))? as i64;
            let rows = rows_res.map_err(|e| ("v1_me_notifications", e))?;
            let has_more = offset.saturating_add(limit) < total as u64;
            Ok((
                Some(rows.into_iter().map(project_inbox_notification).collect()),
                Some(total),
                Some(has_more),
            ))
        } else {
            Ok((None, None, None))
        }
    };

    let msg_fut = async {
        if matches!(kind, "overview" | "messages") {
            let mut q = user_message::Entity::find()
                .filter(user_message::Column::ToUserId.eq(actor.id))
                .filter(user_message::Column::RecipientDeletedAt.is_null());
            if unread_only {
                q = q.filter(user_message::Column::IsRead.eq(false));
            }
            if important_only {
                q = q.filter(user_message::Column::IsImportant.eq(true));
            }
            if let Some(ref pat) = search_pattern {
                q = q.filter(
                    Condition::any()
                        .add(Expr::col(user_message::Column::Title).ilike(pat))
                        .add(
                            Condition::all()
                                .add(user_message::Column::IsSensitive.eq(false))
                                .add(Expr::col(user_message::Column::Content).ilike(pat)),
                        ),
                );
            }
            let (total_res, rows_res) = tokio::join!(
                q.clone().count(&state.db),
                q.order_by_desc(user_message::Column::CreatedAt)
                    .order_by_desc(user_message::Column::Id)
                    .offset(offset)
                    .limit(limit)
                    .all(&state.db),
            );
            let total = total_res.map_err(|e| ("v1_me_messages_count", e))? as i64;
            let rows = rows_res.map_err(|e| ("v1_me_messages", e))?;
            let has_more = offset.saturating_add(limit) < total as u64;
            Ok((
                Some(rows.into_iter().map(project_inbox_message).collect()),
                Some(total),
                Some(has_more),
            ))
        } else {
            Ok((None, None, None))
        }
    };

    let (unread_notif_res, unread_msg_res, notif_res, msg_res) =
        tokio::join!(unread_notif_fut, unread_msg_fut, notif_fut, msg_fut);

    let unread_notifications = match unread_notif_res {
        Ok(c) => c as i64,
        Err(error) => return envelope::db_err("v1_me_unread_notifications", &error),
    };
    let unread_messages = match unread_msg_res {
        Ok(c) => c as i64,
        Err(error) => return envelope::db_err("v1_me_unread_messages", &error),
    };
    let (notifications, notifications_total, notifications_has_more) = match notif_res {
        Ok(v) => v,
        Err((tag, error)) => return envelope::db_err(tag, &error),
    };
    let (messages, messages_total, messages_has_more) = match msg_res {
        Ok(v) => v,
        Err((tag, error)) => return envelope::db_err(tag, &error),
    };

    envelope::ok(InboxResponse {
        unread_notifications,
        unread_messages,
        page,
        limit,
        notifications_total,
        notifications_has_more,
        messages_total,
        messages_has_more,
        notifications,
        messages,
    })
}

/// `GET /api/v1/me/notifications/{id}` (full single-item read; respects `is_sensitive`)
pub async fn get_notification_detail(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_id", "通知编号无效");
    }
    match user_notification::Entity::find_by_id(id)
        .filter(user_notification::Column::UserId.eq(actor.id))
        .filter(user_notification::Column::DeletedAt.is_null())
        .one(&state.db)
        .await
    {
        Ok(Some(row)) => envelope::ok(project_inbox_notification(row)),
        Ok(None) => envelope::err(StatusCode::NOT_FOUND, "not_found", "通知不存在或已删除"),
        Err(error) => envelope::db_err("v1_me_notification_detail", &error),
    }
}

/// `GET /api/v1/me/messages/{id}` (full single-item read; respects `is_sensitive`)
pub async fn get_message_detail(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_id", "信件编号无效");
    }
    let visible = Condition::any()
        .add(
            Condition::all()
                .add(user_message::Column::ToUserId.eq(actor.id))
                .add(user_message::Column::RecipientDeletedAt.is_null()),
        )
        .add(
            Condition::all()
                .add(user_message::Column::FromUserId.eq(actor.id))
                .add(user_message::Column::SenderDeletedAt.is_null()),
        );
    match user_message::Entity::find_by_id(id)
        .filter(visible)
        .one(&state.db)
        .await
    {
        Ok(Some(row)) => envelope::ok(project_inbox_message(row)),
        Ok(None) => envelope::err(StatusCode::NOT_FOUND, "not_found", "信件不存在或已删除"),
        Err(error) => envelope::db_err("v1_me_message_detail", &error),
    }
}

#[derive(Default, Deserialize)]
pub struct ActivityQuery {
    pub kind: Option<String>,
    pub q: Option<String>,
    pub page: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct FavoriteItem {
    pub article_id: i32,
    pub title: String,
    pub url: String,
    pub favorited_at: String,
}

#[derive(Serialize)]
pub struct MyGuestbookItem {
    pub id: i32,
    pub content: String,
    pub approved: i16,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct ActivityResponse {
    pub page: u64,
    pub limit: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorites: Option<Vec<FavoriteItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorites_total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guestbook: Option<Vec<MyGuestbookItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guestbook_total: Option<i64>,
}

/// `GET /api/v1/me/activity`
pub async fn get_activity(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<ActivityQuery>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let kind = query.kind.as_deref().unwrap_or("favorites");
    let page = query.page.unwrap_or(1).max(1);
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    let offset = (page - 1) * limit;
    let keyword = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (favorites, favorites_total) = if matches!(kind, "all" | "favorites") {
        let mut fav_base = user_favorite::Entity::find()
            .filter(user_favorite::Column::UserId.eq(actor.id));
        if let Some(kw) = keyword {
            let pat = escape_ilike(kw);
            let matched_notes = note::Entity::find()
                .select_only()
                .column(note::Column::Id)
                .filter(public_condition())
                .filter(Expr::col(note::Column::Title).ilike(&pat))
                .into_tuple::<i32>()
                .all(&state.db)
                .await
                .unwrap_or_default();
            if matched_notes.is_empty() {
                fav_base = fav_base.filter(user_favorite::Column::NoteId.eq(-1));
            } else {
                fav_base = fav_base.filter(user_favorite::Column::NoteId.is_in(matched_notes));
            }
        }
        let (tot_res, favs_res) = tokio::join!(
            fav_base.clone().count(&state.db),
            fav_base
                .order_by_desc(user_favorite::Column::CreatedAt)
                .offset(offset)
                .limit(limit)
                .all(&state.db),
        );
        let tot = match tot_res {
            Ok(c) => c as i64,
            Err(error) => return envelope::db_err("v1_me_favorites_count", &error),
        };
        let favs = match favs_res {
            Ok(rows) => rows,
            Err(error) => return envelope::db_err("v1_me_favorites", &error),
        };
        let note_ids: Vec<i32> = favs.iter().map(|f| f.note_id).collect();
        let notes: std::collections::HashMap<i32, String> = if note_ids.is_empty() {
            std::collections::HashMap::new()
        } else {
            match note::Entity::find()
                .select_only()
                .column(note::Column::Id)
                .column(note::Column::Title)
                .filter(note::Column::Id.is_in(note_ids))
                .filter(public_condition())
                .into_tuple::<(i32, String)>()
                .all(&state.db)
                .await
            {
                Ok(rows) => rows.into_iter().collect(),
                Err(error) => return envelope::db_err("v1_me_favorite_notes", &error),
            }
        };
        (
            Some(
                favs.into_iter()
                    .filter_map(|f| {
                        notes.get(&f.note_id).map(|title| FavoriteItem {
                            article_id: f.note_id,
                            title: title.clone(),
                            url: format!("/article/{}", f.note_id),
                            favorited_at: f.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                        })
                    })
                    .collect(),
            ),
            Some(tot),
        )
    } else {
        (None, None)
    };

    let (guestbook, guestbook_total) = if matches!(kind, "all" | "guestbook") {
        let mut gb_base = talk::Entity::find()
            .filter(talk::Column::UserId.eq(actor.id))
            .filter(talk::Column::Src.eq("board"));
        if let Some(kw) = keyword {
            let pat = escape_ilike(kw);
            gb_base = gb_base.filter(Expr::col(talk::Column::Content).ilike(&pat));
        }
        let (tot_res, rows_res) = tokio::join!(
            gb_base.clone().count(&state.db),
            gb_base
                .order_by_desc(talk::Column::CreatedAt)
                .offset(offset)
                .limit(limit)
                .all(&state.db),
        );
        let tot = match tot_res {
            Ok(c) => c as i64,
            Err(error) => return envelope::db_err("v1_me_guestbook_count", &error),
        };
        match rows_res {
            Ok(rows) => (
                Some(
                    rows.into_iter()
                        .map(|t| MyGuestbookItem {
                            id: t.id,
                            content: t.content,
                            approved: t.approved,
                            created_at: t.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                        })
                        .collect(),
                ),
                Some(tot),
            ),
            Err(error) => return envelope::db_err("v1_me_guestbook", &error),
        }
    } else {
        (None, None)
    };

    envelope::ok(ActivityResponse {
        page,
        limit,
        favorites,
        favorites_total,
        guestbook,
        guestbook_total,
    })
}

#[derive(Serialize)]
pub struct FavoriteMutation {
    pub owner_user_id: i32,
    pub article_id: i32,
    pub favorited: bool,
    pub changed: bool,
}

/// `POST /api/v1/me/favorites/{article_id}` (Tier 1)
pub async fn add_favorite(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(article_id): Path<i32>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if article_id <= 0 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_article_id",
            "文章编号无效",
        );
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: format!("/api/v1/me/favorites/{article_id}"),
        key: k,
        request_hash: hash_payload(&article_id),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let exists = note::Entity::find_by_id(article_id)
            .select_only()
            .column(note::Column::Id)
            .filter(public_condition())
            .into_tuple::<i32>()
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_fav_check_note", &e))?;
        if exists.is_none() {
            return Err(envelope::err(
                StatusCode::NOT_FOUND,
                "article_not_found",
                "公开文章不存在",
            ));
        }
        let already = user_favorite::Entity::find()
            .filter(user_favorite::Column::UserId.eq(actor.id))
            .filter(user_favorite::Column::NoteId.eq(article_id))
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_fav_check_existing", &e))?;
        let changed = already.is_none();
        if changed {
            user_favorite::ActiveModel {
                user_id: Set(actor.id),
                note_id: Set(article_id),
                created_at: Set(now_local()),
                ..Default::default()
            }
            .insert(db)
            .await
            .map_err(|e| envelope::db_err("v1_fav_insert", &e))?;
        }
        Ok((
            StatusCode::OK,
            FavoriteMutation {
                owner_user_id: actor.id,
                article_id,
                favorited: true,
                changed,
            },
        ))
    })
    .await
}

/// `DELETE /api/v1/me/favorites/{article_id}` (Tier 1)
pub async fn remove_favorite(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(article_id): Path<i32>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if article_id <= 0 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_article_id",
            "文章编号无效",
        );
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "DELETE",
        path: format!("/api/v1/me/favorites/{article_id}"),
        key: k,
        request_hash: hash_payload(&article_id),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let del = user_favorite::Entity::delete_many()
            .filter(user_favorite::Column::UserId.eq(actor.id))
            .filter(user_favorite::Column::NoteId.eq(article_id))
            .exec(db)
            .await
            .map_err(|e| envelope::db_err("v1_fav_delete", &e))?;
        Ok((
            StatusCode::OK,
            FavoriteMutation {
                owner_user_id: actor.id,
                article_id,
                favorited: false,
                changed: del.rows_affected > 0,
            },
        ))
    })
    .await
}

#[derive(Default, Deserialize, Serialize)]
pub struct IdsBody {
    #[serde(default)]
    pub ids: Vec<i32>,
}

#[derive(Default, Deserialize, Serialize)]
pub struct DeleteNotificationsBody {
    #[serde(default)]
    pub ids: Vec<i32>,
    #[serde(default)]
    pub skip_important: bool,
}

#[derive(Default, Deserialize, Serialize)]
pub struct DeleteMessagesBody {
    #[serde(default)]
    pub ids: Vec<i32>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub skip_important: bool,
}

#[derive(Default, Deserialize, Serialize)]
pub struct InboxStateBody {
    #[serde(default)]
    pub ids: Vec<i32>,
    #[serde(default)]
    pub is_read: Option<bool>,
    #[serde(default)]
    pub is_important: Option<bool>,
    #[serde(default)]
    pub folder: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
pub struct ReadMarkBody {
    #[serde(default)]
    pub ids: Vec<i32>,
    #[serde(default)]
    pub all: Option<bool>,
    #[serde(default)]
    pub announcement_id: Option<i32>,
}

#[derive(Debug, PartialEq, Eq)]
enum ReadScope {
    AllUnread,
    Selected(Vec<i32>),
    Announcement(i32),
}

impl ReadScope {
    fn as_str(&self) -> &'static str {
        match self {
            Self::AllUnread => "all_unread",
            Self::Selected(_) => "selected",
            Self::Announcement(_) => "announcement",
        }
    }
}

fn resolve_read_scope(body: &ReadMarkBody) -> Result<ReadScope, (&'static str, &'static str)> {
    if let Some(ann_id) = body.announcement_id {
        if ann_id <= 0 {
            return Err(("invalid_announcement_id", "公告编号必须是正整数"));
        }
        if body.all == Some(true) || !body.ids.is_empty() {
            return Err(("invalid_scope", "不能同时指定公告编号和其他范围"));
        }
        return Ok(ReadScope::Announcement(ann_id));
    }
    if body.all == Some(true) {
        if !body.ids.is_empty() {
            return Err(("invalid_scope", "不能同时指定全部已读和具体编号"));
        }
        return Ok(ReadScope::AllUnread);
    }
    if body.ids.is_empty() {
        if body.all == Some(false) {
            return Err(("empty_ids", "请指定要标记已读的编号"));
        }
        return Ok(ReadScope::AllUnread);
    }
    if body.ids.len() > 200 || body.ids.iter().any(|id| *id <= 0) {
        return Err(("invalid_ids", "请提供 1 至 200 个有效正整数编号"));
    }
    let mut ids = body.ids.clone();
    ids.sort_unstable();
    ids.dedup();
    Ok(ReadScope::Selected(ids))
}

fn validate_batch_ids(ids: &[i32], max_len: usize) -> Result<Vec<i32>, (&'static str, String)> {
    if ids.is_empty() {
        return Err(("empty_ids", "请提供要操作的记录编号".to_owned()));
    }
    if ids.len() > max_len || ids.iter().any(|id| *id <= 0) {
        return Err((
            "invalid_ids",
            format!("请提供 1 至 {max_len} 个有效正整数编号"),
        ));
    }
    let mut out = ids.to_vec();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

#[derive(Serialize)]
pub struct AffectedResult {
    pub affected: u64,
}

#[derive(Serialize)]
pub struct ReadMarkResult {
    pub affected: u64,
    pub unread_count: u64,
    pub scope: &'static str,
}

/// `POST /api/v1/me/notifications/read` (Tier 1)
pub async fn mark_notifications_read(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<ReadMarkBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let scope = match resolve_read_scope(&body) {
        Ok(s) => s,
        Err((code, msg)) => return envelope::err(StatusCode::BAD_REQUEST, code, msg),
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/me/notifications/read".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let txn = state_op
            .db
            .begin()
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_read_tx", &e))?;
        let mut update = user_notification::Entity::update_many()
            .col_expr(user_notification::Column::IsRead, Expr::value(true))
            .col_expr(
                user_notification::Column::ReadAt,
                Expr::value(Some(now_local())),
            )
            .filter(user_notification::Column::UserId.eq(actor.id))
            .filter(user_notification::Column::DeletedAt.is_null())
            .filter(user_notification::Column::IsRead.eq(false));
        let scope_label = scope.as_str();
        match scope {
            ReadScope::Selected(ids) => {
                update = update.filter(user_notification::Column::Id.is_in(ids));
            }
            ReadScope::Announcement(ann_id) => {
                update = update.filter(user_notification::Column::AnnouncementId.eq(ann_id));
            }
            ReadScope::AllUnread => {}
        }
        let res = update
            .exec(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_read", &e))?;
        let unread_count = user_notification::Entity::find()
            .filter(user_notification::Column::UserId.eq(actor.id))
            .filter(user_notification::Column::DeletedAt.is_null())
            .filter(user_notification::Column::IsRead.eq(false))
            .count(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_unread_count", &e))?;
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_read_commit", &e))?;
        Ok((
            StatusCode::OK,
            ReadMarkResult {
                affected: res.rows_affected,
                unread_count,
                scope: scope_label,
            },
        ))
    })
    .await
}

/// `POST /api/v1/me/messages/read` (Tier 1)
pub async fn mark_messages_read(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<ReadMarkBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let scope = match resolve_read_scope(&body) {
        Ok(ReadScope::Announcement(_)) => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_scope",
                "站内信不支持按公告编号标记",
            );
        }
        Ok(s) => s,
        Err((code, msg)) => return envelope::err(StatusCode::BAD_REQUEST, code, msg),
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/me/messages/read".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let txn = state_op
            .db
            .begin()
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_read_tx", &e))?;
        let mut update = user_message::Entity::update_many()
            .col_expr(user_message::Column::IsRead, Expr::value(true))
            .col_expr(user_message::Column::ReadAt, Expr::value(Some(now_local())))
            .filter(user_message::Column::ToUserId.eq(actor.id))
            .filter(user_message::Column::RecipientDeletedAt.is_null())
            .filter(user_message::Column::IsRead.eq(false));
        let scope_label = scope.as_str();
        if let ReadScope::Selected(ids) = scope {
            update = update.filter(user_message::Column::Id.is_in(ids));
        }
        let res = update
            .exec(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_read", &e))?;
        let unread_count = user_message::Entity::find()
            .filter(user_message::Column::ToUserId.eq(actor.id))
            .filter(user_message::Column::RecipientDeletedAt.is_null())
            .filter(user_message::Column::IsRead.eq(false))
            .count(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_unread_count", &e))?;
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_read_commit", &e))?;
        Ok((
            StatusCode::OK,
            ReadMarkResult {
                affected: res.rows_affected,
                unread_count,
                scope: scope_label,
            },
        ))
    })
    .await
}

#[derive(Serialize)]
pub struct InboxDeleteResult {
    pub affected: u64,
    pub skipped_important: u64,
    pub unread: crate::routes::profile::UnreadDto,
}

/// `POST /api/v1/me/notifications/state` (Tier 1: batch mark read/unread/important)
pub async fn update_notifications_state(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<InboxStateBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.is_read.is_none() && body.is_important.is_none() {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_mutation",
            "请至少指定 is_read 或 is_important 之一",
        );
    }
    let ids = match validate_batch_ids(&body.ids, 200) {
        Ok(v) => v,
        Err((code, msg)) => return envelope::err(StatusCode::BAD_REQUEST, code, msg),
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/me/notifications/state".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    let is_read = body.is_read;
    let is_important = body.is_important;
    run_idempotent(&state.db, ctx, || async move {
        let txn = state_op
            .db
            .begin()
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_state_tx", &e))?;
        let mut update = user_notification::Entity::update_many()
            .filter(user_notification::Column::UserId.eq(actor.id))
            .filter(user_notification::Column::DeletedAt.is_null())
            .filter(user_notification::Column::Id.is_in(ids));
        if let Some(read) = is_read {
            update = update.col_expr(user_notification::Column::IsRead, Expr::value(read));
            update = update.col_expr(
                user_notification::Column::ReadAt,
                Expr::value(if read { Some(now_local()) } else { None }),
            );
        }
        if let Some(imp) = is_important {
            update = update.col_expr(user_notification::Column::IsImportant, Expr::value(imp));
        }
        let res = update
            .exec(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_state", &e))?;
        let unread_count = user_notification::Entity::find()
            .filter(user_notification::Column::UserId.eq(actor.id))
            .filter(user_notification::Column::DeletedAt.is_null())
            .filter(user_notification::Column::IsRead.eq(false))
            .count(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_state_unread", &e))?;
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_state_commit", &e))?;
        Ok((
            StatusCode::OK,
            ReadMarkResult {
                affected: res.rows_affected,
                unread_count,
                scope: "selected",
            },
        ))
    })
    .await
}

/// `POST /api/v1/me/messages/state` (Tier 1: batch mark read/unread/important)
pub async fn update_messages_state(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<InboxStateBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if body.is_read.is_none() && body.is_important.is_none() {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "empty_mutation",
            "请至少指定 is_read 或 is_important 之一",
        );
    }
    let folder = match body.folder.as_deref().unwrap_or("inbox") {
        "inbox" => "inbox",
        "outbox" => "outbox",
        _ => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_folder",
                "信箱目录仅支持 inbox 或 outbox",
            );
        }
    };
    if folder == "outbox" && body.is_read.is_some() {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_folder_mutation",
            "发件箱信件不支持修改已读状态",
        );
    }
    let ids = match validate_batch_ids(&body.ids, 200) {
        Ok(v) => v,
        Err((code, msg)) => return envelope::err(StatusCode::BAD_REQUEST, code, msg),
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/me/messages/state".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    let is_read = body.is_read;
    let is_important = body.is_important;
    run_idempotent(&state.db, ctx, || async move {
        let txn = state_op
            .db
            .begin()
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_state_tx", &e))?;
        let mut update =
            user_message::Entity::update_many().filter(user_message::Column::Id.is_in(ids));
        if folder == "outbox" {
            update = update
                .filter(user_message::Column::FromUserId.eq(actor.id))
                .filter(user_message::Column::SenderDeletedAt.is_null());
        } else {
            update = update
                .filter(user_message::Column::ToUserId.eq(actor.id))
                .filter(user_message::Column::RecipientDeletedAt.is_null());
        }
        if let Some(read) = is_read {
            update = update.col_expr(user_message::Column::IsRead, Expr::value(read));
            update = update.col_expr(
                user_message::Column::ReadAt,
                Expr::value(if read { Some(now_local()) } else { None }),
            );
        }
        if let Some(imp) = is_important {
            update = update.col_expr(user_message::Column::IsImportant, Expr::value(imp));
        }
        let res = update
            .exec(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_state", &e))?;
        let unread_count = user_message::Entity::find()
            .filter(user_message::Column::ToUserId.eq(actor.id))
            .filter(user_message::Column::RecipientDeletedAt.is_null())
            .filter(user_message::Column::IsRead.eq(false))
            .count(&txn)
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_state_unread", &e))?;
        txn.commit()
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_state_commit", &e))?;
        Ok((
            StatusCode::OK,
            ReadMarkResult {
                affected: res.rows_affected,
                unread_count,
                scope: "selected",
            },
        ))
    })
    .await
}

/// `GET /api/v1/me/notifications/summary`
pub async fn get_unread_summary(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match crate::routes::profile::unread_counts(&state.db, actor.id).await {
        Ok(counts) => envelope::ok(counts),
        Err(error) => envelope::db_err("v1_me_unread_summary", &error),
    }
}

/// `DELETE /api/v1/me/notifications` (Tier 2)
pub async fn delete_notifications(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<DeleteNotificationsBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let ids = match validate_batch_ids(&body.ids, 100) {
        Ok(v) => v,
        Err((code, msg)) => return envelope::err(StatusCode::BAD_REQUEST, code, msg),
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "DELETE",
        path: "/api/v1/me/notifications".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    let skip_important = body.skip_important;
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let skipped_important = if skip_important {
            user_notification::Entity::find()
                .filter(user_notification::Column::UserId.eq(actor.id))
                .filter(user_notification::Column::DeletedAt.is_null())
                .filter(user_notification::Column::Id.is_in(ids.clone()))
                .filter(user_notification::Column::IsImportant.eq(true))
                .count(db)
                .await
                .map_err(|e| envelope::db_err("v1_me_notifications_delete_imp", &e))?
        } else {
            0
        };
        let mut update = user_notification::Entity::update_many()
            .col_expr(
                user_notification::Column::DeletedAt,
                Expr::value(Some(now_local())),
            )
            .filter(user_notification::Column::UserId.eq(actor.id))
            .filter(user_notification::Column::DeletedAt.is_null())
            .filter(user_notification::Column::Id.is_in(ids));
        if skip_important {
            update = update.filter(user_notification::Column::IsImportant.eq(false));
        }
        let res = update
            .exec(db)
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_delete", &e))?;
        let unread = crate::routes::profile::unread_counts(db, actor.id)
            .await
            .map_err(|e| envelope::db_err("v1_me_notifications_delete_unread", &e))?;
        Ok((
            StatusCode::OK,
            InboxDeleteResult {
                affected: res.rows_affected,
                skipped_important,
                unread,
            },
        ))
    })
    .await
}

/// `DELETE /api/v1/me/messages` (Tier 2: batch soft-delete caller's own inbox/outbox copies)
pub async fn delete_messages(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<DeleteMessagesBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let ids = match validate_batch_ids(&body.ids, 100) {
        Ok(v) => v,
        Err((code, msg)) => return envelope::err(StatusCode::BAD_REQUEST, code, msg),
    };
    let folder = match body.folder.as_deref().unwrap_or("inbox") {
        "inbox" => "inbox",
        "outbox" => "outbox",
        _ => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_folder",
                "信箱目录仅支持 inbox 或 outbox",
            );
        }
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "DELETE",
        path: "/api/v1/me/messages".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    let skip_important = body.skip_important;
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let skipped_important = if skip_important {
            let mut q = user_message::Entity::find()
                .filter(user_message::Column::Id.is_in(ids.clone()))
                .filter(user_message::Column::IsImportant.eq(true));
            q = if folder == "outbox" {
                q.filter(user_message::Column::FromUserId.eq(actor.id))
                    .filter(user_message::Column::SenderDeletedAt.is_null())
            } else {
                q.filter(user_message::Column::ToUserId.eq(actor.id))
                    .filter(user_message::Column::RecipientDeletedAt.is_null())
            };
            q.count(db)
                .await
                .map_err(|e| envelope::db_err("v1_me_messages_delete_imp", &e))?
        } else {
            0
        };
        let mut update = if folder == "outbox" {
            user_message::Entity::update_many()
                .col_expr(
                    user_message::Column::SenderDeletedAt,
                    Expr::value(Some(now_local())),
                )
                .filter(user_message::Column::FromUserId.eq(actor.id))
                .filter(user_message::Column::SenderDeletedAt.is_null())
                .filter(user_message::Column::Id.is_in(ids))
        } else {
            user_message::Entity::update_many()
                .col_expr(
                    user_message::Column::RecipientDeletedAt,
                    Expr::value(Some(now_local())),
                )
                .filter(user_message::Column::ToUserId.eq(actor.id))
                .filter(user_message::Column::RecipientDeletedAt.is_null())
                .filter(user_message::Column::Id.is_in(ids))
        };
        if skip_important {
            update = update.filter(user_message::Column::IsImportant.eq(false));
        }
        let res = update
            .exec(db)
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_delete", &e))?;
        let unread = crate::routes::profile::unread_counts(db, actor.id)
            .await
            .map_err(|e| envelope::db_err("v1_me_messages_delete_unread", &e))?;
        Ok((
            StatusCode::OK,
            InboxDeleteResult {
                affected: res.rows_affected,
                skipped_important,
                unread,
            },
        ))
    })
    .await
}

#[derive(Default, Deserialize, Serialize)]
pub struct DeleteMessageQuery {
    #[serde(default)]
    pub folder: Option<String>,
}

/// `DELETE /api/v1/me/messages/{id}` (soft-delete caller's own inbox/outbox copy)
pub async fn delete_message(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Query(query): Query<DeleteMessageQuery>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_id", "信件编号无效");
    }
    let folder = match query.folder.as_deref().unwrap_or("inbox") {
        "inbox" => "inbox",
        "outbox" => "outbox",
        _ => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_folder",
                "信箱目录仅支持 inbox 或 outbox",
            );
        }
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "DELETE",
        path: format!("/api/v1/me/messages/{id}"),
        key: k,
        request_hash: hash_payload(&(id, folder)),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let res = if folder == "outbox" {
            user_message::Entity::update_many()
                .col_expr(
                    user_message::Column::SenderDeletedAt,
                    Expr::value(Some(now_local())),
                )
                .filter(user_message::Column::FromUserId.eq(actor.id))
                .filter(user_message::Column::SenderDeletedAt.is_null())
                .filter(user_message::Column::Id.eq(id))
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_me_message_delete_outbox", &e))?
        } else {
            user_message::Entity::update_many()
                .col_expr(
                    user_message::Column::RecipientDeletedAt,
                    Expr::value(Some(now_local())),
                )
                .filter(user_message::Column::ToUserId.eq(actor.id))
                .filter(user_message::Column::RecipientDeletedAt.is_null())
                .filter(user_message::Column::Id.eq(id))
                .exec(db)
                .await
                .map_err(|e| envelope::db_err("v1_me_message_delete_inbox", &e))?
        };
        let unread = crate::routes::profile::unread_counts(db, actor.id)
            .await
            .map_err(|e| envelope::db_err("v1_me_message_delete_unread", &e))?;
        Ok((
            StatusCode::OK,
            InboxDeleteResult {
                affected: res.rows_affected,
                skipped_important: 0,
                unread,
            },
        ))
    })
    .await
}

#[derive(Serialize)]
pub struct PendingQuotaRequestDto {
    pub id: i32,
    pub reason: Option<String>,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct MyQuotaResponse {
    pub used: i32,
    pub limit: i32,
    pub remaining: i32,
    pub unlimited: bool,
    pub pending_request: Option<PendingQuotaRequestDto>,
}

/// `GET /api/v1/me/quota`
pub async fn get_quota(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let Some(row) = (match user::Entity::find_by_id(actor.id).one(&state.db).await {
        Ok(u) => u,
        Err(error) => return envelope::db_err("v1_me_quota_user", &error),
    }) else {
        return envelope::err(
            StatusCode::NOT_FOUND,
            "account_not_found",
            "账号不存在，请重新登录",
        );
    };
    let view = crate::quota::view(
        row.chat_quota_used,
        crate::quota::limit(),
        crate::quota::is_unlimited(Some(row.role.as_str())),
    );
    let pending = match quota_request::Entity::find()
        .filter(quota_request::Column::UserId.eq(actor.id))
        .filter(quota_request::Column::Status.eq(quota_route::STATUS_PENDING))
        .order_by_desc(quota_request::Column::Id)
        .one(&state.db)
        .await
    {
        Ok(p) => p,
        Err(error) => return envelope::db_err("v1_me_quota_pending", &error),
    };
    envelope::ok(MyQuotaResponse {
        used: view.used,
        limit: view.limit,
        remaining: view.remaining,
        unlimited: view.unlimited,
        pending_request: pending.map(|p| PendingQuotaRequestDto {
            id: p.id,
            reason: p.reason,
            created_at: p.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
        }),
    })
}

#[derive(Default, Deserialize, Serialize)]
pub struct ApplyQuotaBody {
    #[serde(default)]
    pub reason: Option<String>,
}

/// `POST /api/v1/me/quota/apply`
pub async fn apply_quota(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<ApplyQuotaBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if crate::quota::is_unlimited(Some(actor.role.as_str())) {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "quota_unlimited",
            "当前账号不限额，无需申请重置对话额度",
        );
    }
    let reason = body.reason.as_deref().unwrap_or("").trim().to_owned();
    if reason.chars().count() > quota_route::REASON_MAX {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "reason_too_long",
            format!("申请理由过长（最多 {} 字）", quota_route::REASON_MAX),
        );
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/me/quota/apply".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let db = &state_op.db;
        let existing = quota_request::Entity::find()
            .filter(quota_request::Column::UserId.eq(actor.id))
            .filter(quota_request::Column::Status.eq(quota_route::STATUS_PENDING))
            .one(db)
            .await
            .map_err(|e| envelope::db_err("v1_me_quota_check", &e))?;
        if existing.is_some() {
            return Err(envelope::err(
                StatusCode::CONFLICT,
                "quota_request_pending",
                "你已经有一份待处理的额度重置申请了",
            ));
        }
        let inserted = quota_request::ActiveModel {
            user_id: Set(actor.id),
            reason: Set(if reason.is_empty() {
                None
            } else {
                Some(reason)
            }),
            status: Set(quota_route::STATUS_PENDING),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("23505") || msg.contains("idx_quota_request_one_pending_per_user") {
                envelope::err(
                    StatusCode::CONFLICT,
                    "quota_request_pending",
                    "你已经有一份待处理的额度重置申请了",
                )
            } else {
                envelope::db_err("v1_me_quota_insert", &e)
            }
        })?;
        super::domain_events::record(
            db,
            super::domain_events::EV_QUOTA_REQUEST_CREATED,
            "quota_request",
            inserted.id,
            Some(actor.id),
            serde_json::json!({ "reason": inserted.reason }),
        )
        .await;
        Ok((
            StatusCode::CREATED,
            PendingQuotaRequestDto {
                id: inserted.id,
                reason: inserted.reason,
                created_at: inserted.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
            },
        ))
    })
    .await
}

/// `GET /api/v1/me/profile`
pub async fn get_profile(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match crate::routes::profile::load_profile_for(&state.db, actor.id).await {
        Ok(dto) => envelope::ok(dto),
        Err((status, code, msg)) => envelope::err(status, code, msg),
    }
}

/// `PATCH /api/v1/me/profile`
pub async fn update_profile(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<crate::routes::profile::UpdateProfileRequest>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match crate::routes::profile::update_nickname_for(&state.db, actor.id, &body.nickname).await {
        Ok(dto) => envelope::ok(dto),
        Err((status, code, msg)) => envelope::err(status, code, msg),
    }
}

/// `PUT /api/v1/me/password`
pub async fn change_password(
    State(state): State<Arc<AppState>>,
    peer: Option<axum::extract::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    headers: HeaderMap,
    Json(body): Json<crate::routes::profile::ChangePasswordRequest>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match crate::routes::profile::change_password_for(
        &state,
        peer.map(|axum::extract::Extension(axum::extract::ConnectInfo(addr))| addr),
        &headers,
        actor.id,
        body.old_password,
        body.new_password,
    )
    .await
    {
        Ok(mut dto) => {
            let secure = crate::routes::auth::is_secure_cookie_request(&headers);
            let (auth_cookie, csrf_cookie) =
                crate::auth_jwt::build_auth_cookies(&dto.token, secure);
            dto.token = crate::auth_jwt::build_session_marker(&dto.token);
            let mut resp = envelope::ok(dto);
            if let Ok(v) = axum::http::HeaderValue::from_str(&auth_cookie) {
                resp.headers_mut().append(axum::http::header::SET_COOKIE, v);
            }
            if let Ok(v) = axum::http::HeaderValue::from_str(&csrf_cookie) {
                resp.headers_mut().append(axum::http::header::SET_COOKIE, v);
            }
            resp
        }
        Err((status, code, msg)) => envelope::err(status, code, msg),
    }
}

/// `POST /api/v1/me/avatar`
pub async fn upload_avatar(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    multipart: axum::extract::Multipart,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match crate::routes::profile::save_uploaded_avatar(&state.db, actor.id, multipart).await {
        Ok(dto) => envelope::ok(dto),
        Err((status, code, msg)) => envelope::err(status, code, msg),
    }
}

/// `GET /api/v1/me/favorites`
pub async fn list_favorites(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    match crate::routes::profile::list_favorites_for(&state.db, actor.id).await {
        Ok(dtos) => envelope::ok(dtos),
        Err(error) => envelope::db_err("v1_me_favorites_list", &error),
    }
}

/// `GET /api/v1/me/favorites/{article_id}`
pub async fn get_favorite_state(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(article_id): Path<i32>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if article_id <= 0 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_article_id",
            "文章编号无效",
        );
    }
    match crate::routes::profile::favorite_state_for(&state.db, actor.id, article_id).await {
        Ok(value) => envelope::ok(value),
        Err(error) => envelope::db_err("v1_me_favorite_state", &error),
    }
}

/// `GET /api/v1/me/notifications`
pub async fn list_notifications(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    query: Query<crate::routes::profile::NotificationListQuery>,
) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::profile::list_notifications(State(state), headers, query).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "notifications_query_failed")
}

/// `GET /api/v1/me/notifications/announcement`
pub async fn pending_announcement(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::profile::pending_announcement(State(state), headers).await;
    envelope::from_legacy(
        resp,
        StatusCode::INTERNAL_SERVER_ERROR,
        "announcement_query_failed",
    )
}

/// `GET /api/v1/me/messages`
pub async fn list_messages(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    query: Query<crate::routes::profile::MailboxQuery>,
) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::profile::list_messages(State(state), headers, query).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "messages_query_failed")
}

/// `POST /api/v1/me/messages`
pub async fn send_message(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    payload: Json<crate::routes::profile::SendMessageRequest>,
) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::profile::send_message(State(state), headers, payload).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "send_message_failed")
}

/// `GET /api/v1/me/messages/drafts`
pub async fn list_drafts(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::profile::list_drafts(State(state), headers).await;
    envelope::from_legacy(
        resp,
        StatusCode::INTERNAL_SERVER_ERROR,
        "drafts_query_failed",
    )
}

/// `POST /api/v1/me/messages/drafts`
pub async fn save_draft(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    payload: Json<crate::routes::profile::SaveDraftRequest>,
) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::profile::save_draft(State(state), headers, payload).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "save_draft_failed")
}

/// `DELETE /api/v1/me/messages/drafts/{id}`
pub async fn delete_draft(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<i32>,
) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::profile::delete_draft(State(state), headers, path).await;
    envelope::from_legacy(
        resp,
        StatusCode::INTERNAL_SERVER_ERROR,
        "delete_draft_failed",
    )
}

/// `GET /api/v1/me/talks`
pub async fn list_my_talks(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::profile::list_my_talks(State(state), headers).await;
    envelope::from_legacy(
        resp,
        StatusCode::INTERNAL_SERVER_ERROR,
        "my_talks_query_failed",
    )
}

/// `GET /api/v1/me/board`
pub async fn list_my_boards(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::talks::list_my_boards(State(state), headers).await;
    envelope::from_legacy(
        resp,
        StatusCode::INTERNAL_SERVER_ERROR,
        "my_board_query_failed",
    )
}

/// `DELETE /api/v1/me/board/{id}`
pub async fn delete_my_board(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Path<i32>,
) -> Response {
    if let Err(resp) = require_user(&state.db, &headers).await {
        return *resp;
    }
    let resp = crate::routes::talks::delete_my_board(State(state), headers, path).await;
    envelope::from_legacy(resp, StatusCode::BAD_REQUEST, "my_board_delete_failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_message(is_sensitive: bool) -> user_message::Model {
        user_message::Model {
            id: 7,
            from_user_id: 1,
            to_user_id: 2,
            title: Some("重要接入凭证".to_owned()),
            content: "secret-credential-value".to_owned(),
            is_read: false,
            is_important: false,
            is_sensitive,
            read_at: None,
            sender_deleted_at: None,
            recipient_deleted_at: None,
            created_at: chrono::NaiveDate::from_ymd_opt(2026, 12, 20)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap(),
        }
    }

    #[test]
    fn sensitive_inbox_message_exposes_title_but_masks_content() {
        let dto = project_inbox_message(sample_message(true));
        assert!(dto.is_sensitive);
        assert_eq!(dto.title.as_deref(), Some("重要接入凭证"));
        assert_eq!(dto.content, SENSITIVE_MESSAGE_MASK);
        assert!(!dto.content.contains("secret-credential-value"));
    }

    #[test]
    fn regular_inbox_message_preserves_content() {
        let dto = project_inbox_message(sample_message(false));
        assert!(!dto.is_sensitive);
        assert_eq!(dto.content, "secret-credential-value");
    }

    #[test]
    fn sensitive_inbox_notification_exposes_title_but_masks_content() {
        let model = user_notification::Model {
            id: 9,
            user_id: 2,
            announcement_id: None,
            kind: "notice".to_owned(),
            title: "重要私密通知".to_owned(),
            content: Some("secret-notification-token".to_owned()),
            link: None,
            is_read: false,
            is_important: false,
            is_sensitive: true,
            read_at: None,
            deleted_at: None,
            created_at: chrono::NaiveDate::from_ymd_opt(2026, 12, 20)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap(),
        };
        let dto = project_inbox_notification(model);
        assert!(dto.is_sensitive);
        assert_eq!(dto.title, "重要私密通知");
        assert_eq!(dto.content.as_deref(), Some(SENSITIVE_NOTICE_MASK));
    }

    #[test]
    fn resolve_read_scope_handles_agent_compat_and_explicit_flags() {
        // Legacy/Agent callers omit `all` and send empty `ids` => mark all unread.
        assert_eq!(
            resolve_read_scope(&ReadMarkBody {
                ids: vec![],
                all: None,
                announcement_id: None,
            }),
            Ok(ReadScope::AllUnread)
        );
        // Explicit `all: true` with empty ids => mark all unread.
        assert_eq!(
            resolve_read_scope(&ReadMarkBody {
                ids: vec![],
                all: Some(true),
                announcement_id: None,
            }),
            Ok(ReadScope::AllUnread)
        );
        // Explicit `all: true` + non-empty ids => rejected as ambiguous.
        assert_eq!(
            resolve_read_scope(&ReadMarkBody {
                ids: vec![1],
                all: Some(true),
                announcement_id: None,
            })
            .unwrap_err()
            .0,
            "invalid_scope"
        );
        // Explicit `all: false` + empty ids => rejected so callers never mark all by accident.
        assert_eq!(
            resolve_read_scope(&ReadMarkBody {
                ids: vec![],
                all: Some(false),
                announcement_id: None,
            })
            .unwrap_err()
            .0,
            "empty_ids"
        );
        // Selected ids are sorted and deduplicated.
        assert_eq!(
            resolve_read_scope(&ReadMarkBody {
                ids: vec![5, 2, 5],
                all: Some(false),
                announcement_id: None,
            }),
            Ok(ReadScope::Selected(vec![2, 5]))
        );
        // Announcement id marks the matching announcement notification.
        assert_eq!(
            resolve_read_scope(&ReadMarkBody {
                ids: vec![],
                all: None,
                announcement_id: Some(12),
            }),
            Ok(ReadScope::Announcement(12))
        );
        // Non-positive id rejected.
        assert_eq!(
            resolve_read_scope(&ReadMarkBody {
                ids: vec![0, 2],
                all: None,
                announcement_id: None,
            })
            .unwrap_err()
            .0,
            "invalid_ids"
        );
    }
}
