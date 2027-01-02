//! Private customer consultations and the administrator support desk.
pub(crate) mod store;
use crate::{auth_jwt::auth_uid, routes::AppState, utils::ApiResponse};
use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sea_orm::DbErr;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use store::{Case, Details, Page};

#[derive(Clone, Copy)]
pub(crate) enum Desk {
    Customer,
    Staff,
}

impl Desk {
    pub(crate) fn staff(self) -> bool {
        matches!(self, Self::Staff)
    }
    fn sender(self) -> &'static str {
        if self.staff() { "staff" } else { "customer" }
    }
}

pub(crate) struct Failure(pub(crate) StatusCode, pub(crate) &'static str);
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let body = ApiResponse {
            code: i32::from(self.0.as_u16()),
            message: self.1.into(),
            data: (),
        };
        (self.0, Json(body)).into_response()
    }
}
impl From<DbErr> for Failure {
    fn from(err: DbErr) -> Self {
        tracing::error!(error = %err, "support database operation failed");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "客服服务暂时不可用")
    }
}
type Result<T> = std::result::Result<T, Failure>;

pub(crate) fn limit_write(uid: i32) -> Result<()> {
    use crate::rate_limiter::LoginRateLimiter;
    use std::sync::LazyLock;
    static WRITES: LazyLock<LoginRateLimiter> = LazyLock::new(|| LoginRateLimiter::new(30, 60, 60));
    WRITES
        .hit("support", &uid.to_string())
        .map_err(|_| Failure(StatusCode::TOO_MANY_REQUESTS, "操作过于频繁，请稍后再试"))
}

pub(crate) fn limit_open(uid: i32) -> Result<()> {
    use crate::rate_limiter::LoginRateLimiter;
    use std::sync::LazyLock;
    static OPENS: LazyLock<LoginRateLimiter> = LazyLock::new(|| LoginRateLimiter::new(5, 60, 60));
    OPENS.hit("support-open", &uid.to_string()).map_err(|_| {
        Failure(
            StatusCode::TOO_MANY_REQUESTS,
            "提交工单过于频繁，请稍后再试",
        )
    })
}

/// Verify the caller is not muted and return whether they have staff console privileges.
pub(crate) async fn ensure_not_muted(db: &sea_orm::DatabaseConnection, uid: i32) -> Result<bool> {
    use sea_orm::EntityTrait;
    let Some(u) = crate::entity::user::Entity::find_by_id(uid).one(db).await? else {
        return Err(Failure(StatusCode::UNAUTHORIZED, "账号不存在，请重新登录"));
    };
    let is_staff = crate::authz::can_access_console(&u.role);
    if !is_staff && crate::authz::is_muted(u.muted_until, chrono::Local::now().naive_local()) {
        return Err(Failure(
            StatusCode::FORBIDDEN,
            "当前账号处于禁言状态，暂不可提交工单或上传附件",
        ));
    }
    Ok(is_staff)
}

fn missing() -> Failure {
    Failure(StatusCode::NOT_FOUND, "未找到这条客服记录")
}
fn conflict() -> Failure {
    Failure(StatusCode::CONFLICT, "记录已变化，请刷新后再试")
}
fn bad(message: &'static str) -> Failure {
    Failure(StatusCode::BAD_REQUEST, message)
}

async fn user(state: &AppState, headers: &HeaderMap) -> Result<i32> {
    auth_uid(&state.db, headers)
        .await
        .map_err(|e| Failure(StatusCode::UNAUTHORIZED, e.message()))
}

#[derive(Deserialize, Default)]
pub(crate) struct Window {
    pub(crate) before: Option<i32>,
    pub(crate) status: Option<String>,
    #[serde(default)]
    pub(crate) escalation_mode: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Opening {
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) category: Option<String>,
    pub(crate) subject: String,
    pub(crate) body: String,
    pub(crate) request_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Change {
    pub(crate) action: String,
    #[serde(default)]
    pub(crate) body: String,
    pub(crate) version: i32,
    pub(crate) request_id: String,
    #[serde(default)]
    pub(crate) rating: Option<i16>,
    #[serde(default)]
    pub(crate) rating_comment: Option<String>,
}

pub(crate) fn normalize_rating(
    rating: Option<i16>,
    comment: Option<String>,
) -> Result<(Option<i16>, Option<String>)> {
    if let Some(r) = rating
        && !(1..=5).contains(&r)
    {
        return Err(bad("评分须为 1 至 5 星"));
    }
    let clean_comment = match comment {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > 500 || trimmed.contains('\0') {
                return Err(bad("评价内容须在 500 字以内"));
            } else {
                Some(trimmed.to_owned())
            }
        }
        None => None,
    };
    if clean_comment.is_some() && rating.is_none() {
        return Err(bad("提交评价内容时请同时选择 1 至 5 星评分"));
    }
    Ok((rating, clean_comment))
}

fn key(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw)
        .map(|id| id.to_string())
        .map_err(|_| bad("缺少有效的请求编号"))
}

pub(crate) fn bounded(raw: &str, max: usize, message: &'static str) -> Result<String> {
    let value = raw.trim();
    if value.is_empty() || value.chars().count() > max || value.contains('\0') {
        return Err(bad(message));
    }
    Ok(value.to_owned())
}

pub(crate) fn normalize_category(raw: Option<&str>) -> Result<Option<String>> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let lower = text.to_ascii_lowercase();
    if lower.len() > 48
        || !lower
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(bad(
            "工单分类标识须为 1 至 48 位小写字母、数字、下划线或连字符",
        ));
    }
    Ok(Some(lower))
}

async fn private_headers(mut res: Response) -> Response {
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    res
}

fn cases(desk: Desk) -> Router<Arc<AppState>> {
    let list_route = if desk.staff() {
        get(list)
    } else {
        get(list).post(open)
    };
    Router::new()
        .route("/cases", list_route)
        .route("/cases/{id}", get(detail))
        .route("/cases/{id}/events", post(change))
        .layer(DefaultBodyLimit::max(32 * 1024))
        .layer(Extension(desk))
        .layer(middleware::map_response(private_headers))
}

pub fn customer_routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/public/support/topics", get(topics))
        .nest("/api/protected/support", cases(Desk::Customer))
}

pub fn staff_routes() -> Router<Arc<AppState>> {
    Router::new().nest("/api/protected/admin/support", cases(Desk::Staff))
}

#[derive(Serialize)]
pub(crate) struct Topic {
    pub id: &'static str,
    pub question: &'static str,
    pub answer: &'static str,
    pub href: &'static str,
    pub keywords: &'static [&'static str],
}
pub(crate) const TOPICS: &[Topic] = &[
    Topic {
        id: "find-article",
        question: "怎样找到以前读过的文章？",
        answer: "进入归档（时光轴）按时间浏览，记得标题或关键词时可使用顶部搜索，或直接在对话框里让泠月喵帮你检索文章。",
        href: "/times",
        keywords: &[
            "文章", "以前", "归档", "搜索", "找回", "archive", "article", "search",
        ],
    },
    Topic {
        id: "guestbook",
        question: "留言和私下联系客服有什么区别？",
        answer: "留言板用于公开交流。涉及账号、额度或需要站方私密跟进的问题，可以直接在对话框向泠月喵反馈提交私有工单，或在客服中心跟进。",
        href: "/guestbook",
        keywords: &[
            "留言",
            "私下",
            "公开",
            "私密",
            "guestbook",
            "private",
            "public",
        ],
    },
    Topic {
        id: "follow-ticket",
        question: "提交的问题在哪里看回复与评价？",
        answer: "你可以在泠月喵对话框里直接查询我的工单、补充说明、确认解决并打五星评分，也可以在客服中心「我的咨询与工单」中查看完整记录。",
        href: "/support",
        keywords: &[
            "工单",
            "进度",
            "看回复",
            "查询",
            "评分",
            "ticket",
            "status",
            "replies",
        ],
    },
    Topic {
        id: "quota-reset",
        question: "对话额度用完了怎么申请重置？",
        answer: "登录后可以直接在对话框里让泠月喵查询当前剩余额度并提交重置申请，管理员审批通过或重置后，系统会通过站内通知及时提醒你。",
        href: "/support",
        keywords: &["额度", "重置", "次数", "配额", "quota", "reset", "limit"],
    },
    Topic {
        id: "lingyue-assistant",
        question: "泠月喵助手都能帮我做什么？",
        answer: "泠月喵可以帮你检索和精读站内文章、跳转到任意页面、切换明暗主题与特效、解读当前浏览的页面内容，登录后还可管理收藏、通知、额度和客服工单。",
        href: "/",
        keywords: &[
            "助手",
            "泠月喵",
            "功能",
            "用法",
            "agent",
            "assistant",
            "help",
        ],
    },
    Topic {
        id: "account-login",
        question: "登录后可以使用哪些额外功能？",
        answer: "登录后可收藏文章、查看未读通知与站内信、发表河灯留言、申请对话额度重置，并在对话框中提交和跟踪私有客服工单。",
        href: "/login",
        keywords: &["登录", "账号", "注册", "收藏", "通知", "login", "account"],
    },
];
fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TopicItem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default = "default_true")]
    pub approvable: bool,
    pub question: String,
    pub answer: String,
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub keywords: Vec<String>,
}

fn builtin_topics() -> Vec<TopicItem> {
    TOPICS
        .iter()
        .map(|t| TopicItem {
            id: t.id.to_owned(),
            category: None,
            approvable: false,
            question: t.question.to_owned(),
            answer: t.answer.to_owned(),
            href: t.href.to_owned(),
            keywords: t.keywords.iter().map(|kw| (*kw).to_owned()).collect(),
        })
        .collect()
}

fn parse_extension_topics(
    raw: &str,
    seen_ids: &mut std::collections::HashSet<String>,
) -> Vec<TopicItem> {
    let parsed: Vec<TopicItem> = match serde_json::from_str(raw) {
        Ok(items) => items,
        Err(err) => {
            tracing::warn!(error = %err, "failed to parse SUPPORT_EXTENSIONS_FILE JSON");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for item in parsed {
        let id = item.id.trim().to_owned();
        let question = item.question.trim().to_owned();
        let answer = item.answer.trim().to_owned();
        if id.is_empty()
            || id.chars().count() > 64
            || question.is_empty()
            || question.chars().count() > 200
            || answer.is_empty()
            || answer.chars().count() > 4000
        {
            tracing::warn!(topic_id = %id, "skipping invalid support extension topic");
            continue;
        }
        let category = match normalize_category(item.category.as_deref()) {
            Ok(cat) => cat,
            Err(_) => {
                tracing::warn!(topic_id = %id, "skipping support extension topic with invalid category");
                continue;
            }
        };
        if !seen_ids.insert(id.clone()) {
            tracing::warn!(topic_id = %id, "skipping duplicate support extension topic id");
            continue;
        }
        let href = item.href.trim();
        let clean_href = if href.starts_with('/') && !href.starts_with("//") {
            href.to_owned()
        } else {
            "/support".to_owned()
        };
        let keywords = item
            .keywords
            .into_iter()
            .map(|k| k.trim().to_owned())
            .filter(|k| !k.is_empty() && k.chars().count() <= 40)
            .take(32)
            .collect();
        out.push(TopicItem {
            id,
            approvable: category.is_some() && item.approvable,
            category,
            question,
            answer,
            href: clean_href,
            keywords,
        });
    }
    out
}

pub(crate) async fn load_topics_from_path(path: Option<&std::path::Path>) -> Vec<TopicItem> {
    let mut items = builtin_topics();
    let Some(file_path) = path else {
        return items;
    };
    let raw = match tokio::fs::read_to_string(file_path).await {
        Ok(content) => content,
        Err(err) => {
            tracing::warn!(path = %file_path.display(), error = %err, "unable to read SUPPORT_EXTENSIONS_FILE");
            return items;
        }
    };
    let mut seen: std::collections::HashSet<String> = items.iter().map(|t| t.id.clone()).collect();
    items.extend(parse_extension_topics(&raw, &mut seen));
    items
}

struct CachedTopics {
    path: std::path::PathBuf,
    mtime: Option<std::time::SystemTime>,
    items: Vec<TopicItem>,
}

/// Load built-in support topics merged with optional `SUPPORT_EXTENSIONS_FILE` (cached by mtime).
pub(crate) async fn load_topics() -> Vec<TopicItem> {
    use std::sync::{LazyLock, RwLock};
    static CACHE: LazyLock<RwLock<Option<CachedTopics>>> = LazyLock::new(|| RwLock::new(None));

    let path = std::env::var("SUPPORT_EXTENSIONS_FILE")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from);
    let Some(file_path) = path else {
        return builtin_topics();
    };
    let mtime = tokio::fs::metadata(&file_path)
        .await
        .ok()
        .and_then(|meta| meta.modified().ok());

    if let Ok(guard) = CACHE.read()
        && let Some(cached) = guard.as_ref()
        && cached.path == file_path
        && cached.mtime == mtime
    {
        return cached.items.clone();
    }

    let merged = load_topics_from_path(Some(&file_path)).await;
    if let Ok(mut guard) = CACHE.write() {
        *guard = Some(CachedTopics {
            path: file_path,
            mtime,
            items: merged.clone(),
        });
    }
    merged
}

pub(crate) async fn approvable_categories() -> std::collections::HashSet<String> {
    load_topics()
        .await
        .into_iter()
        .filter(|t| t.approvable)
        .filter_map(|t| t.category)
        .collect()
}

pub(crate) fn case_supports_approval(
    case: &Case,
    approvable_cats: &std::collections::HashSet<String>,
) -> bool {
    case.escalation_mode == "async_chat"
        || case
            .category
            .as_deref()
            .is_some_and(|cat| approvable_cats.contains(cat))
}

pub(crate) fn annotate_case(case: &mut Case, approvable_cats: &std::collections::HashSet<String>) {
    case.supports_approval = case_supports_approval(case, approvable_cats);
}

async fn topics() -> Json<ApiResponse<Vec<TopicItem>>> {
    Json(ApiResponse::success(load_topics().await))
}

async fn list(
    State(s): State<Arc<AppState>>,
    Extension(desk): Extension<Desk>,
    h: HeaderMap,
    Query(w): Query<Window>,
) -> Result<Json<ApiResponse<Page<Case>>>> {
    let uid = user(&s, &h).await?;
    if w.status
        .as_deref()
        .is_some_and(|v| !matches!(v, "waiting_staff" | "waiting_user" | "resolved"))
    {
        return Err(bad("客服状态无效"));
    }
    let mut page = store::list(&s.db, uid, desk, w).await?;
    let cats = approvable_categories().await;
    for item in &mut page.items {
        annotate_case(item, &cats);
    }
    Ok(Json(ApiResponse::success(page)))
}

async fn detail(
    State(s): State<Arc<AppState>>,
    Extension(desk): Extension<Desk>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Query(w): Query<Window>,
) -> Result<Json<ApiResponse<Details>>> {
    let uid = user(&s, &h).await?;
    let mut details = store::detail(&s.db, uid, desk, id, w.before).await?;
    let cats = approvable_categories().await;
    annotate_case(&mut details.case, &cats);
    Ok(Json(ApiResponse::success(details)))
}

async fn open(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Json(mut p): Json<Opening>,
) -> Result<Json<ApiResponse<Case>>> {
    let uid = user(&s, &h).await?;
    let is_staff = ensure_not_muted(&s.db, uid).await?;
    limit_write(uid)?;
    if !is_staff {
        limit_open(uid)?;
    }
    if !matches!(p.kind.as_str(), "question" | "ticket") {
        return Err(bad("请选择咨询或工单"));
    }
    p.subject = bounded(&p.subject, 120, "主题须为 1 至 120 字")?;
    p.body = bounded(&p.body, 4000, "问题描述须为 1 至 4000 字")?;
    p.category = normalize_category(p.category.as_deref())?;
    p.request_id = key(&p.request_id)?;
    let mut case = store::open(&s.db, uid, p, !is_staff).await?;
    let cats = approvable_categories().await;
    annotate_case(&mut case, &cats);
    Ok(Json(ApiResponse::success(case)))
}

async fn change(
    State(s): State<Arc<AppState>>,
    Extension(desk): Extension<Desk>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(mut p): Json<Change>,
) -> Result<Json<ApiResponse<Case>>> {
    let uid = user(&s, &h).await?;
    limit_write(uid)?;
    p.request_id = key(&p.request_id)?;
    if p.version < 1 {
        return Err(bad("缺少记录版本"));
    }
    let (rating, rating_comment) = normalize_rating(p.rating, p.rating_comment.take())?;
    p.rating = rating;
    p.rating_comment = rating_comment;
    if desk.staff() && (p.action == "rate" || p.rating.is_some()) {
        return Err(bad("仅用户本人可提交服务评分"));
    }
    let raw_action = p.action.trim().to_ascii_lowercase();
    let mut outbox_event: Option<&'static str> = None;
    let mut note_text = String::new();
    match raw_action.as_str() {
        "reply" if p.rating.is_none() => {
            p.action = "reply".to_owned();
            p.body = bounded(&p.body, 4000, "回复须为 1 至 4000 字")?;
        }
        "resolve" if p.body.is_empty() => {
            p.action = "resolve".to_owned();
            if desk.staff() {
                outbox_event = Some(crate::routes::v1::domain_events::EV_SUPPORT_CASE_RESOLVED);
            }
            if let Some(score) = p.rating {
                p.body = match p.rating_comment.as_deref() {
                    Some(note) => format!("评分 {score}/5：{note}"),
                    None => format!("评分 {score}/5"),
                };
            }
        }
        "approve" | "reject" if desk.staff() && p.rating.is_none() => {
            let current = store::detail(&s.db, uid, desk, id, None).await?;
            let cats = approvable_categories().await;
            if !case_supports_approval(&current.case, &cats) {
                return Err(bad("普通工单无需审核，请直接回复或标记已解决"));
            }
            let trimmed = p.body.trim();
            if trimmed.chars().count() > 3900 || trimmed.contains('\0') {
                return Err(bad("审核备注须在 3900 字以内"));
            }
            note_text = trimmed.to_owned();
            let prefix = if raw_action == "approve" {
                outbox_event = Some(crate::routes::v1::domain_events::EV_SUPPORT_CASE_APPROVED);
                "批准通过"
            } else {
                outbox_event = Some(crate::routes::v1::domain_events::EV_SUPPORT_CASE_REJECTED);
                "已驳回"
            };
            p.action = "resolve".to_owned();
            p.body = if note_text.is_empty() {
                prefix.to_owned()
            } else {
                format!("{prefix}：{note_text}")
            };
        }
        "rate" if p.body.is_empty() => {
            let Some(score) = p.rating else {
                return Err(bad("请选择 1 至 5 星评分"));
            };
            p.action = "rate".to_owned();
            p.body = match p.rating_comment.as_deref() {
                Some(note) => format!("评分 {score}/5：{note}"),
                None => format!("评分 {score}/5"),
            };
        }
        "escalate" | "reopen" if p.body.is_empty() && p.rating.is_none() => {
            p.action = raw_action.clone();
        }
        _ => return Err(bad("客服操作无效")),
    }
    let mut updated = store::change(&s.db, uid, desk, id, p).await?;
    let cats = approvable_categories().await;
    annotate_case(&mut updated, &cats);
    if desk.staff() {
        if let Some(ev_type) = outbox_event {
            crate::routes::v1::domain_events::record(
                &s.db,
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
        if matches!(raw_action.as_str(), "approve" | "reject") {
            let (title, content) = if raw_action == "approve" {
                let suffix = if note_text.is_empty() {
                    String::new()
                } else {
                    format!(
                        "，备注：{}",
                        crate::routes::v1::public::truncate_chars(&note_text, 200)
                    )
                };
                (
                    "客服工单已审核通过",
                    format!(
                        "你的工单 #{}「{}」已审核通过{}。",
                        updated.id, updated.subject, suffix
                    ),
                )
            } else {
                let suffix = if note_text.is_empty() {
                    String::new()
                } else {
                    format!(
                        "，原因：{}",
                        crate::routes::v1::public::truncate_chars(&note_text, 200)
                    )
                };
                (
                    "客服工单已驳回",
                    format!(
                        "你的工单 #{}「{}」未通过审核{}。",
                        updated.id, updated.subject, suffix
                    ),
                )
            };
            let _ = crate::routes::notice::push_notice_checked(
                &s.db,
                updated.owner_id,
                title,
                Some(content),
                Some("/support".to_owned()),
            )
            .await;
        }
    }
    Ok(Json(ApiResponse::success(updated)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_valid_and_rejects_invalid_categories() {
        assert_eq!(normalize_category(None).ok(), Some(None));
        assert_eq!(normalize_category(Some("   ")).ok(), Some(None));
        assert_eq!(
            normalize_category(Some(" Custom_Key-01 ")).ok(),
            Some(Some("custom_key-01".to_owned()))
        );
        assert!(normalize_category(Some("bad space")).is_err());
        assert!(normalize_category(Some("bad/slash")).is_err());
        assert!(normalize_category(Some(&"a".repeat(49))).is_err());
    }

    #[test]
    fn merges_valid_extensions_and_skips_invalid_or_duplicate_entries() {
        let raw = r#"[
            {
                "id": "custom-ext-1",
                "category": "Demo_Ext",
                "question": "如何申请扩展权限？",
                "answer": "提交对应分类工单即可。",
                "href": "/support",
                "keywords": ["扩展", "权限"]
            },
            {
                "id": "find-article",
                "category": "dup",
                "question": "duplicate builtin id",
                "answer": "should be skipped"
            },
            {
                "id": "bad-cat",
                "category": "invalid/cat",
                "question": "bad cat",
                "answer": "should be skipped"
            }
        ]"#;
        let mut seen: std::collections::HashSet<String> =
            builtin_topics().into_iter().map(|t| t.id).collect();
        let parsed = parse_extension_topics(raw, &mut seen);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "custom-ext-1");
        assert_eq!(parsed[0].category.as_deref(), Some("demo_ext"));
        assert_eq!(parsed[0].href, "/support");
    }

    #[tokio::test]
    async fn missing_extension_file_falls_back_to_builtin_topics() {
        let missing_path = std::path::Path::new("/tmp/nonexistent-saudade-ext-file.json");
        let items = load_topics_from_path(Some(missing_path)).await;
        assert_eq!(items.len(), TOPICS.len());
    }
}
