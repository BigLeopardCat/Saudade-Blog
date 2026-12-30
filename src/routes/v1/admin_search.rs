//! Unified admin full-content search endpoint (`GET /api/v1/admin/search`).
//!
//! Searches all 12 admin content domains concurrently using parameterized SQL
//! accelerated by the `pg_trgm` GIN indexes from migration 0054.

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use sea_orm::{ConnectionTrait, DatabaseBackend, FromQueryResult, Statement, Value};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

use crate::{
    authz,
    routes::AppState,
    search_core::{like_escape, snippet, split_terms},
};

use super::{auth::require_admin, envelope};

const MAX_QUERY_CHARS: usize = 120;
const MAX_TERMS: usize = 6;

#[derive(Default, Deserialize)]
pub struct AdminSearchQuery {
    pub q: Option<String>,
    pub kind: Option<String>,
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminSearchItem {
    pub id: i32,
    pub kind: &'static str,
    pub title: String,
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
    pub route: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminSearchGroup {
    pub kind: &'static str,
    pub label: &'static str,
    pub items: Vec<AdminSearchItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminSearchResponse {
    pub query: String,
    pub terms: Vec<String>,
    pub total: usize,
    pub counts: BTreeMap<&'static str, usize>,
    pub groups: Vec<AdminSearchGroup>,
}

#[derive(FromQueryResult)]
struct RawRow {
    id: i32,
    title: String,
    body: String,
    status: Option<String>,
    meta: Option<String>,
    extra_id: Option<i32>,
}

fn parse_search_input(raw: &str) -> (Vec<String>, Vec<String>, Option<i32>) {
    let trimmed = raw.trim();
    let numeric_id = trimmed
        .strip_prefix('#')
        .unwrap_or(trimmed)
        .parse::<i32>()
        .ok()
        .filter(|&v| v > 0);
    let mut terms = split_terms(trimmed);
    if terms.is_empty() && !trimmed.is_empty() {
        terms.push(trimmed.to_lowercase());
    }
    terms.truncate(MAX_TERMS);
    let patterns = terms
        .iter()
        .map(|t| format!("%{}%", like_escape(t)))
        .collect();
    (terms, patterns, numeric_id)
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

/// Build an AND-of-ORs parameterized predicate across `patterns` (with optional exact ID match).
/// Placeholder indices start at `$start_idx`.
fn build_match_clause(
    columns: &[&str],
    id_col: Option<&str>,
    patterns: &[String],
    numeric_id: Option<i32>,
    start_idx: usize,
) -> (String, Vec<Value>) {
    let mut values: Vec<Value> = Vec::new();
    let mut idx = start_idx;
    let mut term_clauses: Vec<String> = Vec::with_capacity(patterns.len());
    for pat in patterns {
        let p = idx;
        idx += 1;
        values.push(pat.clone().into());
        let ors = columns
            .iter()
            .map(|col| format!("{col} ILIKE ${p}"))
            .collect::<Vec<_>>()
            .join(" OR ");
        term_clauses.push(format!("({ors})"));
    }
    let text_expr = if term_clauses.is_empty() {
        "FALSE".to_owned()
    } else {
        format!("({})", term_clauses.join(" AND "))
    };
    if let (Some(col), Some(id_val)) = (id_col, numeric_id) {
        values.push(id_val.into());
        (format!("({col} = ${idx} OR {text_expr})"), values)
    } else {
        (text_expr, values)
    }
}

async fn run_query<C: ConnectionTrait>(
    db: &C,
    sql: String,
    values: Vec<Value>,
) -> Vec<RawRow> {
    RawRow::find_by_statement(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql,
        values,
    ))
    .all(db)
    .await
    .unwrap_or_default()
}

fn want_kind(filter: Option<&str>, kind: &str) -> bool {
    match filter {
        None | Some("") | Some("all") => true,
        Some(f) => f == kind,
    }
}

/// `GET /api/v1/admin/search`
pub async fn search_all(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<AdminSearchQuery>,
) -> Response {
    let actor = match require_admin(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };

    let raw_q = query.q.as_deref().unwrap_or("").trim();
    if raw_q.chars().count() > MAX_QUERY_CHARS {
        return envelope::err(
            StatusCode::BAD_REQUEST,
            "query_too_long",
            "搜索关键词不能超过 120 个字符",
        );
    }

    let limit = query.limit.unwrap_or(6).clamp(1, 20) as i64;
    let kind_filter = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (terms, patterns, numeric_id) = parse_search_input(raw_q);
    if patterns.is_empty() && numeric_id.is_none() {
        return envelope::ok(AdminSearchResponse {
            query: raw_q.to_owned(),
            terms,
            total: 0,
            counts: BTreeMap::new(),
            groups: Vec::new(),
        });
    }

    let encoded_q = url_encode_query(raw_q);
    let db = &state.db;

    // 1. Articles (draft_of IS NULL; includes title, description, content, tags, id)
    let articles_fut = async {
        if !want_kind(kind_filter, "articles") {
            return Vec::new();
        }
        let mut vals: Vec<Value> = vec![limit.into()];
        let mut idx = 2usize;
        let mut term_parts = Vec::with_capacity(patterns.len());
        for pat in &patterns {
            let p = idx;
            idx += 1;
            vals.push(pat.clone().into());
            term_parts.push(format!(
                "(n.title ILIKE ${p} OR COALESCE(n.description, '') ILIKE ${p} OR n.content ILIKE ${p} \
                  OR EXISTS (SELECT 1 FROM note_tag nt \
                             LEFT JOIN tag_one t1 ON t1.id = nt.tag_one_id \
                             LEFT JOIN tag_two t2 ON t2.id = nt.tag_two_id \
                             WHERE nt.note_id = n.id AND COALESCE(t1.name, t2.name, '') ILIKE ${p}))"
            ));
        }
        let text_cond = if term_parts.is_empty() {
            "FALSE".to_owned()
        } else {
            format!("({})", term_parts.join(" AND "))
        };
        let where_match = if let Some(id_val) = numeric_id {
            vals.push(id_val.into());
            format!("(n.id = ${idx} OR {text_cond})")
        } else {
            text_cond
        };
        let sql = format!(
            "SELECT n.id, n.title, \
                    COALESCE(NULLIF(btrim(n.description), ''), LEFT(COALESCE(n.content, ''), 200)) AS body, \
                    COALESCE(n.status, CASE WHEN n.is_public THEN 'public' ELSE 'draft' END) AS status, \
                    to_char(n.updated_at, 'YYYY-MM-DD HH24:MI') AS meta, \
                    NULL::integer AS extra_id \
             FROM note n \
             WHERE n.draft_of IS NULL AND {where_match} \
             ORDER BY n.updated_at DESC, n.id DESC \
             LIMIT $1"
        );
        run_query(db, sql, vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "articles",
                title: r.title,
                snippet: snippet(&r.body, 110),
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/notes/newnote/{}", r.id),
            })
            .collect::<Vec<_>>()
    };

    // 2. Talks (src = 'talk')
    let talks_fut = async {
        if !want_kind(kind_filter, "talks") {
            return Vec::new();
        }
        let (cond, mut vals) = build_match_clause(
            &["COALESCE(t.title, '')", "t.content"],
            Some("t.id"),
            &patterns,
            numeric_id,
            2,
        );
        let mut all_vals = vec![Value::from(limit)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT t.id, COALESCE(NULLIF(btrim(t.title), ''), LEFT(t.content, 40)) AS title, \
                    LEFT(t.content, 200) AS body, \
                    NULL::text AS status, \
                    to_char(t.created_at, 'YYYY-MM-DD HH24:MI') AS meta, \
                    NULL::integer AS extra_id \
             FROM talk t \
             WHERE t.src = 'talk' AND {cond} \
             ORDER BY t.id DESC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "talks",
                title: snippet(&r.title, 48),
                snippet: snippet(&r.body, 110),
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/comments?q={encoded_q}"),
            })
            .collect::<Vec<_>>()
    };

    // 3. Riverboard / Guestbook (src = 'board')
    let board_fut = async {
        if !want_kind(kind_filter, "board") {
            return Vec::new();
        }
        let (cond, mut vals) = build_match_clause(
            &[
                "t.content",
                "COALESCE(t.author, '')",
                "COALESCE(t.cat, '')",
                "COALESCE(u.username, '')",
                "COALESCE(u.nickname, '')",
            ],
            Some("t.id"),
            &patterns,
            numeric_id,
            2,
        );
        let mut all_vals = vec![Value::from(limit)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT t.id, \
                    COALESCE(NULLIF(btrim(t.author), ''), NULLIF(btrim(u.nickname), ''), u.username, '匿名访客') AS title, \
                    LEFT(t.content, 200) AS body, \
                    CASE t.approved WHEN 1 THEN 'approved' WHEN -1 THEN 'rejected' ELSE 'pending' END AS status, \
                    to_char(t.created_at, 'YYYY-MM-DD HH24:MI') AS meta, \
                    NULL::integer AS extra_id \
             FROM talk t LEFT JOIN \"user\" u ON u.id = t.user_id \
             WHERE t.src = 'board' AND {cond} \
             ORDER BY t.created_at DESC, t.id DESC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "board",
                title: r.title,
                snippet: snippet(&r.body, 110),
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/users?tab=review&q={encoded_q}"),
            })
            .collect::<Vec<_>>()
    };

    // 4. Comments
    let comments_fut = async {
        if !want_kind(kind_filter, "comments") {
            return Vec::new();
        }
        let (cond, mut vals) = build_match_clause(
            &[
                "c.content",
                "COALESCE(n.title, '')",
                "COALESCE(u.username, '')",
                "COALESCE(u.nickname, '')",
            ],
            Some("c.id"),
            &patterns,
            numeric_id,
            2,
        );
        let mut all_vals = vec![Value::from(limit)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT c.id, \
                    COALESCE(NULLIF(btrim(n.title), ''), '文章 #' || c.note_id::text) AS title, \
                    LEFT(c.content, 200) AS body, \
                    CASE WHEN c.is_deleted = 1 THEN 'deleted' WHEN c.approved = 1 THEN 'approved' WHEN c.approved = -1 THEN 'rejected' ELSE 'pending' END AS status, \
                    COALESCE(NULLIF(btrim(u.nickname), ''), u.username, '') || ' · ' || to_char(c.created_at, 'YYYY-MM-DD HH24:MI') AS meta, \
                    c.note_id AS extra_id \
             FROM note_comment c \
             LEFT JOIN note n ON n.id = c.note_id \
             LEFT JOIN \"user\" u ON u.id = c.user_id \
             WHERE {cond} \
             ORDER BY c.created_at DESC, c.id DESC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "comments",
                title: r.title,
                snippet: snippet(&r.body, 110),
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/users?tab=comment&q={encoded_q}"),
            })
            .collect::<Vec<_>>()
    };

    // 5. Categories
    let categories_fut = async {
        if !want_kind(kind_filter, "categories") {
            return Vec::new();
        }
        let (cond, mut vals) = build_match_clause(
            &[
                "c.name",
                "COALESCE(c.path_name, '')",
                "COALESCE(c.introduce, '')",
            ],
            Some("c.id"),
            &patterns,
            numeric_id,
            2,
        );
        let mut all_vals = vec![Value::from(limit)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT c.id, c.name AS title, \
                    COALESCE(NULLIF(btrim(c.introduce), ''), COALESCE(c.path_name, '')) AS body, \
                    NULL::text AS status, \
                    COALESCE('/category/' || NULLIF(btrim(c.path_name), ''), '') AS meta, \
                    NULL::integer AS extra_id \
             FROM category c \
             WHERE {cond} \
             ORDER BY c.id ASC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "categories",
                title: r.title,
                snippet: snippet(&r.body, 100),
                status: r.status,
                meta: r.meta.filter(|m| !m.is_empty()),
                route: format!("/dashboard/notes/allcategorize?q={encoded_q}"),
            })
            .collect::<Vec<_>>()
    };

    // 6. Tags (tag_one + tag_two)
    let tags_fut = async {
        if !want_kind(kind_filter, "tags") {
            return Vec::new();
        }
        let (cond, mut vals) = build_match_clause(
            &["t.name"],
            Some("t.id"),
            &patterns,
            numeric_id,
            2,
        );
        let mut all_vals = vec![Value::from(limit)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT t.id, t.name AS title, t.parent_info AS body, t.lvl AS status, \
                    NULL::text AS meta, NULL::integer AS extra_id \
             FROM ( \
                 SELECT id, name, '一级标签'::text AS lvl, ''::text AS parent_info FROM tag_one \
                 UNION ALL \
                 SELECT t2.id, t2.name, '二级标签'::text AS lvl, COALESCE('所属一级标签：' || t1.name, '') AS parent_info \
                 FROM tag_two t2 LEFT JOIN tag_one t1 ON t1.id = t2.tag_one_id \
             ) t \
             WHERE {cond} \
             ORDER BY t.lvl ASC, t.id ASC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "tags",
                title: r.title,
                snippet: r.body,
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/notes/alltags?q={encoded_q}"),
            })
            .collect::<Vec<_>>()
    };

    // 7. Announcements
    let announcements_fut = async {
        if !want_kind(kind_filter, "announcements") {
            return Vec::new();
        }
        let (cond, mut vals) = build_match_clause(
            &["a.title", "a.content"],
            Some("a.id"),
            &patterns,
            numeric_id,
            2,
        );
        let mut all_vals = vec![Value::from(limit)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT a.id, a.title, LEFT(a.content, 200) AS body, \
                    NULL::text AS status, \
                    to_char(a.updated_at, 'YYYY-MM-DD HH24:MI') AS meta, \
                    NULL::integer AS extra_id \
             FROM announcement a \
             WHERE {cond} \
             ORDER BY a.updated_at DESC, a.id DESC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "announcements",
                title: r.title,
                snippet: snippet(&r.body, 110),
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/announcement?q={encoded_q}"),
            })
            .collect::<Vec<_>>()
    };

    // 8. Accounts (listable roles only; never selects password)
    let accounts_fut = async {
        if !want_kind(kind_filter, "accounts") {
            return Vec::new();
        }
        let listable: Vec<&str> = authz::KNOWN_ROLES
            .into_iter()
            .filter(|r| authz::is_listable_role(r))
            .collect();
        let listable_json = serde_json::to_string(&listable).unwrap_or_else(|_| "[]".to_owned());
        let (cond, mut vals) = build_match_clause(
            &["u.username", "COALESCE(u.nickname, '')", "u.role"],
            Some("u.id"),
            &patterns,
            numeric_id,
            3,
        );
        let mut all_vals = vec![Value::from(limit), Value::from(listable_json)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT u.id, \
                    COALESCE(NULLIF(btrim(u.nickname), ''), u.username) AS title, \
                    '@' || u.username || ' · UID ' || u.id::text AS body, \
                    CASE WHEN u.status = 0 THEN u.role ELSE 'frozen' END AS status, \
                    '已用额度 ' || u.chat_quota_used::text AS meta, \
                    NULL::integer AS extra_id \
             FROM \"user\" u \
             WHERE u.role IN (SELECT value FROM jsonb_array_elements_text($2::jsonb)) AND {cond} \
             ORDER BY u.id ASC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "accounts",
                title: r.title,
                snippet: r.body,
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/users?tab=accounts&q={encoded_q}"),
            })
            .collect::<Vec<_>>()
    };

    // 9. Quota requests
    let quota_fut = async {
        if !want_kind(kind_filter, "quota_requests") {
            return Vec::new();
        }
        let (cond, mut vals) = build_match_clause(
            &[
                "COALESCE(q.reason, '')",
                "COALESCE(q.note, '')",
                "COALESCE(u.username, '')",
                "COALESCE(u.nickname, '')",
            ],
            Some("q.id"),
            &patterns,
            numeric_id,
            2,
        );
        let mut all_vals = vec![Value::from(limit)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT q.id, \
                    COALESCE(NULLIF(btrim(u.nickname), ''), u.username, 'UID ' || q.user_id::text) AS title, \
                    COALESCE(NULLIF(btrim(q.reason), ''), NULLIF(btrim(q.note), ''), '额度重置申请') AS body, \
                    CASE q.status WHEN 1 THEN 'approved' WHEN 2 THEN 'rejected' ELSE 'pending' END AS status, \
                    to_char(q.created_at, 'YYYY-MM-DD HH24:MI') AS meta, \
                    NULL::integer AS extra_id \
             FROM quota_request q LEFT JOIN \"user\" u ON u.id = q.user_id \
             WHERE {cond} \
             ORDER BY q.created_at DESC, q.id DESC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "quota_requests",
                title: r.title,
                snippet: snippet(&r.body, 110),
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/users?tab=quota&q={encoded_q}"),
            })
            .collect::<Vec<_>>()
    };

    // 10. Support cases
    let support_fut = async {
        if !want_kind(kind_filter, "support_cases") {
            return Vec::new();
        }
        let (cond, mut vals) = build_match_clause(
            &[
                "sc.subject",
                "COALESCE(sc.category, '')",
                "sc.kind",
                "sc.status",
                "COALESCE(u.username, '')",
                "COALESCE(u.nickname, '')",
            ],
            Some("sc.id"),
            &patterns,
            numeric_id,
            2,
        );
        let mut all_vals = vec![Value::from(limit)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT sc.id, sc.subject AS title, \
                    COALESCE(NULLIF(btrim(u.nickname), ''), u.username, 'UID ' || sc.owner_id::text) || ' · ' || sc.kind AS body, \
                    sc.status AS status, \
                    to_char(sc.updated_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI') AS meta, \
                    NULL::integer AS extra_id \
             FROM support_case sc LEFT JOIN \"user\" u ON u.id = sc.owner_id \
             WHERE {cond} \
             ORDER BY sc.updated_at DESC, sc.id DESC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "support_cases",
                title: r.title,
                snippet: r.body,
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/support?caseId={}&q={encoded_q}", r.id),
            })
            .collect::<Vec<_>>()
    };

    // 11. Gallery (folders + images)
    let gallery_fut = async {
        if !want_kind(kind_filter, "gallery") {
            return Vec::new();
        }
        let (folder_cond, mut f_vals) =
            build_match_clause(&["f.name"], Some("f.id"), &patterns, numeric_id, 2);
        let mut folder_all = vec![Value::from((limit / 2).max(2))];
        folder_all.append(&mut f_vals);
        let folder_sql = format!(
            "SELECT f.id, f.name AS title, '图库相册目录'::text AS body, \
                    'folder'::text AS status, NULL::text AS meta, f.id AS extra_id \
             FROM image_folder f WHERE {folder_cond} ORDER BY f.id DESC LIMIT $1"
        );

        let (img_cond, mut i_vals) = build_match_clause(
            &[
                "COALESCE(m.display_name, '')",
                "COALESCE(m.description, '')",
                "i.image_url",
            ],
            Some("i.image_key"),
            &patterns,
            numeric_id,
            2,
        );
        let mut img_all = vec![Value::from(limit)];
        img_all.append(&mut i_vals);
        let img_sql = format!(
            "SELECT i.image_key AS id, \
                    COALESCE(NULLIF(btrim(m.display_name), ''), i.image_url) AS title, \
                    COALESCE(NULLIF(btrim(m.description), ''), i.image_url) AS body, \
                    'image'::text AS status, \
                    COALESCE(f.name, '未分组') AS meta, \
                    m.folder_id AS extra_id \
             FROM images i \
             LEFT JOIN image_metadata m ON m.image_id = i.image_key \
             LEFT JOIN image_folder f ON f.id = m.folder_id \
             WHERE {img_cond} \
             ORDER BY i.image_key DESC \
             LIMIT $1"
        );

        let (folders, images) = tokio::join!(
            run_query(db, folder_sql, folder_all),
            run_query(db, img_sql, img_all),
        );

        let mut items = Vec::new();
        for r in folders {
            items.push(AdminSearchItem {
                id: r.id,
                kind: "gallery",
                title: r.title,
                snippet: r.body,
                status: r.status,
                meta: r.meta,
                route: format!("/dashboard/albums?folder={}", r.id),
            });
        }
        for r in images {
            if items.len() >= limit as usize {
                break;
            }
            let route = match r.extra_id {
                Some(fid) if fid > 0 => format!("/dashboard/albums?folder={fid}&q={encoded_q}"),
                _ => format!("/dashboard/albums?q={encoded_q}"),
            };
            items.push(AdminSearchItem {
                id: r.id,
                kind: "gallery",
                title: snippet(&r.title, 60),
                snippet: snippet(&r.body, 110),
                status: r.status,
                meta: r.meta,
                route,
            });
        }
        items
    };

    // 12. Dashboard Todos (strictly scoped to current admin actor)
    let todos_fut = async {
        if !want_kind(kind_filter, "todos") {
            return Vec::new();
        }
        let (cond, mut vals) =
            build_match_clause(&["t.text"], Some("t.id"), &patterns, numeric_id, 3);
        let mut all_vals = vec![Value::from(limit), Value::from(actor.id)];
        all_vals.append(&mut vals);
        let sql = format!(
            "SELECT t.id, t.text AS title, \
                    COALESCE('截止 ' || to_char(t.due_date, 'YYYY-MM-DD'), '控制台待办') AS body, \
                    CASE WHEN t.done THEN 'done' ELSE 'open' END AS status, \
                    to_char(t.updated_at, 'YYYY-MM-DD HH24:MI') AS meta, \
                    NULL::integer AS extra_id \
             FROM dashboard_todo t \
             WHERE t.user_id = $2 AND {cond} \
             ORDER BY t.done ASC, t.sort_order ASC, t.id DESC \
             LIMIT $1"
        );
        run_query(db, sql, all_vals)
            .await
            .into_iter()
            .map(|r| AdminSearchItem {
                id: r.id,
                kind: "todos",
                title: snippet(&r.title, 80),
                snippet: r.body,
                status: r.status,
                meta: r.meta,
                route: "/dashboard".to_owned(),
            })
            .collect::<Vec<_>>()
    };

    let (
        articles,
        talks,
        board,
        comments,
        categories,
        tags,
        announcements,
        accounts,
        quota_requests,
        support_cases,
        gallery,
        todos,
    ) = tokio::join!(
        articles_fut,
        talks_fut,
        board_fut,
        comments_fut,
        categories_fut,
        tags_fut,
        announcements_fut,
        accounts_fut,
        quota_fut,
        support_fut,
        gallery_fut,
        todos_fut,
    );

    let all_groups: Vec<(&'static str, &'static str, Vec<AdminSearchItem>)> = vec![
        ("articles", "文章与草稿", articles),
        ("talks", "说说", talks),
        ("board", "河灯留言", board),
        ("comments", "文章评论", comments),
        ("categories", "分类", categories),
        ("tags", "标签", tags),
        ("announcements", "站点公告", announcements),
        ("accounts", "用户账号", accounts),
        ("quota_requests", "额度申请", quota_requests),
        ("support_cases", "客服工单", support_cases),
        ("gallery", "图库与相册", gallery),
        ("todos", "后台待办", todos),
    ];

    let mut counts = BTreeMap::new();
    let mut groups = Vec::new();
    let mut total = 0usize;
    for (kind, label, items) in all_groups {
        let len = items.len();
        counts.insert(kind, len);
        total += len;
        if !items.is_empty() {
            groups.push(AdminSearchGroup { kind, label, items });
        }
    }

    envelope::ok(AdminSearchResponse {
        query: raw_q.to_owned(),
        terms,
        total,
        counts,
        groups,
    })
}
