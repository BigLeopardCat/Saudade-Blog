//! Unified `/api/v1/{public,me,admin}/support/*` endpoints for chat-native support tickets & 5-star ratings.

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use governor::{Quota, RateLimiter};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
use std::sync::{Arc, LazyLock};
use tokio::io::AsyncWriteExt;

use crate::{
    entity::user,
    routes::{
        AppState, notice,
        support::{self, Change, Desk, Failure, Opening, Window, store},
    },
    utils::{ALLOWED_IMAGE_EXTS_TEXT, image_ext_allowed, sniff_image_ext, upload_dir},
};

use super::{
    auth::{require_admin, require_user},
    envelope,
    idempotency::{IdempotencyContext, hash_payload, parse_key, run_idempotent},
    rag_webhook,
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
    pub escalation_mode: Option<String>,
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
    #[serde(default, alias = "ratingComment")]
    pub rating_comment: Option<String>,
    #[serde(default, alias = "requestId")]
    pub request_id: Option<String>,
    #[serde(default, alias = "website")]
    pub website_url: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct SupportActionBody {
    pub action: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub version: Option<i32>,
    #[serde(default, alias = "requestId")]
    pub request_id: Option<String>,
    #[serde(default)]
    pub rating: Option<i16>,
    #[serde(default, alias = "ratingComment")]
    pub rating_comment: Option<String>,
}

const SUPPORT_ATTACHMENT_MAX_BYTES: usize = 3 * 1024 * 1024;
const SUPPORT_ATTACHMENT_URL_PREFIX: &str = "/api/v1/me/support/attachments/";

#[derive(Serialize)]
pub struct SupportAttachmentDto {
    pub url: String,
    pub size: usize,
    pub ext: String,
}

pub fn attachment_body_limit() -> DefaultBodyLimit {
    DefaultBodyLimit::max(4 * 1024 * 1024)
}

fn limit_attachment_upload(uid: i32, is_staff: bool) -> Result<(), Response> {
    use crate::rate_limiter::LoginRateLimiter;
    if is_staff {
        return Ok(());
    }
    static BURST: LazyLock<LoginRateLimiter> = LazyLock::new(|| LoginRateLimiter::new(5, 60, 60));
    static DAILY: LazyLock<LoginRateLimiter> =
        LazyLock::new(|| LoginRateLimiter::new(20, 86_400, 3_600));
    let key = uid.to_string();
    if BURST.hit("support-att-burst", &key).is_err() {
        return Err(envelope::err(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "截图上传过于频繁，请稍后再试",
        ));
    }
    if DAILY.hit("support-att-day", &key).is_err() {
        return Err(envelope::err(
            StatusCode::TOO_MANY_REQUESTS,
            "attachment_daily_limit",
            "24 小时内截图上传次数已达上限（20 张），请稍后再试",
        ));
    }
    Ok(())
}

/// Strictly parse `<owner_uid>_<32-hex>.<allowed_ext>` with zero path traversal surface.
fn parse_attachment_filename(name: &str) -> Option<(i32, &'static str)> {
    if name.is_empty()
        || name.len() > 64
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
    {
        return None;
    }
    let (stem, raw_ext) = name.rsplit_once('.')?;
    let ext = match raw_ext.to_ascii_lowercase().as_str() {
        "png" => "png",
        "jpg" => "jpg",
        "jpeg" => "jpeg",
        "webp" => "webp",
        "gif" => "gif",
        _ => return None,
    };
    if !image_ext_allowed(ext) {
        return None;
    }
    let (uid_str, uuid_hex) = stem.split_once('_')?;
    if uid_str.is_empty() || uid_str.len() > 10 || !uid_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let owner_uid: i32 = uid_str.parse().ok().filter(|&id| id > 0)?;
    if uuid_hex.len() != 32 || !uuid_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((owner_uid, ext))
}

fn attachment_content_type(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "application/octet-stream",
    }
}

/// `GET /api/v1/me/support/attachments/{name}`
///
/// Authenticated download for private support screenshots (uploader or staff only).
pub async fn get_my_attachment(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let Some((owner_uid, ext)) = parse_attachment_filename(&name) else {
        return envelope::err(StatusCode::NOT_FOUND, "attachment_not_found", "截图不存在");
    };
    if actor.id != owner_uid && !crate::authz::can_access_console(&actor.role) {
        return envelope::err(StatusCode::FORBIDDEN, "forbidden", "无权查看该工单截图");
    }
    let path = upload_dir().join("support-feedback").join(&name);
    let bytes = match tokio::fs::read(&path).await {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return envelope::err(StatusCode::NOT_FOUND, "attachment_not_found", "截图不存在");
        }
        Err(e) => {
            tracing::warn!("[support.attachment] read disk failed name={}: {}", name, e);
            return envelope::err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "storage_unavailable",
                "读取截图失败，请稍后重试",
            );
        }
    };
    let mut resp = Response::new(Body::from(bytes));
    let hdrs = resp.headers_mut();
    hdrs.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(attachment_content_type(ext)),
    );
    hdrs.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400"),
    );
    hdrs.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp.into_response()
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
    let is_staff = match support::ensure_not_muted(&state.db, actor.id).await {
        Ok(s) => s,
        Err(err) => return map_failure(err),
    };
    if let Err(resp) = limit_attachment_upload(actor.id, is_staff) {
        return resp;
    }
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
    envelope::ok(support::load_topics().await)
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
    let escalation_mode = query
        .escalation_mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_owned);
    if escalation_mode
        .as_deref()
        .is_some_and(|v| !matches!(v, "manual" | "async_chat"))
    {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_escalation_mode",
            "协作模式仅支持 manual 或 async_chat",
        );
    }
    match store::list(
        &state.db,
        uid,
        desk,
        Window {
            before: query.before,
            status,
            escalation_mode,
        },
    )
    .await
    {
        Ok(mut page) => {
            let cats = support::approvable_categories().await;
            for item in &mut page.items {
                support::annotate_case(item, &cats);
            }
            envelope::ok(page)
        }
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
        Ok(mut details) => {
            let cats = support::approvable_categories().await;
            support::annotate_case(&mut details.case, &cats);
            envelope::ok(details)
        }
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
        Ok(mut details) => {
            let cats = support::approvable_categories().await;
            support::annotate_case(&mut details.case, &cats);
            envelope::ok(details)
        }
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
    let is_staff = match support::ensure_not_muted(&state.db, actor.id).await {
        Ok(s) => s,
        Err(err) => return map_failure(err),
    };
    if !is_staff && let Err(err) = support::limit_open(actor.id) {
        return map_failure(err);
    }
    if crate::honeypot::triggered(body.website_url.as_deref()) {
        tracing::warn!(
            target: "honeypot",
            route = "support_case",
            uid = actor.id,
            "form honeypot triggered; shadow-dropping submission"
        );
        return envelope::created(store::Case {
            id: 0,
            owner_id: actor.id,
            kind: body.kind.unwrap_or_else(|| "question".to_owned()),
            category: body.category,
            subject: body.subject.chars().take(120).collect(),
            status: "open".to_owned(),
            version: 1,
            updated_at: chrono::Utc::now(),
            rating: None,
            rating_comment: None,
            rated_at: None,
            conversation_id: None,
            source_trace_id: None,
            escalation_mode: "ticket".to_owned(),
            expires_at: None,
            context_injected_at: None,
            supports_approval: false,
        });
    }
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
        let subject =
            support::bounded(&body.subject, 120, "主题须为 1 至 120 字").map_err(map_failure)?;
        let content =
            support::bounded(&body.body, 4000, "问题描述须为 1 至 4000 字").map_err(map_failure)?;
        let category =
            support::normalize_category(body.category.as_deref()).map_err(map_failure)?;
        let (rating, rating_comment) =
            support::normalize_rating(body.rating, body.rating_comment).map_err(map_failure)?;
        let request_id = body
            .request_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 80)
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

        if body.resolved.unwrap_or(false) || rating.is_some() {
            let trace_hint = extract_trace_id_from_text(&content);
            let score_comment = rating_comment.clone().unwrap_or_else(|| subject.clone());
            let mut case = store::open_resolved(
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
            let cats = support::approvable_categories().await;
            support::annotate_case(&mut case, &cats);
            if let (Some(tid), Some(score)) = (trace_hint, rating) {
                emit_observability_score(
                    tid,
                    "user_rating",
                    f64::from(score),
                    score_comment,
                    "support_open_resolved",
                );
            }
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
        let trace_hint = extract_trace_id_from_text(&content);
        let feedback_subject = subject.clone();
        let mut case = store::open(
            &state_op.db,
            actor.id,
            Opening {
                kind: kind.to_owned(),
                category,
                subject,
                body: content,
                request_id,
            },
            !is_staff,
        )
        .await
        .map_err(map_failure)?;
        let cats = support::approvable_categories().await;
        support::annotate_case(&mut case, &cats);
        if let Some(tid) = trace_hint {
            emit_observability_score(
                tid,
                "error_feedback",
                0.0,
                feedback_subject,
                "support_ticket",
            );
        }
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
    if let Err(err) = support::ensure_not_muted(&state.db, actor.id).await {
        return map_failure(err);
    }
    if let Err(err) = support::limit_write(actor.id) {
        return map_failure(err);
    }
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
            let clean =
                support::bounded(raw_note, 4000, "回复须为 1 至 4000 字").map_err(map_failure)?;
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
            if raw_note.chars().count() > 4000 || raw_note.contains('\0') {
                return Err(envelope::err(
                    StatusCode::BAD_REQUEST,
                    "invalid_support_body",
                    "工单诉求说明须在 4000 字以内",
                ));
            }
            ("escalate", raw_note.to_owned(), String::new())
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
    let approvable_cats = support::approvable_categories().await;
    if matches!(action.as_str(), "approve" | "reject")
        && !support::case_supports_approval(&current.case, &approvable_cats)
    {
        return Err(envelope::err(
            StatusCode::BAD_REQUEST,
            "approval_not_supported",
            "普通工单无需审核，请直接回复或标记已解决",
        ));
    }
    let request_id = body
        .request_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 80)
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut updated = store::change(
        &state.db,
        uid,
        desk,
        id,
        Change {
            action: store_action.to_owned(),
            body: event_body.clone(),
            version: body.version.unwrap_or(current.case.version),
            request_id,
            rating,
            rating_comment: rating_comment.clone(),
        },
    )
    .await
    .map_err(map_failure)?;
    support::annotate_case(&mut updated, &approvable_cats);

    if !desk.staff()
        && let Some(score) = rating
    {
        let tid = updated.source_trace_id.clone().or_else(|| {
            current
                .events
                .items
                .iter()
                .find_map(|ev| extract_trace_id_from_text(&ev.body))
        });
        if let Some(trace_id) = tid {
            emit_observability_score(
                trace_id,
                "user_rating",
                f64::from(score),
                rating_comment.unwrap_or_else(|| updated.subject.clone()),
                "support_rate",
            );
        }
    }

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

const BUILTIN_ESCALATION_CATEGORIES: &[&str] = &[
    "quota_adjust",
    "content_correction",
    "bug_report",
    "access_request",
    "other",
];

#[derive(Deserialize, Serialize)]
pub struct CreateEscalationBody {
    pub conversation_id: i32,
    pub category: String,
    pub summary: String,
    pub requested_action: String,
    #[serde(default)]
    pub source_trace_id: Option<String>,
}

#[derive(Serialize)]
pub struct EscalationCreatedDto {
    pub case_id: i32,
    pub status: String,
    pub escalation_mode: String,
    pub degraded_to_manual: bool,
    pub expires_at: Option<String>,
}

#[derive(Deserialize)]
pub struct PendingInjectionQuery {
    pub user_id: i32,
    pub conversation_id: i32,
}

#[derive(Deserialize)]
pub struct MarkInjectedBody {
    pub user_id: i32,
    pub conversation_id: i32,
    pub case_ids: Vec<i32>,
}

type GlobalEscalationLimiter = governor::DefaultDirectRateLimiter;

fn build_global_escalation_limiter(per_hour: u32) -> GlobalEscalationLimiter {
    let limit = NonZeroU32::new(per_hour.max(1)).unwrap_or(NonZeroU32::MIN);
    RateLimiter::direct(Quota::per_hour(limit))
}

static GLOBAL_ESCALATION_LIMITER: LazyLock<GlobalEscalationLimiter> =
    LazyLock::new(|| build_global_escalation_limiter(20));

fn normalize_trace_id(raw: Option<&str>) -> Result<Option<String>, (&'static str, &'static str)> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if text.len() > 64
        || !text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(("invalid_trace_id", "trace_id 格式无效"));
    }
    Ok(Some(text.to_owned()))
}

fn is_allowed_escalation_category(cat: &str, ext_categories: &[String]) -> bool {
    BUILTIN_ESCALATION_CATEGORIES.contains(&cat) || ext_categories.iter().any(|c| c == cat)
}

async fn notify_admins_new_escalation(state: &AppState, case: &store::Case, requester_uid: i32) {
    let admins = match user::Entity::find()
        .filter(user::Column::Role.is_in(["admin", "superadmin"]))
        .all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(err) => {
            tracing::warn!(case_id = case.id, error = %err, "failed to query admins for escalation notice");
            return;
        }
    };
    let title = "收到新的对话异步协作申请";
    let content = format!(
        "用户 #{} 在会话 #{} 中发起协作单 #{}「{}」，请前往工单工作台或 MCP 处理。",
        requester_uid,
        case.conversation_id.unwrap_or(0),
        case.id,
        super::public::truncate_chars(&case.subject, 100),
    );
    for admin in admins {
        if admin.id == requester_uid {
            continue;
        }
        let _ = notice::push_notice_checked(
            &state.db,
            admin.id,
            title,
            Some(content.clone()),
            Some("/dashboard/support".to_owned()),
        )
        .await;
    }
}

/// `POST /api/v1/me/support/escalations`
///
/// Non-blocking async escalation endpoint with 4-layer rate limits.
pub async fn create_my_escalation(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<CreateEscalationBody>,
) -> Response {
    // Layer 1: Authenticated & non-zako only.
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    if actor.role.eq_ignore_ascii_case("zako") {
        return envelope::err(
            StatusCode::FORBIDDEN,
            "escalation_forbidden",
            "当前账号权限不支持发起实时运营协作申请",
        );
    }
    if let Err(err) = support::ensure_not_muted(&state.db, actor.id).await {
        return map_failure(err);
    }
    if body.conversation_id <= 0 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_conversation_id",
            "会话编号无效",
        );
    }
    if !matches!(
        crate::routes::conversation::resolve_conversation_id(
            &state.db,
            actor.id,
            Some(body.conversation_id),
            false,
        )
        .await,
        Ok(Some(_))
    ) {
        return envelope::err(
            StatusCode::NOT_FOUND,
            "conversation_not_found",
            "会话不存在或不属于当前账号",
        );
    }
    let category = match support::normalize_category(Some(&body.category)) {
        Ok(Some(c)) => c,
        _ => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_escalation_category",
                "协作申请分类无效",
            );
        }
    };
    let ext_categories: Vec<String> = support::load_topics()
        .await
        .into_iter()
        .filter_map(|t| t.category)
        .collect();
    if !is_allowed_escalation_category(&category, &ext_categories) {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_escalation_category",
            "不支持的协作申请分类",
        );
    }
    let summary = match support::bounded(&body.summary, 400, "申请摘要须为 1 至 400 字") {
        Ok(s) => s,
        Err(err) => return map_failure(err),
    };
    let requested_action =
        match support::bounded(&body.requested_action, 120, "期望动作须为 1 至 120 字") {
            Ok(a) => a,
            Err(err) => return map_failure(err),
        };
    let trace_id = match normalize_trace_id(body.source_trace_id.as_deref()) {
        Ok(tid) => tid,
        Err((code, msg)) => return envelope::err(StatusCode::BAD_REQUEST, code, msg),
    };

    let key = match parse_key(&headers) {
        Ok(k) => k,
        Err(resp) => return *resp,
    };
    let ctx = key.map(|k| IdempotencyContext {
        actor_id: actor.id,
        method: "POST",
        path: "/api/v1/me/support/escalations".to_owned(),
        key: k,
        request_hash: hash_payload(&body),
    });

    let state_op = Arc::clone(&state);
    run_idempotent(&state.db, ctx, || async move {
        // Layer 4: Global real-time push breaker (20/hour); gracefully degrades to manual ticket.
        let degraded = GLOBAL_ESCALATION_LIMITER.check().is_err();
        let mode = if degraded { "manual" } else { "async_chat" };
        let subject = format!(
            "[协作申请] {}",
            super::public::truncate_chars(&requested_action, 100)
        );
        let formatted_body = format!(
            "期望动作：{requested_action}\n情况摘要：{summary}"
        );
        let outcome = store::open_escalation(
            &state_op.db,
            actor.id,
            store::EscalationOpenInput {
                conversation_id: body.conversation_id,
                source_trace_id: trace_id,
                category: category.clone(),
                subject,
                body: formatted_body,
                escalation_mode: mode.to_owned(),
                request_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .map_err(map_failure)?;

        match outcome {
            store::EscalationOpenOutcome::ActiveConflict(existing_id) => Err(envelope::err(
                StatusCode::CONFLICT,
                "active_escalation_exists",
                format!("当前会话已有待处理协作申请（工单 #{existing_id}），请等待处理完成后再提交"),
            )),
            store::EscalationOpenOutcome::DailyQuotaExceeded => Err(envelope::err(
                StatusCode::TOO_MANY_REQUESTS,
                "escalation_daily_limit",
                "你 24 小时内的运营协作申请次数已达上限（3 次），请稍后再试或前往帮助与支持页面提交常规工单",
            )),
            store::EscalationOpenOutcome::RejectionCooldown => Err(envelope::err(
                StatusCode::TOO_MANY_REQUESTS,
                "escalation_rejection_cooldown",
                "近期协作申请刚被驳回，请等待 2 小时冷却期后再重新发起",
            )),
            store::EscalationOpenOutcome::Created(case) => {
                super::domain_events::record(
                    &state_op.db,
                    if degraded {
                        super::domain_events::EV_SUPPORT_CASE_CREATED
                    } else {
                        super::domain_events::EV_SUPPORT_CASE_ESCALATED
                    },
                    "support_case",
                    case.id,
                    Some(actor.id),
                    serde_json::json!({
                        "case_id": case.id,
                        "owner_id": case.owner_id,
                        "conversation_id": case.conversation_id,
                        "source_trace_id": case.source_trace_id,
                        "category": case.category,
                        "escalation_mode": case.escalation_mode,
                        "subject": case.subject,
                    }),
                )
                .await;
                if !degraded {
                    notify_admins_new_escalation(&state_op, &case, actor.id).await;
                }
                Ok((
                    StatusCode::CREATED,
                    EscalationCreatedDto {
                        case_id: case.id,
                        status: "pending".to_owned(),
                        escalation_mode: case.escalation_mode,
                        degraded_to_manual: degraded,
                        expires_at: case.expires_at.map(|ts| ts.to_rfc3339()),
                    },
                ))
            }
        }
    })
    .await
}

/// `GET /api/v1/internal/escalations/pending-injection?user_id=...&conversation_id=...`
pub async fn list_pending_escalation_injections(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    uri: Uri,
    Query(query): Query<PendingInjectionQuery>,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());
    if !rag_webhook::verify_internal_escalation_signature(
        &headers,
        &Method::GET,
        path_and_query,
        b"",
    ) {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部签名无效");
    }
    if query.user_id <= 0 || query.conversation_id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_params", "参数无效");
    }
    match store::list_pending_injection(&state.db, query.user_id, query.conversation_id).await {
        Ok(items) => envelope::ok(items),
        Err(err) => map_failure(err),
    }
}

/// `POST /api/v1/internal/escalations/mark-injected`
pub async fn mark_escalation_injected(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    uri: Uri,
    body_bytes: Bytes,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());
    if !rag_webhook::verify_internal_escalation_signature(
        &headers,
        &Method::POST,
        path_and_query,
        &body_bytes,
    ) {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部签名无效");
    }
    let Ok(body) = serde_json::from_slice::<MarkInjectedBody>(&body_bytes) else {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_params", "请求体格式无效");
    };
    if body.user_id <= 0 || body.conversation_id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_params", "参数无效");
    }
    match store::mark_injected(
        &state.db,
        body.user_id,
        body.conversation_id,
        &body.case_ids,
    )
    .await
    {
        Ok(updated) => envelope::ok(serde_json::json!({ "updated": updated })),
        Err(err) => map_failure(err),
    }
}

#[derive(Deserialize)]
pub struct AutoApprovePretriageBody {
    pub version: i32,
    pub note: String,
}

/// `POST /api/v1/internal/escalations/expire-stale`
pub async fn expire_stale_escalations(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    uri: Uri,
    body_bytes: Bytes,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());
    if !rag_webhook::verify_internal_escalation_signature(
        &headers,
        &Method::POST,
        path_and_query,
        &body_bytes,
    ) {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部签名无效");
    }
    match store::expire_stale_escalations(&state.db).await {
        Ok(expired) => {
            let mut case_ids = Vec::with_capacity(expired.len());
            for (case_id, owner_id, subject) in expired {
                case_ids.push(case_id);
                let _ = notice::push_notice_checked(
                    &state.db,
                    owner_id,
                    "协作申请已转为常规工单",
                    Some(format!(
                        "你的协作申请 #{case_id}「{subject}」实时挂起窗口已到期，已自动转为常规工单持续跟进。"
                    )),
                    Some("/support".to_owned()),
                )
                .await;
            }
            envelope::ok(serde_json::json!({
                "expiredCount": case_ids.len(),
                "caseIds": case_ids,
            }))
        }
        Err(err) => map_failure(err),
    }
}

/// `GET /api/v1/internal/escalations/pending-pretriage`
pub async fn list_pending_pretriage(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());
    if !rag_webhook::verify_internal_escalation_signature(
        &headers,
        &Method::GET,
        path_and_query,
        b"",
    ) {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部签名无效");
    }
    match store::list_pending_pretriage(&state.db).await {
        Ok(items) => envelope::ok(items),
        Err(err) => map_failure(err),
    }
}

/// `POST /api/v1/internal/escalations/{id}/auto-approve`
///
/// Deterministic low-risk whitelist auto-approval.
/// Strictly limited to `quota_adjust` by the store layer; executes real quota reset.
pub async fn auto_approve_pretriage(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    uri: Uri,
    Path(id): Path<i32>,
    body_bytes: Bytes,
) -> Response {
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());
    if !rag_webhook::verify_internal_escalation_signature(
        &headers,
        &Method::POST,
        path_and_query,
        &body_bytes,
    ) {
        return envelope::err(StatusCode::UNAUTHORIZED, "unauthorized", "内部签名无效");
    }
    let Ok(body) = serde_json::from_slice::<AutoApprovePretriageBody>(&body_bytes) else {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_params", "请求体格式无效");
    };
    if id <= 0 {
        return envelope::err(StatusCode::BAD_REQUEST, "invalid_case_id", "工单编号无效");
    }
    let note = match support::bounded(&body.note, 240, "预审备注须为 1 至 240 字") {
        Ok(n) => n,
        Err(err) => return map_failure(err),
    };
    let updated = match store::auto_approve_pretriage(&state.db, id, body.version, &note).await {
        Ok(c) => c,
        Err(err) => return map_failure(err),
    };
    if updated.category.as_deref() == Some("quota_adjust")
        && let Err(msg) =
            crate::routes::quota_actions::service::reset(&state.db, updated.owner_id, None).await
    {
        tracing::warn!(
            case_id = updated.id,
            owner_id = updated.owner_id,
            reason = %msg,
            "pretriage quota reset skipped or already clean"
        );
    }
    super::domain_events::record(
        &state.db,
        super::domain_events::EV_SUPPORT_CASE_APPROVED,
        "support_case",
        updated.id,
        None,
        serde_json::json!({
            "case_id": updated.id,
            "owner_id": updated.owner_id,
            "category": updated.category,
            "subject": updated.subject,
            "note": note,
            "auto_pretriage": true,
        }),
    )
    .await;
    let _ = notice::push_notice_checked(
        &state.db,
        updated.owner_id,
        "协作申请已自动预审通过",
        Some(format!(
            "你的协作申请 #{}「{}」已命中低风险白名单规则自动通过：{}",
            updated.id, updated.subject, note
        )),
        Some("/support".to_owned()),
    )
    .await;
    envelope::ok(updated)
}

fn extract_trace_id_from_text(text: &str) -> Option<String> {
    for marker in ["Trace ID：", "Trace ID:", "trace_id=", "Trace "] {
        if let Some(idx) = text.find(marker) {
            let tail = text[idx + marker.len()..].trim_start();
            let token: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .take(64)
                .collect();
            if token.len() >= 8 {
                return Some(token);
            }
        }
    }
    None
}

fn emit_observability_score(
    trace_id: String,
    name: &'static str,
    value: f64,
    comment: String,
    source: &'static str,
) {
    let secret = std::env::var("INTERNAL_MESSAGE_SECRET")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let base = std::env::var("AGENT_INTERNAL_BASE")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(crate::ai_services::agent_base_url);
    let (Some(secret), false) = (secret, base.is_empty()) else {
        return;
    };
    let url = format!("{base}/internal/v1/observability/score");
    let safe_comment = super::public::truncate_chars(&comment, 300);
    tokio::spawn(async move {
        static SCORE_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
            reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(3))
                .no_proxy()
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        });
        let _ = SCORE_HTTP
            .post(&url)
            .header("Authorization", format!("Bearer {secret}"))
            .json(&serde_json::json!({
                "trace_id": trace_id,
                "name": name,
                "value": value,
                "comment": safe_comment,
                "source": source,
            }))
            .send()
            .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_trace_id_from_feedback_body() {
        assert_eq!(
            extract_trace_id_from_text("【对话溯源】\n- Trace ID：abc123def456\n页面 /").as_deref(),
            Some("abc123def456")
        );
        assert_eq!(
            extract_trace_id_from_text("trace_id=tr_99887766 failed").as_deref(),
            Some("tr_99887766")
        );
        assert_eq!(extract_trace_id_from_text("无溯源信息"), None);
    }

    #[test]
    fn validates_escalation_categories_and_trace_ids() {
        let ext = vec!["custom_service".to_owned()];
        assert!(is_allowed_escalation_category("quota_adjust", &ext));
        assert!(is_allowed_escalation_category("bug_report", &ext));
        assert!(is_allowed_escalation_category("custom_service", &ext));
        assert!(!is_allowed_escalation_category("unknown_cat", &ext));

        assert_eq!(normalize_trace_id(None).ok(), Some(None));
        assert_eq!(
            normalize_trace_id(Some("abc_123-def")).ok(),
            Some(Some("abc_123-def".to_owned()))
        );
        assert!(normalize_trace_id(Some("bad trace!")).is_err());
        assert!(normalize_trace_id(Some(&"a".repeat(65))).is_err());
    }

    #[test]
    fn global_escalation_breaker_limits_burst_per_hour() {
        let limiter = build_global_escalation_limiter(3);
        assert!(limiter.check().is_ok());
        assert!(limiter.check().is_ok());
        assert!(limiter.check().is_ok());
        assert!(limiter.check().is_err());
    }

    #[test]
    fn parses_support_attachment_filenames_strictly() {
        let valid = "42_0123456789abcdef0123456789abcdef.png";
        assert_eq!(parse_attachment_filename(valid), Some((42, "png")));
        assert_eq!(
            parse_attachment_filename("7_abcdef0123456789abcdef0123456789.WEBP"),
            Some((7, "webp"))
        );
        assert_eq!(
            parse_attachment_filename("../42_0123456789abcdef0123456789abcdef.png"),
            None
        );
        assert_eq!(parse_attachment_filename("42_short.png"), None);
        assert_eq!(
            parse_attachment_filename("0_0123456789abcdef0123456789abcdef.png"),
            None
        );
        assert_eq!(
            parse_attachment_filename("42_0123456789abcdef0123456789abcdef.svg"),
            None
        );
    }

    #[test]
    fn approval_support_applies_only_to_business_apps_or_async_escalations() {
        let ext = std::collections::HashSet::from(["remote_access".to_owned()]);
        let make = |category: Option<&str>, mode: &str| store::Case {
            id: 1,
            owner_id: 2,
            kind: "ticket".to_owned(),
            category: category.map(str::to_owned),
            subject: "test".to_owned(),
            status: "waiting_staff".to_owned(),
            version: 1,
            updated_at: chrono::Utc::now(),
            rating: None,
            rating_comment: None,
            rated_at: None,
            conversation_id: None,
            source_trace_id: None,
            escalation_mode: mode.to_owned(),
            expires_at: None,
            context_injected_at: None,
            supports_approval: false,
        };
        assert!(!support::case_supports_approval(
            &make(None, "manual"),
            &ext
        ));
        assert!(!support::case_supports_approval(
            &make(Some("bug_report"), "manual"),
            &ext
        ));
        assert!(support::case_supports_approval(
            &make(Some("remote_access"), "manual"),
            &ext
        ));
        assert!(support::case_supports_approval(
            &make(Some("bug_report"), "async_chat"),
            &ext
        ));
    }
}
