//! Unified aggregated public read endpoints (`/api/v1/public/*`).
//!
//! Each article response embeds category, tags, engagement counters, and a short summary
//! so the Agent can answer typical visitor queries in 1 tool call instead of N+1 rounds.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
};
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use sea_orm::{
    sea_query::{extension::postgres::PgExpr, Expr},
    ColumnTrait, Condition, ConnectionTrait, DatabaseBackend, DbErr, EntityTrait, FromQueryResult,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Statement,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{
    entity::{announcement, category, note, note_tag, tag_one, tag_two, talk, web_info},
    routes::{notes::public_condition, AppState},
};

use super::envelope;

#[derive(Debug, Clone, Serialize)]
pub struct CategoryRef {
    pub id: i32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ArticleStats {
    pub views: i64,
    pub likes: i64,
    pub favorites: i64,
    pub comments: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArticleCard {
    pub id: i32,
    pub title: String,
    pub summary: String,
    pub url: String,
    pub category: Option<CategoryRef>,
    pub tags: Vec<String>,
    pub is_top: bool,
    pub stats: ArticleStats,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArticleHeading {
    pub level: u8,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArticleDetail {
    #[serde(flatten)]
    pub card: ArticleCard,
    pub content: String,
    pub headings: Vec<ArticleHeading>,
}

#[derive(Default, Deserialize)]
pub struct PublicArticlesQuery {
    pub q: Option<String>,
    pub ids: Option<String>,
    pub category_id: Option<i32>,
    pub tag: Option<String>,
    pub sort: Option<String>,
    pub max_views: Option<i64>,
    pub min_views: Option<i64>,
    pub top_only: Option<bool>,
    pub page: Option<u64>,
    pub page_size: Option<u64>,
}

/// Produce a concise summary from explicit `description` or the first 240 visible chars of body.
pub fn article_summary(description: &Option<String>, content: &str) -> String {
    if let Some(desc) = description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return truncate_chars(desc, 240);
    }
    let compact: String = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("```") && !l.starts_with('#'))
        .collect::<Vec<_>>()
        .join(" ");
    truncate_chars(&compact, 240)
}

pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

/// Parse Markdown headings using `pulldown-cmark` so long-article navigation uses real headings.
pub fn extract_headings(markdown: &str) -> Vec<ArticleHeading> {
    let mut headings = Vec::new();
    let mut current_level: Option<u8> = None;
    let mut buf = String::new();

    for event in Parser::new(markdown) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                current_level = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
                buf.clear();
            }
            Event::Text(text) | Event::Code(text) if current_level.is_some() => {
                buf.push_str(&text);
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(level) = current_level.take() {
                    let title = buf.trim().to_owned();
                    if !title.is_empty() {
                        headings.push(ArticleHeading { level, title });
                    }
                }
                buf.clear();
            }
            _ => {}
        }
    }
    headings
}

#[derive(FromQueryResult)]
struct TagNameRow {
    note_id: i32,
    tag_name: Option<String>,
}

/// Batch-load tag names for a slice of article IDs in a single SQL query.
pub async fn load_article_tags<C: ConnectionTrait>(
    db: &C,
    note_ids: &[i32],
) -> Result<HashMap<i32, Vec<String>>, DbErr> {
    let mut map: HashMap<i32, Vec<String>> = HashMap::new();
    if note_ids.is_empty() {
        return Ok(map);
    }
    let slots = (1..=note_ids.len())
        .map(|i| format!("${i}::integer"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT nt.note_id, COALESCE(t1.name, t2.name) AS tag_name \
         FROM note_tag nt \
         LEFT JOIN tag_one t1 ON nt.tag_one_id = t1.id \
         LEFT JOIN tag_two t2 ON nt.tag_two_id = t2.id \
         WHERE nt.note_id IN ({slots}) \
         ORDER BY nt.note_id, nt.seq"
    );
    let rows = TagNameRow::find_by_statement(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql,
        note_ids.iter().copied().map(Into::into).collect::<Vec<_>>(),
    ))
    .all(db)
    .await?;

    for row in rows {
        if let Some(name) = row.tag_name {
            let entry = map.entry(row.note_id).or_default();
            if !entry.contains(&name) {
                entry.push(name);
            }
        }
    }
    Ok(map)
}

#[derive(FromQueryResult)]
struct StatsRow {
    note_id: i32,
    views: i64,
    likes: i64,
    favorites: i64,
    comments: i64,
}

/// Batch-load engagement counters for a slice of article IDs in a single SQL query.
pub async fn load_article_stats<C: ConnectionTrait>(
    db: &C,
    note_ids: &[i32],
) -> Result<HashMap<i32, ArticleStats>, DbErr> {
    let mut map = HashMap::new();
    if note_ids.is_empty() {
        return Ok(map);
    }
    let slots = (1..=note_ids.len())
        .map(|i| format!("(${i}::integer)"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "WITH req(note_id) AS (VALUES {slots}) \
         SELECT req.note_id, \
                COALESCE(v.cnt, 0)::bigint AS views, \
                COALESCE(l.cnt, 0)::bigint AS likes, \
                COALESCE(f.cnt, 0)::bigint AS favorites, \
                COALESCE(c.cnt, 0)::bigint AS comments \
         FROM req \
         LEFT JOIN (SELECT note_id, SUM(cnt) AS cnt FROM note_view WHERE note_id IN (SELECT note_id FROM req) GROUP BY note_id) v ON v.note_id = req.note_id \
         LEFT JOIN (SELECT note_id, COUNT(*) AS cnt FROM note_like WHERE note_id IN (SELECT note_id FROM req) GROUP BY note_id) l ON l.note_id = req.note_id \
         LEFT JOIN (SELECT note_id, COUNT(*) AS cnt FROM user_favorite WHERE note_id IN (SELECT note_id FROM req) GROUP BY note_id) f ON f.note_id = req.note_id \
         LEFT JOIN (SELECT note_id, COUNT(*) AS cnt FROM note_comment WHERE approved = 1 AND is_deleted = 0 AND note_id IN (SELECT note_id FROM req) GROUP BY note_id) c ON c.note_id = req.note_id"
    );
    let rows = StatsRow::find_by_statement(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql,
        note_ids.iter().copied().map(Into::into).collect::<Vec<_>>(),
    ))
    .all(db)
    .await?;

    for row in rows {
        map.insert(
            row.note_id,
            ArticleStats {
                views: row.views,
                likes: row.likes,
                favorites: row.favorites,
                comments: row.comments,
            },
        );
    }
    Ok(map)
}

pub fn build_card(
    row: &note::Model,
    categories: &HashMap<i32, String>,
    tags: &HashMap<i32, Vec<String>>,
    stats: &HashMap<i32, ArticleStats>,
) -> ArticleCard {
    let category = row.category_id.and_then(|id| {
        categories.get(&id).map(|name| CategoryRef {
            id,
            name: name.clone(),
            color: None,
        })
    });
    ArticleCard {
        id: row.id,
        title: row.title.clone(),
        summary: article_summary(&row.description, &row.content),
        url: format!("/article/{}", row.id),
        category,
        tags: tags.get(&row.id).cloned().unwrap_or_default(),
        is_top: row.is_top.unwrap_or(0) != 0,
        stats: stats.get(&row.id).cloned().unwrap_or_default(),
        created_at: row.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
        updated_at: row.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
    }
}

#[derive(FromQueryResult)]
pub(crate) struct ArticleSummaryRow {
    pub id: i32,
    pub title: String,
    pub description: Option<String>,
    pub content_preview: String,
    pub category_id: Option<i32>,
    pub is_top: Option<i32>,
    pub status: Option<String>,
    pub is_public: bool,
    pub has_cover: bool,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

pub(crate) fn select_article_summary(
    select: sea_orm::Select<note::Entity>,
) -> sea_orm::Select<note::Entity> {
    select
        .select_only()
        .column(note::Column::Id)
        .column(note::Column::Title)
        .column(note::Column::Description)
        .column_as(
            Expr::cust("LEFT(COALESCE(note.content, ''), 480)"),
            "content_preview",
        )
        .column(note::Column::CategoryId)
        .column(note::Column::IsTop)
        .column(note::Column::Status)
        .column(note::Column::IsPublic)
        .column_as(
            Expr::cust("NULLIF(btrim(COALESCE(note.cover, '')), '') IS NOT NULL"),
            "has_cover",
        )
        .column(note::Column::CreatedAt)
        .column(note::Column::UpdatedAt)
}

pub(crate) fn build_card_from_summary(
    row: &ArticleSummaryRow,
    categories: &HashMap<i32, String>,
    tags: &HashMap<i32, Vec<String>>,
    stats: &HashMap<i32, ArticleStats>,
) -> ArticleCard {
    let category = row.category_id.and_then(|id| {
        categories.get(&id).map(|name| CategoryRef {
            id,
            name: name.clone(),
            color: None,
        })
    });
    ArticleCard {
        id: row.id,
        title: row.title.clone(),
        summary: article_summary(&row.description, &row.content_preview),
        url: format!("/article/{}", row.id),
        category,
        tags: tags.get(&row.id).cloned().unwrap_or_default(),
        is_top: row.is_top.unwrap_or(0) != 0,
        stats: stats.get(&row.id).cloned().unwrap_or_default(),
        created_at: row.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
        updated_at: row.updated_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
    }
}

pub(crate) fn like_pattern(raw: &str) -> String {
    format!("%{}%", crate::search_core::like_escape(raw.trim()))
}

pub(crate) fn apply_article_tag_filter(
    select: sea_orm::Select<note::Entity>,
    tag: &str,
) -> sea_orm::Select<note::Entity> {
    let pat = like_pattern(tag);
    let tagged = note_tag::Entity::find()
        .select_only()
        .column(note_tag::Column::NoteId)
        .left_join(tag_one::Entity)
        .left_join(tag_two::Entity)
        .filter(
            Condition::any()
                .add(Expr::col((tag_one::Entity, tag_one::Column::Name)).ilike(&pat))
                .add(Expr::col((tag_two::Entity, tag_two::Column::Name)).ilike(&pat)),
        )
        .into_query();
    select.filter(note::Column::Id.in_subquery(tagged))
}

pub(crate) fn apply_article_search_filter(
    mut select: sea_orm::Select<note::Entity>,
    raw_q: &str,
) -> sea_orm::Select<note::Entity> {
    let mut terms = crate::search_core::split_terms(raw_q);
    if terms.is_empty() {
        let trimmed = raw_q.trim().to_lowercase();
        if !trimmed.is_empty() {
            terms.push(trimmed);
        }
    }
    terms.truncate(8);
    for term in terms {
        let pat = like_pattern(&term);
        let tagged = note_tag::Entity::find()
            .select_only()
            .column(note_tag::Column::NoteId)
            .left_join(tag_one::Entity)
            .left_join(tag_two::Entity)
            .filter(
                Condition::any()
                    .add(Expr::col((tag_one::Entity, tag_one::Column::Name)).ilike(&pat))
                    .add(Expr::col((tag_two::Entity, tag_two::Column::Name)).ilike(&pat)),
            )
            .into_query();
        select = select.filter(
            Condition::any()
                .add(Expr::col(note::Column::Title).ilike(&pat))
                .add(Expr::col(note::Column::Description).ilike(&pat))
                .add(Expr::col(note::Column::Content).ilike(&pat))
                .add(note::Column::Id.in_subquery(tagged)),
        );
    }
    select
}

pub(crate) async fn load_category_names<C: ConnectionTrait>(
    db: &C,
    cat_ids: &[i32],
) -> Result<HashMap<i32, String>, DbErr> {
    if cat_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = category::Entity::find()
        .select_only()
        .column(category::Column::Id)
        .column(category::Column::Name)
        .filter(category::Column::Id.is_in(cat_ids.iter().copied()))
        .into_tuple::<(i32, String)>()
        .all(db)
        .await?;
    Ok(rows.into_iter().collect())
}

/// `GET /api/v1/public/articles`
pub async fn list_articles(
    State(state): State<Arc<AppState>>,
    Query(query): Query<PublicArticlesQuery>,
) -> Response {
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(10).clamp(1, 100);
    let sort = query.sort.as_deref().unwrap_or("latest");

    let requested_ids: Option<Vec<i32>> = match query
        .ids
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let mut parsed = Vec::new();
            for part in raw.split(',').take(50) {
                let s = part.trim();
                if s.is_empty() {
                    continue;
                }
                match s.parse::<i32>() {
                    Ok(v) if v > 0 => {
                        if !parsed.contains(&v) {
                            parsed.push(v);
                        }
                    }
                    _ => {
                        return envelope::err(
                            StatusCode::BAD_REQUEST,
                            "invalid_article_ids",
                            "文章编号列表无效",
                        );
                    }
                }
            }
            if parsed.is_empty() {
                return envelope::ok_paged(Vec::<ArticleCard>::new(), 0, page, page_size);
            }
            Some(parsed)
        }
        None => None,
    };

    let mut select = note::Entity::find().filter(public_condition());
    if let Some(ref id_list) = requested_ids {
        select = select.filter(note::Column::Id.is_in(id_list.iter().copied()));
    }
    if let Some(cid) = query.category_id {
        if cid <= 0 {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_category_id",
                "分类编号无效",
            );
        }
        select = select.filter(note::Column::CategoryId.eq(cid));
    }
    if query.top_only.unwrap_or(false) {
        select = select.filter(note::Column::IsTop.eq(1));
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
    if let Some(min_v) = query.min_views {
        if min_v < 0 {
            return envelope::err(
                StatusCode::BAD_REQUEST,
                "invalid_min_views",
                "min_views 不能小于 0",
            );
        }
        select = select.filter(Expr::cust_with_values(
            "COALESCE((SELECT SUM(cnt) FROM note_view WHERE note_view.note_id = note.id), 0) >= $1",
            [sea_orm::Value::BigInt(Some(min_v))],
        ));
    }

    let ordered = match sort {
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
            .order_by_desc(note::Column::CreatedAt)
            .order_by_desc(note::Column::Id),
        "views_asc" => select_article_summary(select.clone())
            .order_by(
                Expr::cust(
                    "COALESCE((SELECT SUM(cnt) FROM note_view WHERE note_view.note_id = note.id), 0)",
                ),
                sea_orm::Order::Asc,
            )
            .order_by_desc(note::Column::CreatedAt)
            .order_by_desc(note::Column::Id),
        "likes" => select_article_summary(select.clone())
            .order_by(
                Expr::cust(
                    "COALESCE((SELECT COUNT(*) FROM note_like WHERE note_like.note_id = note.id), 0)",
                ),
                sea_orm::Order::Desc,
            )
            .order_by_desc(note::Column::CreatedAt)
            .order_by_desc(note::Column::Id),
        "likes_asc" => select_article_summary(select.clone())
            .order_by(
                Expr::cust(
                    "COALESCE((SELECT COUNT(*) FROM note_like WHERE note_like.note_id = note.id), 0)",
                ),
                sea_orm::Order::Asc,
            )
            .order_by_desc(note::Column::CreatedAt)
            .order_by_desc(note::Column::Id),
        _ => select_article_summary(select.clone())
            .order_by_desc(note::Column::IsTop)
            .order_by_desc(note::Column::CreatedAt)
            .order_by_desc(note::Column::Id),
    };

    let (total_res, rows_res) = tokio::join!(
        select.count(&state.db),
        ordered
            .offset((page - 1) * page_size)
            .limit(page_size)
            .into_model::<ArticleSummaryRow>()
            .all(&state.db),
    );
    let total = match total_res {
        Ok(c) => c as i64,
        Err(error) => return envelope::db_err("v1_public_articles_count", &error),
    };
    let mut rows = match rows_res {
        Ok(r) => r,
        Err(error) => return envelope::db_err("v1_public_articles_list", &error),
    };
    if let Some(ref id_list) = requested_ids {
        let rank: HashMap<i32, usize> = id_list.iter().enumerate().map(|(i, &id)| (id, i)).collect();
        rows.sort_by_key(|row| rank.get(&row.id).copied().unwrap_or(usize::MAX));
    }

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
        Err(error) => return envelope::db_err("v1_public_articles_tags", &error),
    };
    let stats_map = match stats_res {
        Ok(m) => m,
        Err(error) => return envelope::db_err("v1_public_articles_stats", &error),
    };
    let cat_map = match cat_res {
        Ok(m) => m,
        Err(error) => return envelope::db_err("v1_public_articles_cats", &error),
    };

    let items: Vec<ArticleCard> = rows
        .iter()
        .map(|row| build_card_from_summary(row, &cat_map, &tag_map, &stats_map))
        .collect();
    envelope::ok_paged(items, total, page, page_size)
}

/// `GET /api/v1/public/articles/{id}`
pub async fn get_article(State(state): State<Arc<AppState>>, Path(id): Path<i32>) -> Response {
    if id <= 0 {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "invalid_article_id",
            "文章编号无效",
        );
    }
    let Some(row) = (match note::Entity::find_by_id(id)
        .filter(public_condition())
        .one(&state.db)
        .await
    {
        Ok(r) => r,
        Err(error) => return envelope::db_err("v1_public_article_get", &error),
    }) else {
        return envelope::err(
            StatusCode::NOT_FOUND,
            "article_not_found",
            "未找到该公开文章",
        );
    };

    let ids = [row.id];
    let tag_map = match load_article_tags(&state.db, &ids).await {
        Ok(m) => m,
        Err(error) => return envelope::db_err("v1_public_article_tags", &error),
    };
    let stats_map = match load_article_stats(&state.db, &ids).await {
        Ok(m) => m,
        Err(error) => return envelope::db_err("v1_public_article_stats", &error),
    };
    let cat_map: HashMap<i32, String> = match row.category_id {
        Some(cid) => match category::Entity::find_by_id(cid).one(&state.db).await {
            Ok(Some(c)) => HashMap::from([(c.id, c.name)]),
            Ok(None) => HashMap::new(),
            Err(error) => return envelope::db_err("v1_public_article_cat", &error),
        },
        None => HashMap::new(),
    };

    let card = build_card(&row, &cat_map, &tag_map, &stats_map);
    let headings = extract_headings(&row.content);
    envelope::ok(ArticleDetail {
        card,
        content: row.content,
        headings,
    })
}

#[derive(Default, Deserialize)]
pub struct SiteOverviewQuery {
    pub include: Option<String>,
    pub q: Option<String>,
    pub before: Option<i32>,
    pub limit: Option<u64>,
}

#[derive(Serialize)]
pub struct TaxonomyTree {
    pub categories: Vec<CategoryRef>,
    pub tags: Vec<TagGroup>,
}

#[derive(Serialize)]
pub struct TagGroup {
    pub id: i32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub children: Vec<CategoryRef>,
}

#[derive(Serialize)]
pub struct AnnouncementItem {
    pub id: i32,
    pub title: String,
    pub content: String,
    pub created_at: Option<String>,
}

#[derive(Serialize)]
pub struct ActivityItem {
    pub id: i32,
    pub author: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct SiteOverview {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taxonomy: Option<TaxonomyTree>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announcements: Option<Vec<AnnouncementItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announcements_total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub talks: Option<Vec<ActivityItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub talks_total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guestbook: Option<Vec<ActivityItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guestbook_total: Option<i64>,
}

/// `GET /api/v1/public/site-overview`
pub async fn site_overview(
    State(state): State<Arc<AppState>>,
    Query(query): Query<SiteOverviewQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(10).clamp(1, 50);
    let keyword = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let before_id = query.before.filter(|&v| v > 0);
    let includes: HashSet<String> = match query
        .include
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => raw
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .collect(),
        None => ["about", "taxonomy", "announcements", "talks", "guestbook"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    };

    const PUBLIC_WEB_INFO_KEYS: &[&str] = &[
        "userAvatar",
        "userTalk",
        "blogAuthor",
        "blogTitle",
        "siteTitle",
        "blogDescription",
        "blogIcp",
        "blogPublicIcp",
        "blogCopyright",
        "socialGithub",
        "socialQQ",
        "socialWechat",
        "socialBilibili",
        "socialEmail",
    ];
    let about = if includes.contains("about") {
        match web_info::Entity::find().all(&state.db).await {
            Ok(rows) => {
                let mut map = HashMap::new();
                for row in rows {
                    if PUBLIC_WEB_INFO_KEYS.contains(&row.key_name.as_str()) {
                        map.insert(row.key_name, row.value);
                    }
                }
                Some(map)
            }
            Err(error) => return envelope::db_err("v1_site_about", &error),
        }
    } else {
        None
    };

    let taxonomy = if includes.contains("taxonomy") {
        let categories = match category::Entity::find()
            .order_by_asc(category::Column::Id)
            .all(&state.db)
            .await
        {
            Ok(rows) => rows
                .into_iter()
                .map(|c| CategoryRef {
                    id: c.id,
                    name: c.name,
                    color: c.color.filter(|s| !s.trim().is_empty()),
                })
                .collect(),
            Err(error) => return envelope::db_err("v1_site_categories", &error),
        };
        let ones = match tag_one::Entity::find()
            .order_by_asc(tag_one::Column::Id)
            .all(&state.db)
            .await
        {
            Ok(rows) => rows,
            Err(error) => return envelope::db_err("v1_site_tag_one", &error),
        };
        let twos = match tag_two::Entity::find()
            .order_by_asc(tag_two::Column::Id)
            .all(&state.db)
            .await
        {
            Ok(rows) => rows,
            Err(error) => return envelope::db_err("v1_site_tag_two", &error),
        };
        let mut children_map: HashMap<i32, Vec<CategoryRef>> = HashMap::new();
        for t in twos {
            if let Some(pid) = t.tag_one_id {
                children_map.entry(pid).or_default().push(CategoryRef {
                    id: t.id,
                    name: t.name,
                    color: t.color.filter(|s| !s.trim().is_empty()),
                });
            }
        }
        let tags = ones
            .into_iter()
            .map(|t| TagGroup {
                children: children_map.remove(&t.id).unwrap_or_default(),
                id: t.id,
                name: t.name,
                color: t.color.filter(|s| !s.trim().is_empty()),
            })
            .collect();
        Some(TaxonomyTree { categories, tags })
    } else {
        None
    };

    let (announcements, announcements_total) = if includes.contains("announcements") {
        let mut base = announcement::Entity::find();
        if let Some(kw) = keyword {
            let pat = like_pattern(kw);
            base = base.filter(
                Condition::any()
                    .add(Expr::col(announcement::Column::Title).ilike(&pat))
                    .add(Expr::col(announcement::Column::Content).ilike(&pat)),
            );
        }
        let mut paged = base.clone();
        if let Some(bid) = before_id {
            paged = paged.filter(announcement::Column::Id.lt(bid));
        }
        let (tot_res, rows_res) = tokio::join!(
            base.count(&state.db),
            paged
                .order_by_desc(announcement::Column::Id)
                .limit(limit)
                .all(&state.db),
        );
        let tot = match tot_res {
            Ok(c) => c as i64,
            Err(error) => return envelope::db_err("v1_site_announcements_count", &error),
        };
        match rows_res {
            Ok(rows) => (
                Some(
                    rows.into_iter()
                        .map(|a| AnnouncementItem {
                            id: a.id,
                            title: a.title,
                            content: a.content,
                            created_at: a
                                .created_at
                                .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()),
                        })
                        .collect(),
                ),
                Some(tot),
            ),
            Err(error) => return envelope::db_err("v1_site_announcements", &error),
        }
    } else {
        (None, None)
    };

    let (talks, talks_total) = if includes.contains("talks") {
        let mut base = talk::Entity::find()
            .filter(talk::Column::Src.eq("talk"))
            .filter(talk::Column::Approved.eq(1));
        if let Some(kw) = keyword {
            let pat = like_pattern(kw);
            base = base.filter(
                Condition::any()
                    .add(Expr::col(talk::Column::Title).ilike(&pat))
                    .add(Expr::col(talk::Column::Content).ilike(&pat)),
            );
        }
        let mut paged = base.clone();
        if let Some(bid) = before_id {
            paged = paged.filter(talk::Column::Id.lt(bid));
        }
        let (tot_res, rows_res) = tokio::join!(
            base.count(&state.db),
            paged
                .order_by_desc(talk::Column::Id)
                .limit(limit)
                .all(&state.db),
        );
        let tot = match tot_res {
            Ok(c) => c as i64,
            Err(error) => return envelope::db_err("v1_site_talks_count", &error),
        };
        match rows_res {
            Ok(rows) => (
                Some(
                    rows.into_iter()
                        .map(|t| ActivityItem {
                            id: t.id,
                            author: t.author,
                            content: t.content,
                            created_at: t.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                        })
                        .collect(),
                ),
                Some(tot),
            ),
            Err(error) => return envelope::db_err("v1_site_talks", &error),
        }
    } else {
        (None, None)
    };

    let (guestbook, guestbook_total) = if includes.contains("guestbook") {
        let mut base = talk::Entity::find()
            .filter(talk::Column::Src.eq("board"))
            .filter(talk::Column::Approved.eq(1));
        if let Some(kw) = keyword {
            let pat = like_pattern(kw);
            base = base.filter(Expr::col(talk::Column::Content).ilike(&pat));
        }
        let mut paged = base.clone();
        if let Some(bid) = before_id {
            paged = paged.filter(talk::Column::Id.lt(bid));
        }
        let (tot_res, rows_res) = tokio::join!(
            base.count(&state.db),
            paged
                .order_by_desc(talk::Column::Id)
                .limit(limit)
                .all(&state.db),
        );
        let tot = match tot_res {
            Ok(c) => c as i64,
            Err(error) => return envelope::db_err("v1_site_guestbook_count", &error),
        };
        match rows_res {
            Ok(rows) => (
                Some(
                    rows.into_iter()
                        .map(|t| ActivityItem {
                            id: t.id,
                            author: t.author,
                            content: t.content,
                            created_at: t.created_at.format("%Y-%m-%dT%H:%M:%S").to_string(),
                        })
                        .collect(),
                ),
                Some(tot),
            ),
            Err(error) => return envelope::db_err("v1_site_guestbook", &error),
        }
    } else {
        (None, None)
    };

    envelope::ok(SiteOverview {
        about,
        taxonomy,
        announcements,
        announcements_total,
        talks,
        talks_total,
        guestbook,
        guestbook_total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_markdown_headings_cleanly() {
        let md = "# Intro\nText\n## Deep `Async` Dive\n### Sub\n```\n# Not a heading\n```\n";
        let headings = extract_headings(md);
        assert_eq!(headings.len(), 3);
        assert_eq!(headings[0].level, 1);
        assert_eq!(headings[0].title, "Intro");
        assert_eq!(headings[1].level, 2);
        assert_eq!(headings[1].title, "Deep Async Dive");
        assert_eq!(headings[2].level, 3);
        assert_eq!(headings[2].title, "Sub");
    }
}
