//! Unified `/api/v1/{public,me,admin}/support/*` endpoints for chat-native support tickets & 5-star ratings.

use axum::{
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

use crate::{
    routes::{
        notice,
        support::{self, store, Change, Desk, Failure, Opening, Window},
        AppState,
    },
    utils::{image_ext_allowed, sniff_image_ext, upload_dir, ALLOWED_IMAGE_EXTS_TEXT},
};

use super::{
    auth::{require_admin, require_user},
    envelope,
    idempotency::{hash_payload, parse_key, run_idempotent, IdempotencyContext},
};

fn map_failure(err: Failure) -> Response {
    let code = match err.0 {
        StatusCode::BAD_REQUEST => "invalid_support_request",
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        StatusCode::NOT_FOUND => "support_case_not_found",
        StatusCode::CONFLICT => "support_case_conflict",
        StatusCode::TOO_MANY_REQUESTS => "rate_limited",
        _ => "support_unavailable",
    };
    envelope::err(err.0, code, err.1)
}

#[derive(Default, Deserialize)]
pub struct SupportListQuery {
    pub status: Option<String>,
    pub before: Option<i32>,
}

#[derive(Default, Deserialize)]
pub struct SupportDetailQuery {
    pub before: Option<i32>,
}

#[derive(Deserialize, Serialize)]
pub struct OpenSupportCaseBody {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    pub subject: String,
    pub body: String,
    #[serde(default)]
    pub resolved: Option<bool>,
    #[serde(default)]
    pub rating: Option<i16>,
    #[serde(default)]
    pub rating_comment: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct SupportActionBody {
    pub action: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub rating: Option<i16>,
    #[serde(default)]
    pub rating_comment: Option<String>,
}

const SUPPORT_ATTACHMENT_MAX_BYTES: usize = 3 * 1024 * 1024;
const SUPPORT_ATTACHMENT_URL_PREFIX: &str = "/api/protect/download/support-feedback/";

#[derive(Serialize)]
pub struct SupportAttachmentDto {
    pub url: String,
    pub size: usize,
    pub ext: String,
}

pub fn attachment_body_limit() -> DefaultBodyLimit {
    DefaultBodyLimit::max(4 * 1024 * 1024)
}

/// `POST /api/v1/me/support/attachments`
///
/// Authenticated screenshot upload for chat / 404 / support feedback tickets.
/// Validates image magic bytes, writes to `uploads/support-feedback/<uid>_<uuid>.<ext>`,
/// and never registers into the public blog gallery.
pub async fn upload_my_attachment(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let Ok(Some(field)) = multipart.next_field().await else {
        return envelope::err(StatusCode::BAD_REQUEST, "missing_file", "没有收到截图文件");
    };
    let data = match field.bytes().await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!("[support.attachment] read failed uid={}: {}", actor.id, e);
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_upload",
                "读取截图失败（可能超过 3MB 上限）",
            );
        }
    };
    if data.is_empty() {
        return envelope::err(StatusCode::BAD_REQUEST, "empty_file", "截图文件为空");
    }
    if data.len() > SUPPORT_ATTACHMENT_MAX_BYTES {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "file_too_large",
            "单张截图不能超过 3MB",
        );
    }
    let Some(ext) = sniff_image_ext(&data) else {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "unsupported_image",
            format!("只支持这些图片格式：{ALLOWED_IMAGE_EXTS_TEXT}"),
        );
    };
    if !image_ext_allowed(ext) {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "unsupported_image",
            format!("只支持这些图片格式：{ALLOWED_IMAGE_EXTS_TEXT}"),
        );
    }

    let dir = upload_dir().join("support-feedback");
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        tracing::error!("[support.attachment] mkdir failed uid={}: {}", actor.id, e);
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "storage_unavailable",
            "截图存储不可用，请稍后重试",
        );
    }
    let fname = format!("{}_{}.{}", actor.id, uuid::Uuid::new_v4().simple(), ext);
    let path = dir.join(&fname);
    let mut file = match tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .await
    {
        Ok(f) => f,
        Err(e) => {
            tracing::error!("[support.attachment] open failed uid={}: {}", actor.id, e);
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "storage_unavailable",
                "保存截图失败，请稍后重试",
            );
        }
    };
    if file.write_all(&data).await.is_err() || file.flush().await.is_err() {
        let _ = tokio::fs::remove_file(&path).await;
        return envelope::err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "storage_unavailable",
            "保存截图失败，请稍后重试",
        );
    }
    drop(file);

    envelope::created(SupportAttachmentDto {
        url: format!("{SUPPORT_ATTACHMENT_URL_PREFIX}{fname}"),
        size: data.len(),
        ext: ext.to_string(),
    })
}

/// `GET /api/v1/public/support/topics`
pub async fn public_topics() -> Response {
    envelope::ok(support::load_topics())
}

/// `GET /api/v1/me/support/cases`
pub async fn list_my_cases(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<SupportListQuery>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    list_cases_for(&state, actor.id, Desk::Customer, query).await
}

/// `GET /api/v1/admin/support/cases`
pub async fn list_admin_cases(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<SupportListQuery>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    list_cases_for(&state, actor.id, Desk::Staff, query).await
}

async fn list_cases_for(
    state: &AppState,
    uid: i32,
    desk: Desk,
    query: SupportListQuery,
) -> Response {
    let status = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_owned);
    if status
        .as_deref()
        .is_some_and(|v| !matches!(v, "waiting_staff" | "waiting_user" | "resolved"))
    {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_support_status",
            "工单状态仅支持 waiting_staff、waiting_user、resolved",
        );
    }
    match store::list(
        &state.db,
        uid,
        desk,
        Window {
            before: query.before,
            status,
        },
    )
    .await
    {
        Ok(page) => envelope::ok(page),
        Err(err) => map_failure(err),
    }
}

/// `GET /api/v1/me/support/cases/{id}`
pub async fn get_my_case(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Query(query): Query<SupportDetailQuery>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_case_id", "工单编号无效");
    }
    match store::detail(&state.db, actor.id, Desk::Customer, id, query.before).await {
        Ok(details) => envelope::ok(details),
        Err(err) => map_failure(err),
    }
}

/// `GET /api/v1/admin/support/cases/{id}`
pub async fn get_admin_case(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Query(query): Query<SupportDetailQuery>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_case_id", "工单编号无效");
    }
    match store::detail(&state.db, actor.id, Desk::Staff, id, query.before).await {
        Ok(details) => envelope::ok(details),
        Err(err) => map_failure(err),
    }
}

/// `POST /api/v1/me/support/cases`
pub async fn open_my_case(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<OpenSupportCaseBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/me/support/cases".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        let subject = support::bounded(&body.subject, 120, "主题须为 1 至 120 字")
            .map_err(map_failure)?;
        let content = support::bounded(&body.body, 4000, "问题描述须为 1 至 4000 字")
            .map_err(map_failure)?;
        let category =
            support::normalize_category(body.category.as_deref()).map_err(map_failure)?;
        let (rating, rating_comment) =
            support::normalize_rating(body.rating, body.rating_comment).map_err(map_failure)?;
        let request_id = uuid::Uuid::new_v4().to_string();

        if body.resolved.unwrap_or(false) || rating.is_some() {
            let case = store::open_resolved(
                &state_op.db,
                actor.id,
                category,
                subject,
                content,
                rating,
                rating_comment,
                request_id,
            )
            .await
            .map_err(map_failure)?;
            return Ok((StatusCode::CREATED, case));
        }

        let kind = body
            .kind
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("question");
        if !matches!(kind, "question" | "ticket") {
            return Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_support_kind",
                "工单类型仅支持 question 或 ticket",
            ));
        }
        let case = store::open(
            &state_op.db,
            actor.id,
            Opening {
                kind: kind.to_owned(),
                category,
                subject,
                body: content,
                request_id,
            },
        )
        .await
        .map_err(map_failure)?;
        super::domain_events::record(
            &state_op.db,
            super::domain_events::EV_SUPPORT_CASE_CREATED,
            "support_case",
            case.id,
            Some(actor.id),
            serde_json::json!({
                "kind": case.kind,
                "category": case.category,
                "subject": case.subject,
            }),
        )
        .await;
        Ok((StatusCode::CREATED, case))
    })
    .await
}

/// `POST /api/v1/me/support/cases/{id}/action`
pub async fn my_case_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(body): Json<SupportActionBody>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_case_id", "工单编号无效");
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: format!("/api/v1/me/support/cases/{id}/action"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        apply_case_action(&state_op, actor.id, Desk::Customer, id, body).await
    })
    .await
}

/// `POST /api/v1/admin/support/cases/{id}/action`
pub async fn admin_case_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(body): Json<SupportActionBody>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_case_id", "工单编号无效");
    }
    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: format!("/api/v1/admin/support/cases/{id}/action"),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        apply_case_action(&state_op, actor.id, Desk::Staff, id, body).await
    })
    .await
}

async fn apply_case_action(
    state: &AppState,
    uid: i32,
    desk: Desk,
    id: i32,
    body: SupportActionBody,
) -> Result<(StatusCode, store::Case), Response> {
    let action = body.action.trim().to_ascii_lowercase();
    let (rating, rating_comment) =
        support::normalize_rating(body.rating, body.rating_comment).map_err(map_failure)?;
    if desk.staff() && (action == "rate" || rating.is_some()) {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_support_action",
            "仅用户本人可提交服务评分",
        ));
    }

    let raw_note = body.body.as_deref().map(str::trim).unwrap_or("");
    let (store_action, event_body, note_text) = match action.as_str() {
        "reply" => {
            let clean = support::bounded(raw_note, 4000, "回复须为 1 至 4000 字")
                .map_err(map_failure)?;
            ("reply", clean, String::new())
        }
        "resolve" => {
            let text = match (rating, rating_comment.as_deref()) {
                (Some(score), Some(note)) => format!("评分 {score}/5：{note}"),
                (Some(score), None) => format!("评分 {score}/5"),
                _ => String::new(),
            };
            ("resolve", text, String::new())
        }
        "approve" | "reject" => {
            if !desk.staff() {
                return Err(envelope::err(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "仅管理员可执行审核通过或驳回操作",
                ));
            }
            if raw_note.chars().count() > 3900 || raw_note.contains('\0') {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_support_note",
                    "审核备注须在 3900 字以内",
                ));
            }
            let prefix = if action == "approve" {
                "批准通过"
            } else {
                "已驳回"
            };
            let text = if raw_note.is_empty() {
                prefix.to_owned()
            } else {
                format!("{prefix}：{raw_note}")
            };
            ("resolve", text, raw_note.to_owned())
        }
        "rate" => {
            let Some(score) = rating else {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "missing_rating",
                    "请选择 1 至 5 星评分",
                ));
            };
            let text = match rating_comment.as_deref() {
                Some(note) => format!("评分 {score}/5：{note}"),
                None => format!("评分 {score}/5"),
            };
            ("rate", text, String::new())
        }
        "escalate" => {
            let text = req.body.trim();
            if text.chars().count() > 4000 || text.contains('\0') {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_support_body",
                    "工单诉求说明须在 4000 字以内",
                ));
            }
            ("escalate", text.to_owned(), String::new())
        }
        "reopen" => ("reopen", String::new(), String::new()),
        _ => {
            return Err(envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_support_action",
                "不支持的工单操作",
            ));
        }
    };

    let current = store::detail(&state.db, uid, desk, id, None)
        .await
        .map_err(map_failure)?;
    let updated = store::change(
        &state.db,
        uid,
        desk,
        id,
        Change {
            action: store_action.to_owned(),
            body: event_body.clone(),
            version: current.case.version,
            request_id: uuid::Uuid::new_v4().to_string(),
            rating,
            rating_comment,
        },
    )
    .await
    .map_err(map_failure)?;

    if desk.staff() {
        let outbox_event = match action.as_str() {
            "approve" => Some(super::domain_events::EV_SUPPORT_CASE_APPROVED),
            "reject" => Some(super::domain_events::EV_SUPPORT_CASE_REJECTED),
            "resolve" => Some(super::domain_events::EV_SUPPORT_CASE_RESOLVED),
            _ => None,
        };
        if let Some(ev_type) = outbox_event {
            super::domain_events::record(
                &state.db,
                ev_type,
                "support_case",
                updated.id,
                Some(uid),
                serde_json::json!({
                    "case_id": updated.id,
                    "owner_id": updated.owner_id,
                    "admin_id": uid,
                    "kind": updated.kind,
                    "category": updated.category,
                    "subject": updated.subject,
                    "note": note_text,
                }),
            )
            .await;
        }
    }

    if desk.staff() && matches!(action.as_str(), "reply" | "resolve" | "approve" | "reject") {
        let (title, content) = match action.as_str() {
            "reply" => {
                let preview = super::public::truncate_chars(&event_body, 240);
                (
                    "客服工单收到新回复",
                    format!(
                        "你的工单 #{}「{}」收到管理员回复：{}",
                        updated.id, updated.subject, preview
                    ),
                )
            }
            "approve" => {
                let suffix = if note_text.is_empty() {
                    String::new()
                } else {
                    format!("，备注：{}", super::public::truncate_chars(&note_text, 200))
                };
                (
                    "客服工单已审核通过",
                    format!(
                        "你的工单 #{}「{}」已审核通过{}。",
                        updated.id, updated.subject, suffix
                    ),
                )
            }
            "reject" => {
                let suffix = if note_text.is_empty() {
                    String::new()
                } else {
                    format!("，原因：{}", super::public::truncate_chars(&note_text, 200))
                };
                (
                    "客服工单已驳回",
                    format!(
                        "你的工单 #{}「{}」未通过审核{}。",
                        updated.id, updated.subject, suffix
                    ),
                )
            }
            _ => (
                "客服工单已标记为已解决",
                format!(
                    "你的工单 #{}「{}」已处理完成，欢迎在对话框或客服中心确认并为本次服务打分。",
                    updated.id, updated.subject
                ),
            ),
        };
        if let Err(err) = notice::push_notice_checked(
            &state.db,
            updated.owner_id,
            title,
            Some(content),
            Some("/support".to_owned()),
        )
        .await
        {
            tracing::error!(case_id = updated.id, error = %err, "support notice push failed");
        }
    }

    Ok((StatusCode::OK, updated))
}
