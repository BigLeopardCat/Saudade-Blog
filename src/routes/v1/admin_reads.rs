//! Admin aggregated read endpoints (`/api/v1/admin/*`).

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use sea_orm::{
    sea_query::{extension::postgres::PgExpr, Expr},
    ColumnTrait, Condition, DatabaseBackend, EntityTrait, FromQueryResult, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, Statement,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{
    authz,
    entity::{
        announcement, category, dashboard_todo, note, note_comment, quota_request, talk, user,
    },
    routes::{notes::public_condition, quota as quota_route, AppState},
};

use super::{
    auth::require_admin,
    envelope,
    public::{
        apply_article_search_filter, apply_article_tag_filter, build_card,
        build_card_from_summary, extract_headings, like_pattern, load_article_stats,
        load_article_tags, load_category_names, select_article_summary, ArticleCard,
        ArticleHeading, ArticleSummaryRow,
    },
};

#[derive(Default, Deserialize)]
pub struct OverviewQuery {
    pub days: Option<i64>,
}

#[derive(FromQueryResult)]
struct CountSum {
    total: i64,
}

#[derive(FromQueryResult)]
struct SupportOverviewStats {
    pending_cases: i64,
    rated_count: i64,
    avg_rating: Option<f64>,
}

#[derive(Serialize)]
pub struct AdminOverview {
    pub days: i64,
    pub articles_total: i64,
    pub articles_public: i64,
    pub articles_draft: i64,
    pub recent_views: i64,
    pub pending_comments: i64,
    pub pending_guestbook: i64,
    pub pending_quota_requests: i64,
    pub pending_support_cases: i64,
    pub avg_support_rating: Option<f64>,
    pub rated_support_count: i64,
    pub accounts_total: i64,
    pub open_todos: i64,
}

/// `GET /api/v1/admin/overview`
pub async fn overview(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<OverviewQuery>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let days = query.days.unwrap_or(7).clamp(1, 90);

    let (
        articles_total_res,
        articles_public_res,
        recent_views_res,
        pending_comments_res,
        pending_guestbook_res,
        accounts_total_res,
        open_todos_res,
        pending_quota_requests,
        support_stats_res,
    ) = tokio::join!(
        note::Entity::find()
            .filter(note::Column::DraftOf.is_null())
            .count(&state.db),
        note::Entity::find()
            .filter(public_condition())
            .count(&state.db),
        CountSum::find_by_statement(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT COALESCE(SUM(cnt), 0)::bigint AS total FROM note_view \
             WHERE view_date >= (CURRENT_DATE - ($1::int - 1))",
            vec![(days as i32).into()],
        ))
        .one(&state.db),
        note_comment::Entity::find()
            .filter(note_comment::Column::Approved.eq(0))
            .filter(note_comment::Column::IsDeleted.eq(0))
            .count(&state.db),
        talk::Entity::find()
            .filter(talk::Column::Src.eq("board"))
            .filter(talk::Column::Approved.eq(0))
            .count(&state.db),
        user::Entity::find().count(&state.db),
        dashboard_todo::Entity::find()
            .filter(dashboard_todo::Column::UserId.eq(actor.id))
            .filter(dashboard_todo::Column::Done.eq(false))
            .count(&state.db),
        quota_route::quota_pending_count(&state.db),
        SupportOverviewStats::find_by_statement(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT \
           COUNT(*) FILTER (WHERE status = 'waiting_staff')::bigint AS pending_cases, \
           COUNT(*) FILTER (WHERE rating IS NOT NULL)::bigint AS rated_count, \
           ROUND(AVG(rating)::numeric, 2)::double precision AS avg_rating \
         FROM support_case",
            vec![],
        ))
        .one(&state.db),
    );

    let articles_total = match articles_total_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_overview_articles", &e),
    };
    let articles_public = match articles_public_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_overview_public", &e),
    };
    let articles_draft = (articles_total - articles_public).max(0);
    let recent_views = match recent_views_res {
        Ok(Some(r)) => r.total,
        Ok(None) => 0,
        Err(e) => return envelope::db_err("v1_admin_overview_views", &e),
    };
    let pending_comments = match pending_comments_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_overview_comments", &e),
    };
    let pending_guestbook = match pending_guestbook_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_overview_guestbook", &e),
    };
    let accounts_total = match accounts_total_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_overview_accounts", &e),
    };
    let open_todos = match open_todos_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_overview_todos", &e),
    };
    let support_stats = match support_stats_res {
        Ok(Some(s)) => s,
        Ok(None) => SupportOverviewStats {
            pending_cases: 0,
            rated_count: 0,
            avg_rating: None,
        },
        Err(e) => return envelope::db_err("v1_admin_overview_support", &e),
    };

    envelope::ok(AdminOverview {
        days,
        articles_total,
        articles_public,
        articles_draft,
        recent_views,
        pending_comments,
        pending_guestbook,
        pending_quota_requests,
        pending_support_cases: support_stats.pending_cases,
        avg_support_rating: support_stats.avg_rating,
        rated_support_count: support_stats.rated_count,
        accounts_total,
        open_todos,
    })
}

#[derive(Default, Deserialize)]
pub struct AdminArticlesQuery {
    pub q: Option<String>,
    pub status: Option<String>,
    pub category_id: Option<i32>,
    pub tag: Option<String>,
    pub sort: Option<String>,
    pub max_views: Option<i64>,
    pub page: Option<u64>,
    pub page_size: Option<u64>,
}

#[derive(Serialize)]
pub struct AdminArticleCard {
    #[serde(flatten)]
    pub card: ArticleCard,
    pub status: Option<String>,
    pub is_public: bool,
    pub has_cover: bool,
}

/// `GET /api/v1/admin/articles`
pub async fn list_articles(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<AdminArticlesQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(20).clamp(1, 100);
    let sort = query.sort.as_deref().unwrap_or("updated");

    let mut select = note::Entity::find().filter(note::Column::DraftOf.is_null());
    if let Some(cid) = query.category_id {
        select = select.filter(note::Column::CategoryId.eq(cid));
    }
    if let Some(status) = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match status {
            "public" | "published" => select = select.filter(public_condition()),
            "private" => select = select.filter(note::Column::Status.eq("private")),
            "draft" => select = select.filter(note::Column::Status.eq("draft")),
            _ => {}
        }
    }
    if let Some(tag) = query
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        select = apply_article_tag_filter(select, tag);
    }
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        select = apply_article_search_filter(select, q);
    }
    if let Some(max_v) = query.max_views {
        if max_v < 0 {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_max_views",
                "max_views 不能小于 0",
            );
        }
        select = select.filter(Expr::cust_with_values(
            "COALESCE((SELECT SUM(cnt) FROM note_view WHERE note_view.note_id = note.id), 0) <= $1",
            [sea_orm::Value::BigInt(Some(max_v))],
        ));
    }

    let ordered = match sort {
        "latest" => select_article_summary(select.clone())
            .order_by_desc(note::Column::CreatedAt)
            .order_by_desc(note::Column::Id),
        "oldest" => select_article_summary(select.clone())
            .order_by_asc(note::Column::CreatedAt)
            .order_by_asc(note::Column::Id),
        "views" => select_article_summary(select.clone())
            .order_by(
                Expr::cust(
                    "COALESCE((SELECT SUM(cnt) FROM note_view WHERE note_view.note_id = note.id), 0)",
                ),
                sea_orm::Order::Desc,
            )
            .order_by_desc(note::Column::UpdatedAt)
            .order_by_desc(note::Column::Id),
        "views_asc" => select_article_summary(select.clone())
            .order_by(
                Expr::cust(
                    "COALESCE((SELECT SUM(cnt) FROM note_view WHERE note_view.note_id = note.id), 0)",
                ),
                sea_orm::Order::Asc,
            )
            .order_by_desc(note::Column::UpdatedAt)
            .order_by_desc(note::Column::Id),
        "likes" => select_article_summary(select.clone())
            .order_by(
                Expr::cust(
                    "COALESCE((SELECT COUNT(*) FROM note_like WHERE note_like.note_id = note.id), 0)",
                ),
                sea_orm::Order::Desc,
            )
            .order_by_desc(note::Column::UpdatedAt)
            .order_by_desc(note::Column::Id),
        "likes_asc" => select_article_summary(select.clone())
            .order_by(
                Expr::cust(
                    "COALESCE((SELECT COUNT(*) FROM note_like WHERE note_like.note_id = note.id), 0)",
                ),
                sea_orm::Order::Asc,
            )
            .order_by_desc(note::Column::UpdatedAt)
            .order_by_desc(note::Column::Id),
        _ => select_article_summary(select.clone())
            .order_by_desc(note::Column::UpdatedAt)
            .order_by_desc(note::Column::Id),
    };

    let (total_res, rows_res) = tokio::join!(
        select.clone().count(&state.db),
        ordered
            .offset((page - 1) * page_size)
            .limit(page_size)
            .into_model::<ArticleSummaryRow>()
            .all(&state.db),
    );
    let total = match total_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_articles_count", &e),
    };
    let rows = match rows_res {
        Ok(r) => r,
        Err(e) => return envelope::db_err("v1_admin_articles_list", &e),
    };

    let ids: Vec<i32> = rows.iter().map(|n| n.id).collect();
    let cat_ids: Vec<i32> = rows
        .iter()
        .filter_map(|n| n.category_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let (tag_res, stats_res, cat_res) = tokio::join!(
        load_article_tags(&state.db, &ids),
        load_article_stats(&state.db, &ids),
        load_category_names(&state.db, &cat_ids),
    );
    let tag_map = match tag_res {
        Ok(m) => m,
        Err(e) => return envelope::db_err("v1_admin_articles_tags", &e),
    };
    let stats_map = match stats_res {
        Ok(m) => m,
        Err(e) => return envelope::db_err("v1_admin_articles_stats", &e),
    };
    let cat_map = match cat_res {
        Ok(m) => m,
        Err(e) => return envelope::db_err("v1_admin_articles_cats", &e),
    };

    let items: Vec<AdminArticleCard> = rows
        .iter()
        .map(|row| AdminArticleCard {
            card: build_card_from_summary(row, &cat_map, &tag_map, &stats_map),
            status: row.status.clone(),
            is_public: row.is_public,
            has_cover: row.has_cover,
        })
        .collect();
    envelope::ok_paged(items, total, page, page_size)
}

#[derive(Serialize)]
pub struct AdminArticleDetail {
    #[serde(flatten)]
    pub card: ArticleCard,
    pub status: Option<String>,
    pub is_public: bool,
    pub description: Option<String>,
    pub content: String,
    pub headings: Vec<ArticleHeading>,
    pub editor_url: String,
}

/// `GET /api/v1/admin/articles/{id}`
pub async fn get_article(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<i32>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    if id <= 0 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_article_id",
            "文章编号无效",
        );
    }
    let Some(row) = (match note::Entity::find_by_id(id)
        .filter(note::Column::DraftOf.is_null())
        .one(&state.db)
        .await
    {
        Ok(r) => r,
        Err(e) => return envelope::db_err("v1_admin_article_get", &e),
    }) else {
        return envelope::err(StatusCode::NOT_FOUND, "article_not_found", "未找到该文章");
    };

    let ids = [row.id];
    let tag_map = match load_article_tags(&state.db, &ids).await {
        Ok(m) => m,
        Err(e) => return envelope::db_err("v1_admin_article_tags", &e),
    };
    let stats_map = match load_article_stats(&state.db, &ids).await {
        Ok(m) => m,
        Err(e) => return envelope::db_err("v1_admin_article_stats", &e),
    };
    let cat_map: HashMap<i32, String> = match row.category_id {
        Some(cid) => match category::Entity::find_by_id(cid).one(&state.db).await {
            Ok(Some(c)) => HashMap::from([(c.id, c.name)]),
            Ok(None) => HashMap::new(),
            Err(e) => return envelope::db_err("v1_admin_article_cat", &e),
        },
        None => HashMap::new(),
    };

    let card = build_card(&row, &cat_map, &tag_map, &stats_map);
    let headings = extract_headings(&row.content);
    let editor_url = format!("/dashboard/notes/newnote/{}", row.id);
    envelope::ok(AdminArticleDetail {
        card,
        status: row.status,
        is_public: row.is_public,
        description: row.description,
        content: row.content,
        headings,
        editor_url,
    })
}

#[derive(Default, Deserialize)]
pub struct ModerationQuery {
    pub resource: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub before: Option<i32>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct ModerationItem {
    pub id: i32,
    pub resource: &'static str,
    pub target_id: Option<i32>,
    pub user_id: i32,
    pub content: String,
    pub approved: i16,
    pub created_at: String,
}

/// `GET /api/v1/admin/moderation`
pub async fn list_moderation(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<ModerationQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let resource = query.resource.as_deref().unwrap_or("guestbook");
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let status_code: Option<i32> = match query.status.as_deref() {
        Some("pending") => Some(0),
        Some("approved") => Some(1),
        Some("rejected") => Some(2),
        _ => None,
    };
    let keyword = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if resource == "comment" {
        let mut base = note_comment::Entity::find().filter(note_comment::Column::IsDeleted.eq(0));
        if let Some(code) = status_code {
            base = base.filter(note_comment::Column::Approved.eq(code));
        }
        if let Some(kw) = keyword {
            let pat = like_pattern(kw);
            base = base.filter(Expr::col(note_comment::Column::Content).ilike(&pat));
        }
        let mut paged = base.clone();
        if let Some(before_id) = query.before.filter(|&v| v > 0) {
            paged = paged.filter(note_comment::Column::Id.lt(before_id));
        }
        let (total_res, rows_res) = tokio::join!(
            base.count(&state.db),
            paged
                .order_by_desc(note_comment::Column::Id)
                .limit(limit)
                .all(&state.db),
        );
        let total = match total_res {
            Ok(c) => c as i64,
            Err(e) => return envelope::db_err("v1_admin_mod_comments_count", &e),
        };
        match rows_res {
            Ok(rows) => envelope::ok_with_meta(
                rows.into_iter()
                    .map(|c| ModerationItem {
                        id: c.id,
                        resource: "comment",
                        target_id: Some(c.note_id),
                        user_id: c.user_id,
                        content: c.content,
                        approved: c.approved,
                        created_at: c.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                    })
                    .collect::<Vec<_>>(),
                envelope::V1Meta {
                    total: Some(total),
                    page_size: Some(limit),
                    ..Default::default()
                },
            ),
            Err(e) => envelope::db_err("v1_admin_mod_comments", &e),
        }
    } else {
        let mut base = talk::Entity::find().filter(talk::Column::Src.eq("board"));
        if let Some(code) = status_code {
            base = base.filter(talk::Column::Approved.eq(code));
        }
        if let Some(kw) = keyword {
            let pat = like_pattern(kw);
            base = base.filter(Expr::col(talk::Column::Content).ilike(&pat));
        }
        let mut paged = base.clone();
        if let Some(before_id) = query.before.filter(|&v| v > 0) {
            paged = paged.filter(talk::Column::Id.lt(before_id));
        }
        let (total_res, rows_res) = tokio::join!(
            base.count(&state.db),
            paged
                .order_by_desc(talk::Column::Id)
                .limit(limit)
                .all(&state.db),
        );
        let total = match total_res {
            Ok(c) => c as i64,
            Err(e) => return envelope::db_err("v1_admin_mod_guestbook_count", &e),
        };
        match rows_res {
            Ok(rows) => envelope::ok_with_meta(
                rows.into_iter()
                    .map(|t| ModerationItem {
                        id: t.id,
                        resource: "guestbook",
                        target_id: None,
                        user_id: t.user_id,
                        content: t.content,
                        approved: t.approved,
                        created_at: t.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                    })
                    .collect::<Vec<_>>(),
                envelope::V1Meta {
                    total: Some(total),
                    page_size: Some(limit),
                    ..Default::default()
                },
            ),
            Err(e) => envelope::db_err("v1_admin_mod_guestbook", &e),
        }
    }
}

#[derive(Default, Deserialize)]
pub struct AccountsQuery {
    pub q: Option<String>,
    pub role: Option<String>,
    pub before: Option<i32>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct AccountDto {
    pub id: i32,
    pub username: String,
    pub nickname: String,
    pub role: String,
    pub status: i16,
    pub muted_until: Option<String>,
    pub chat_quota_used: i32,
    pub chat_quota_limit: i32,
}

#[derive(FromQueryResult)]
struct AccountRowProjection {
    id: i32,
    username: String,
    nickname: Option<String>,
    role: String,
    status: i16,
    muted_until: Option<chrono::NaiveDateTime>,
    chat_quota_used: i32,
}

/// `GET /api/v1/admin/accounts`
pub async fn list_accounts(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<AccountsQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let listable_roles: Vec<&str> = authz::KNOWN_ROLES
        .into_iter()
        .filter(|role| authz::is_listable_role(role))
        .collect();
    let mut base = user::Entity::find()
        .select_only()
        .column(user::Column::Id)
        .column(user::Column::Username)
        .column(user::Column::Nickname)
        .column(user::Column::Role)
        .column(user::Column::Status)
        .column(user::Column::MutedUntil)
        .column(user::Column::ChatQuotaUsed)
        .filter(user::Column::Role.is_in(listable_roles));
    if let Some(role) = query
        .role
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        base = base.filter(user::Column::Role.eq(role));
    }
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = like_pattern(q);
        base = base.filter(
            Condition::any()
                .add(Expr::col(user::Column::Username).ilike(&pat))
                .add(Expr::col(user::Column::Nickname).ilike(&pat)),
        );
    }
    let mut paged = base.clone();
    if let Some(before_id) = query.before.filter(|&v| v > 0) {
        paged = paged.filter(user::Column::Id.lt(before_id));
    }
    let (total_res, rows_res) = tokio::join!(
        base.count(&state.db),
        paged
            .order_by_desc(user::Column::Id)
            .limit(limit)
            .into_model::<AccountRowProjection>()
            .all(&state.db),
    );
    let total = match total_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_accounts_count", &e),
    };
    match rows_res {
        Ok(rows) => envelope::ok_with_meta(
            rows.into_iter()
                .map(|u| {
                    let chat_quota_limit = quota_route::limit_of(&u.role);
                    AccountDto {
                        id: u.id,
                        username: u.username,
                        nickname: u.nickname.unwrap_or_default(),
                        role: u.role,
                        status: u.status,
                        muted_until: u
                            .muted_until
                            .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
                        chat_quota_used: u.chat_quota_used,
                        chat_quota_limit,
                    }
                })
                .collect::<Vec<_>>(),
            envelope::V1Meta {
                total: Some(total),
                page_size: Some(limit),
                ..Default::default()
            },
        ),
        Err(e) => envelope::db_err("v1_admin_accounts", &e),
    }
}

#[derive(Default, Deserialize)]
pub struct TodosQuery {
    pub q: Option<String>,
    pub include_done: Option<bool>,
    pub before: Option<i32>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct TodoDto {
    pub id: i32,
    pub text: String,
    pub done: bool,
    pub due_date: Option<String>,
    pub updated_at: String,
}

/// `GET /api/v1/admin/todos`
pub async fn list_todos(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<TodosQuery>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let mut base =
        dashboard_todo::Entity::find().filter(dashboard_todo::Column::UserId.eq(actor.id));
    if !query.include_done.unwrap_or(false) {
        base = base.filter(dashboard_todo::Column::Done.eq(false));
    }
    if let Some(kw) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = like_pattern(kw);
        base = base.filter(Expr::col(dashboard_todo::Column::Text).ilike(&pat));
    }
    let mut paged = base.clone();
    if let Some(before_id) = query.before.filter(|&v| v > 0) {
        paged = paged.filter(dashboard_todo::Column::Id.lt(before_id));
    }
    let (total_res, rows_res) = tokio::join!(
        base.count(&state.db),
        paged
            .order_by_asc(dashboard_todo::Column::Done)
            .order_by_asc(dashboard_todo::Column::SortOrder)
            .order_by_desc(dashboard_todo::Column::Id)
            .limit(limit)
            .all(&state.db),
    );
    let total = match total_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_todos_count", &e),
    };
    match rows_res {
        Ok(rows) => envelope::ok_with_meta(
            rows.into_iter()
                .map(|t| TodoDto {
                    id: t.id,
                    text: t.text,
                    done: t.done,
                    due_date: t.due_date.map(|d| d.format("%Y-%m-%d").to_string()),
                    updated_at: t.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                })
                .collect::<Vec<_>>(),
            envelope::V1Meta {
                total: Some(total),
                page_size: Some(limit),
                ..Default::default()
            },
        ),
        Err(e) => envelope::db_err("v1_admin_todos", &e),
    }
}

#[derive(Default, Deserialize)]
pub struct LimitQuery {
    pub q: Option<String>,
    pub before: Option<i32>,
    pub limit: Option<u64>,
}

#[derive(Default, Deserialize)]
pub struct QuotaRequestsQuery {
    pub status: Option<String>,
    pub before: Option<i32>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct AdminQuotaRequestDto {
    pub id: i32,
    pub user_id: i32,
    pub username: String,
    pub nickname: String,
    pub account_exists: bool,
    pub used: i32,
    pub limit: i32,
    pub reason: Option<String>,
    pub status: i16,
    pub note: Option<String>,
    pub created_at: String,
    pub handled_at: Option<String>,
}

/// `GET /api/v1/admin/quota-requests`
pub async fn list_quota_requests(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<QuotaRequestsQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let status_code: Option<i16> = match query.status.as_deref().map(str::trim) {
        Some("pending") | None | Some("") => Some(quota_route::STATUS_PENDING),
        Some("approved") => Some(quota_route::STATUS_APPROVED),
        Some("rejected") => Some(quota_route::STATUS_REJECTED),
        Some("all") => None,
        Some(_) => {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_quota_status",
                "状态仅支持 pending、approved、rejected、all",
            );
        }
    };
    let mut base = quota_request::Entity::find();
    if let Some(code) = status_code {
        base = base.filter(quota_request::Column::Status.eq(code));
    }
    let mut paged = base.clone();
    if let Some(before_id) = query.before.filter(|&v| v > 0) {
        paged = paged.filter(quota_request::Column::Id.lt(before_id));
    }
    let (total_res, rows_res) = tokio::join!(
        base.count(&state.db),
        paged
            .order_by_desc(quota_request::Column::Id)
            .limit(limit)
            .all(&state.db),
    );
    let total = match total_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_quota_requests_count", &e),
    };
    let rows = match rows_res {
        Ok(r) => r,
        Err(e) => return envelope::db_err("v1_admin_quota_requests", &e),
    };
    let mut uids: Vec<i32> = rows.iter().map(|r| r.user_id).collect();
    uids.sort_unstable();
    uids.dedup();
    let umap: HashMap<i32, (String, String, i32, String)> = if uids.is_empty() {
        HashMap::new()
    } else {
        match user::Entity::find()
            .select_only()
            .column(user::Column::Id)
            .column(user::Column::Username)
            .column(user::Column::Nickname)
            .column(user::Column::ChatQuotaUsed)
            .column(user::Column::Role)
            .filter(user::Column::Id.is_in(uids))
            .into_tuple::<(i32, String, String, i32, String)>()
            .all(&state.db)
            .await
        {
            Ok(users) => users
                .into_iter()
                .map(|(id, username, nickname, used, role)| (id, (username, nickname, used, role)))
                .collect(),
            Err(e) => return envelope::db_err("v1_admin_quota_accounts", &e),
        }
    };
    let items: Vec<AdminQuotaRequestDto> = rows
        .into_iter()
        .map(|r| {
            let u = umap.get(&r.user_id);
            AdminQuotaRequestDto {
                id: r.id,
                user_id: r.user_id,
                account_exists: u.is_some(),
                username: u.map(|x| x.0.clone()).unwrap_or_default(),
                nickname: u.map(|x| x.1.clone()).unwrap_or_default(),
                used: u.map(|x| x.2).unwrap_or(0),
                limit: u.map(|x| quota_route::limit_of(&x.3)).unwrap_or(0),
                reason: r.reason,
                status: r.status,
                note: r.note,
                created_at: r.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                handled_at: r
                    .handled_at
                    .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
            }
        })
        .collect();
    envelope::ok_with_meta(
        items,
        envelope::V1Meta {
            total: Some(total),
            page_size: Some(limit),
            ..Default::default()
        },
    )
}

/// `GET /api/v1/admin/announcements`
pub async fn list_announcements(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<LimitQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let mut base = announcement::Entity::find();
    if let Some(kw) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = like_pattern(kw);
        base = base.filter(
            Condition::any()
                .add(Expr::col(announcement::Column::Title).ilike(&pat))
                .add(Expr::col(announcement::Column::Content).ilike(&pat)),
        );
    }
    let mut paged = base.clone();
    if let Some(before_id) = query.before.filter(|&v| v > 0) {
        paged = paged.filter(announcement::Column::Id.lt(before_id));
    }
    let (total_res, rows_res) = tokio::join!(
        base.count(&state.db),
        paged
            .order_by_desc(announcement::Column::Id)
            .limit(limit)
            .all(&state.db),
    );
    let total = match total_res {
        Ok(c) => c as i64,
        Err(e) => return envelope::db_err("v1_admin_announcements_count", &e),
    };
    match rows_res {
        Ok(rows) => envelope::ok_with_meta(
            rows.into_iter()
                .map(|a| super::public::AnnouncementItem {
                    id: a.id,
                    title: a.title,
                    content: a.content,
                    created_at: a
                        .created_at
                        .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
                })
                .collect::<Vec<_>>(),
            envelope::V1Meta {
                total: Some(total),
                page_size: Some(limit),
                ..Default::default()
            },
        ),
        Err(e) => envelope::db_err("v1_admin_announcements", &e),
    }
}

/// `GET /api/v1/admin/diagnostics` — Blog host CPU/memory/disk/uptime & service readiness.
pub async fn diagnostics(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    match crate::routes::diagnostics::collect(&state).await {
        Ok(snapshot) => {
            let mut resp = envelope::ok(snapshot);
            resp.headers_mut().insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("no-store"),
            );
            resp
        }
        Err((status, reason)) => {
            envelope::err(status, reason, "服务器诊断指标暂不可用，请稍后重试")
        }
    }
}

#[derive(Default, Deserialize)]
pub struct ReportQuery {
    pub kind: Option<String>,
    pub limit: Option<usize>,
}

/// `GET /api/v1/admin/reports?kind=users|notes|daily|week|month|year&limit=N`
pub async fn reports(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<ReportQuery>,
) -> Response {
    if let Err(resp) = require_admin(&state.db, &headers).await {
        return *resp;
    }
    let kind = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("notes")
        .to_ascii_lowercase();
    match kind.as_str() {
        "users" => {
            let axum::Json(res) = crate::routes::stats::user_stats(State(Arc::clone(&state))).await;
            if res.code == 200 {
                envelope::ok(res.data)
            } else {
                envelope::err(
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    "report_unavailable",
                    res.message,
                )
            }
        }
        "notes" | "daily" => {
            let axum::Json(res) =
                crate::routes::note_stats::note_report(State(Arc::clone(&state))).await;
            if res.code == 200 {
                envelope::ok(res.data)
            } else {
                envelope::err(
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    "report_unavailable",
                    res.message,
                )
            }
        }
        "week" | "month" | "year" => {
            let mut params = HashMap::new();
            params.insert("kind".to_owned(), kind);
            if let Some(limit) = query.limit {
                params.insert("limit".to_owned(), limit.to_string());
            }
            let axum::Json(res) = crate::routes::note_stats::note_period_report(
                State(Arc::clone(&state)),
                Query(params),
            )
            .await;
            if res.code == 200 {
                envelope::ok(res.data)
            } else {
                envelope::err(
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    "report_unavailable",
                    res.message,
                )
            }
        }
        _ => envelope::err(
            axum::http::StatusCode::BAD_REQUEST,
            "invalid_report_kind",
            "报表类型仅支持 users、notes、daily、week、month、year",
        ),
    }
}
