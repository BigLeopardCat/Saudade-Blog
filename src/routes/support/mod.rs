//! Private customer consultations and the administrator support desk.
pub(crate) mod store;
use crate::{auth_jwt::auth_uid, routes::AppState, utils::ApiResponse};
use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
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
        if self.staff() {
            "staff"
        } else {
            "customer"
        }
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

fn limit_write(uid: i32) -> Result<()> {
    use crate::rate_limiter::LoginRateLimiter;
    use std::sync::LazyLock;
    static WRITES: LazyLock<LoginRateLimiter> = LazyLock::new(|| LoginRateLimiter::new(30, 60, 60));
    WRITES
        .hit("support", &uid.to_string())
        .map_err(|_| Failure(StatusCode::TOO_MANY_REQUESTS, "操作过于频繁，请稍后再试"))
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
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Opening {
    pub(crate) kind: String,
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
    if let Some(r) = rating {
        if !(1..=5).contains(&r) {
            return Err(bad("评分须为 1 至 5 星"));
        }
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
        keywords: &["文章", "以前", "归档", "搜索", "找回", "archive", "article", "search"],
    },
    Topic {
        id: "guestbook",
        question: "留言和私下联系客服有什么区别？",
        answer: "留言板用于公开交流。涉及账号、额度或需要站方私密跟进的问题，可以直接在对话框向泠月喵反馈提交私有工单，或在客服中心跟进。",
        href: "/guestbook",
        keywords: &["留言", "私下", "公开", "私密", "guestbook", "private", "public"],
    },
    Topic {
        id: "follow-ticket",
        question: "提交的问题在哪里看回复与评价？",
        answer: "你可以在泠月喵对话框里直接查询我的工单、补充说明、确认解决并打五星评分，也可以在客服中心「我的咨询与工单」中查看完整记录。",
        href: "/support",
        keywords: &["工单", "进度", "看回复", "查询", "评分", "ticket", "status", "replies"],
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
        keywords: &["助手", "泠月喵", "功能", "用法", "agent", "assistant", "help"],
    },
    Topic {
        id: "account-login",
        question: "登录后可以使用哪些额外功能？",
        answer: "登录后可收藏文章、查看未读通知与站内信、发表河灯留言、申请对话额度重置，并在对话框中提交和跟踪私有客服工单。",
        href: "/login",
        keywords: &["登录", "账号", "注册", "收藏", "通知", "login", "account"],
    },
];
async fn topics() -> Json<ApiResponse<&'static [Topic]>> {
    Json(ApiResponse::success(TOPICS))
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
    Ok(Json(ApiResponse::success(
        store::list(&s.db, uid, desk, w).await?,
    )))
}

async fn detail(
    State(s): State<Arc<AppState>>,
    Extension(desk): Extension<Desk>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Query(w): Query<Window>,
) -> Result<Json<ApiResponse<Details>>> {
    let uid = user(&s, &h).await?;
    Ok(Json(ApiResponse::success(
        store::detail(&s.db, uid, desk, id, w.before).await?,
    )))
}

async fn open(
    State(s): State<Arc<AppState>>,
    h: HeaderMap,
    Json(mut p): Json<Opening>,
) -> Result<Json<ApiResponse<Case>>> {
    let uid = user(&s, &h).await?;
    limit_write(uid)?;
    if !matches!(p.kind.as_str(), "question" | "ticket") {
        return Err(bad("请选择咨询或工单"));
    }
    p.subject = bounded(&p.subject, 120, "主题须为 1 至 120 字")?;
    p.body = bounded(&p.body, 4000, "问题描述须为 1 至 4000 字")?;
    p.request_id = key(&p.request_id)?;
    Ok(Json(ApiResponse::success(
        store::open(&s.db, uid, p).await?,
    )))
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
    match p.action.as_str() {
        "reply" if p.rating.is_none() => {
            p.body = bounded(&p.body, 4000, "回复须为 1 至 4000 字")?;
        }
        "resolve" if p.body.is_empty() => {
            if let Some(score) = p.rating {
                p.body = match p.rating_comment.as_deref() {
                    Some(note) => format!("评分 {score}/5：{note}"),
                    None => format!("评分 {score}/5"),
                };
            }
        }
        "rate" if p.body.is_empty() => {
            let Some(score) = p.rating else {
                return Err(bad("请选择 1 至 5 星评分"));
            };
            p.body = match p.rating_comment.as_deref() {
                Some(note) => format!("评分 {score}/5：{note}"),
                None => format!("评分 {score}/5"),
            };
        }
        "escalate" | "reopen" if p.body.is_empty() && p.rating.is_none() => {}
        _ => return Err(bad("客服操作无效")),
    }
    Ok(Json(ApiResponse::success(
        store::change(&s.db, uid, desk, id, p).await?,
    )))
}
