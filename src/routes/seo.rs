//! Dynamic SEO & GEO (Generative Engine Optimization) endpoints:
//! - `GET /_site/index.html` : SPA HTML shell with runtime DB-backed site metadata & bootstrap JSON
//! - `GET /rss.xml`          : RSS 2.0 feed of recent public articles
//! - `GET /llms.txt`         : llmstxt.org Markdown index of the site and public articles
//! - `GET /article/{slug}`   : clean YAML-frontmatter Markdown source for `/article/{id}.md`

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::Response,
};
use chrono::{FixedOffset, TimeZone};
use sea_orm::{EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::RwLock;

use crate::{
    entity::{category, note, web_info},
    routes::{
        notes::public_condition,
        page_links::{page_url, site_base},
        v1::public::{article_summary, load_article_tags},
        AppState,
    },
};

const RSS_ITEM_LIMIT: u64 = 30;
const LLMS_ITEM_LIMIT: u64 = 200;
const SITE_META_TTL: Duration = Duration::from_secs(60);
const DEFAULT_FRONTEND_DIST_DIR: &str = "/srv/saudade-blog/dist";

#[derive(Clone, Debug, PartialEq, Eq)]
struct SiteMeta {
    title: String,
    description: String,
    author: String,
    github: String,
    bilibili: String,
}

type TemplateCacheEntry = (PathBuf, Option<SystemTime>, String);

static SITE_META_CACHE: OnceLock<RwLock<Option<(Instant, SiteMeta)>>> = OnceLock::new();
static INDEX_TEMPLATE_CACHE: OnceLock<RwLock<Option<TemplateCacheEntry>>> = OnceLock::new();

fn site_meta_cache() -> &'static RwLock<Option<(Instant, SiteMeta)>> {
    SITE_META_CACHE.get_or_init(|| RwLock::new(None))
}

fn index_template_cache() -> &'static RwLock<Option<TemplateCacheEntry>> {
    INDEX_TEMPLATE_CACHE.get_or_init(|| RwLock::new(None))
}

pub async fn invalidate_site_meta_cache() {
    let mut guard = site_meta_cache().write().await;
    *guard = None;
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn yaml_quote(input: &str) -> String {
    let cleaned = input.replace(['\r', '\n'], " ");
    let escaped = cleaned.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn resolve_site_meta_from_map(
    info: &HashMap<String, String>,
    env_title: Option<String>,
    env_description: Option<String>,
    env_author: Option<String>,
) -> SiteMeta {
    let pick = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|k| info.get(*k).map(|v| v.trim()).filter(|v| !v.is_empty()).map(str::to_owned))
    };

    // DB `web_info` is the runtime single source of truth; env `SITE_*` acts as fallback.
    // `site_title` overrides `SITE_TITLE` env (which in turn overrides navbar prefix `blog_title`).
    let title = pick(&["site_title", "siteTitle"])
        .or(env_title)
        .or_else(|| pick(&["blog_title", "blogTitle", "title"]))
        .unwrap_or_else(|| "Blog".to_owned());
    let description = pick(&["site_description", "blogDescription", "description"])
        .or(env_description)
        .unwrap_or_else(|| "Personal blog and notes.".to_owned());
    let author = pick(&["author", "nickname"])
        .or(env_author)
        .unwrap_or_default();
    let github = pick(&["socialGithub", "github"]).unwrap_or_default();
    let bilibili = pick(&["socialBilibili", "bilibili"]).unwrap_or_default();

    SiteMeta {
        title,
        description,
        author,
        github,
        bilibili,
    }
}

async fn load_site_meta(db: &sea_orm::DatabaseConnection) -> SiteMeta {
    {
        let guard = site_meta_cache().read().await;
        if let Some((fetched_at, meta)) = guard.as_ref() {
            if fetched_at.elapsed() < SITE_META_TTL {
                return meta.clone();
            }
        }
    }

    let info: HashMap<String, String> = web_info::Entity::find()
        .all(db)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|row| (row.key_name, row.value.trim().to_owned()))
        .collect();

    let meta = resolve_site_meta_from_map(
        &info,
        env_non_empty("SITE_TITLE"),
        env_non_empty("SITE_DESCRIPTION"),
        env_non_empty("SITE_AUTHOR"),
    );

    let mut guard = site_meta_cache().write().await;
    *guard = Some((Instant::now(), meta.clone()));
    meta
}

fn find_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn replace_html_tag(html: &str, tag_open: &str, needle: &str, replacement: &str) -> (String, bool) {
    let bytes = html.as_bytes();
    let mut cursor = 0;
    while let Some(rel) = html[cursor..].find(tag_open) {
        let start = cursor + rel;
        let Some(end) = find_tag_end(bytes, start + tag_open.len()) else {
            break;
        };
        let tag = &html[start..=end];
        if tag.contains(needle) {
            let mut out = String::with_capacity(html.len() + replacement.len());
            out.push_str(&html[..start]);
            out.push_str(replacement);
            out.push_str(&html[end + 1..]);
            return (out, true);
        }
        cursor = end + 1;
    }
    (html.to_owned(), false)
}

fn replace_title_tag(html: &str, escaped_title: &str) -> (String, bool) {
    let Some(start) = html.find("<title>") else {
        return (html.to_owned(), false);
    };
    let Some(rel_end) = html[start..].find("</title>") else {
        return (html.to_owned(), false);
    };
    let end = start + rel_end + "</title>".len();
    let mut out = String::with_capacity(html.len() + escaped_title.len());
    out.push_str(&html[..start]);
    out.push_str("<title>");
    out.push_str(escaped_title);
    out.push_str("</title>");
    out.push_str(&html[end..]);
    (out, true)
}

fn strip_existing_meta_script(html: &str) -> String {
    let marker = r#"<script id="saudade-site-meta""#;
    let Some(start) = html.find(marker) else {
        return html.to_owned();
    };
    let Some(rel_end) = html[start..].find("</script>") else {
        return html.to_owned();
    };
    let end = start + rel_end + "</script>".len();
    let mut out = String::with_capacity(html.len());
    out.push_str(&html[..start]);
    out.push_str(&html[end..]);
    out
}

fn safe_inline_json(value: &serde_json::Value) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "{}".to_owned())
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

fn render_index_html(template: &str, meta: &SiteMeta, site_url: Option<&str>) -> String {
    let esc_title = html_escape(&meta.title);
    let esc_desc = html_escape(&meta.description);
    let esc_author = html_escape(&meta.author);
    let base = site_url.map(|u| u.trim_end_matches('/')).filter(|u| !u.is_empty());

    let mut out = strip_existing_meta_script(template);
    let mut extra_head = String::new();

    let (next, found) = replace_title_tag(&out, &esc_title);
    out = next;
    if !found {
        extra_head.push_str(&format!("    <title>{esc_title}</title>\n"));
    }

    let desc_tag = format!(r#"<meta data-rh="true" name="description" content="{esc_desc}" />"#);
    let (next, found) = replace_html_tag(&out, "<meta", r#"name="description""#, &desc_tag);
    out = next;
    if !found {
        extra_head.push_str(&format!("    {desc_tag}\n"));
    }

    if !meta.author.is_empty() {
        let author_tag = format!(r#"<meta name="author" content="{esc_author}" />"#);
        let (next, found) = replace_html_tag(&out, "<meta", r#"name="author""#, &author_tag);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {author_tag}\n"));
        }
    } else {
        let (next, _) = replace_html_tag(&out, "<meta", r#"name="author""#, "");
        out = next;
    }

    for (needle, tag) in [
        (
            r#"property="og:site_name""#,
            format!(r#"<meta data-rh="true" property="og:site_name" content="{esc_title}" />"#),
        ),
        (
            r#"property="og:title""#,
            format!(r#"<meta data-rh="true" property="og:title" content="{esc_title}" />"#),
        ),
        (
            r#"property="og:description""#,
            format!(r#"<meta data-rh="true" property="og:description" content="{esc_desc}" />"#),
        ),
        (
            r#"name="twitter:title""#,
            format!(r#"<meta data-rh="true" name="twitter:title" content="{esc_title}" />"#),
        ),
        (
            r#"name="twitter:description""#,
            format!(r#"<meta data-rh="true" name="twitter:description" content="{esc_desc}" />"#),
        ),
    ] {
        let (next, found) = replace_html_tag(&out, "<meta", needle, &tag);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {tag}\n"));
        }
    }

    if let Some(site) = base {
        let esc_site = html_escape(site);
        let rss_tag = format!(
            r#"<link rel="alternate" type="application/rss+xml" title="{esc_title} RSS" href="{esc_site}/rss.xml" />"#
        );
        let (next, found) = replace_html_tag(&out, "<link", r#"application/rss+xml"#, &rss_tag);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {rss_tag}\n"));
        }

        let og_url = format!(r#"<meta data-rh="true" property="og:url" content="{esc_site}/" />"#);
        let (next, found) = replace_html_tag(&out, "<meta", r#"property="og:url""#, &og_url);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {og_url}\n"));
        }

        let og_img =
            format!(r#"<meta data-rh="true" property="og:image" content="{esc_site}/logo.png" />"#);
        let (next, found) = replace_html_tag(&out, "<meta", r#"property="og:image""#, &og_img);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {og_img}\n"));
        }
    }

    let bootstrap = serde_json::json!({
        "url": base.unwrap_or(""),
        "title": meta.title,
        "description": meta.description,
        "author": meta.author,
    });
    let script_tag = format!(
        r#"    <script id="saudade-site-meta" type="application/json">{}</script>"#,
        safe_inline_json(&bootstrap)
    );
    extra_head.push_str(&script_tag);
    extra_head.push('\n');

    if let Some(pos) = out.find("</head>") {
        let mut injected = String::with_capacity(out.len() + extra_head.len());
        injected.push_str(&out[..pos]);
        injected.push_str(&extra_head);
        injected.push_str(&out[pos..]);
        injected
    } else {
        out.push_str(&extra_head);
        out
    }
}

async fn load_index_template() -> Result<String, std::io::Error> {
    let dir = env_non_empty("FRONTEND_DIST_DIR")
        .unwrap_or_else(|| DEFAULT_FRONTEND_DIST_DIR.to_owned());
    let path = PathBuf::from(dir).join("index.html");
    let mtime = tokio::fs::metadata(&path)
        .await
        .ok()
        .and_then(|m| m.modified().ok());

    {
        let guard = index_template_cache().read().await;
        if let Some((cached_path, cached_mtime, cached_html)) = guard.as_ref() {
            if cached_path == &path && cached_mtime.is_some() && cached_mtime == &mtime {
                return Ok(cached_html.clone());
            }
        }
    }

    let html = tokio::fs::read_to_string(&path).await?;
    let mut guard = index_template_cache().write().await;
    *guard = Some((path, mtime, html.clone()));
    Ok(html)
}

/// `GET /_site/index.html` — proxied by Nginx for SPA HTML shell requests.
pub async fn serve_index_html(State(st): State<Arc<AppState>>) -> Result<Response, StatusCode> {
    let template = load_index_template().await.map_err(|error| {
        tracing::error!(event = "index_html_read_failed", %error, "Could not read frontend dist index.html");
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let meta = load_site_meta(&st.db).await;
    let site = site_base();
    let rendered = render_index_html(&template, &meta, site.as_ref().map(|u| u.as_str()));

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
        .body(axum::body::Body::from(rendered))
        .unwrap())
}

fn format_rfc2822_shanghai(dt: chrono::NaiveDateTime) -> String {
    let tz = FixedOffset::east_opt(8 * 3600).expect("UTC+8 offset");
    tz.from_local_datetime(&dt)
        .single()
        .map(|z| z.to_rfc2822())
        .unwrap_or_else(|| dt.format("%a, %d %b %Y %H:%M:%S +0800").to_string())
}

/// `GET /rss.xml`
pub async fn rss_xml(State(st): State<Arc<AppState>>) -> Result<Response, StatusCode> {
    let site = site_base().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let meta = load_site_meta(&st.db).await;

    let cats: HashMap<i32, String> = category::Entity::find()
        .all(&st.db)
        .await
        .map_err(|error| {
            tracing::error!(event = "rss_categories_failed", %error, "Could not read categories");
            StatusCode::SERVICE_UNAVAILABLE
        })?
        .into_iter()
        .map(|c| (c.id, c.name))
        .collect();

    let notes = note::Entity::find()
        .filter(public_condition())
        .order_by_desc(note::Column::CreatedAt)
        .order_by_desc(note::Column::Id)
        .limit(RSS_ITEM_LIMIT)
        .all(&st.db)
        .await
        .map_err(|error| {
            tracing::error!(event = "rss_notes_failed", %error, "Could not read public notes");
            StatusCode::SERVICE_UNAVAILABLE
        })?;

    let home_url = page_url(&site, &[]);
    let feed_url = page_url(&site, &["rss.xml"]);
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n\
           <channel>\n\
             <title>{}</title>\n\
             <link>{}</link>\n\
             <description>{}</description>\n\
             <language>zh-CN</language>\n\
             <atom:link href=\"{}\" rel=\"self\" type=\"application/rss+xml\" />\n",
        xml_escape(&meta.title),
        xml_escape(&home_url),
        xml_escape(&meta.description),
        xml_escape(&feed_url),
    );

    if let Some(latest) = notes.first() {
        xml.push_str(&format!(
            "    <lastBuildDate>{}</lastBuildDate>\n",
            xml_escape(&format_rfc2822_shanghai(latest.updated_at))
        ));
    }

    for row in notes {
        let link = page_url(&site, &["article", &row.id.to_string()]);
        let summary = article_summary(&row.description, &row.content);
        xml.push_str("    <item>\n");
        xml.push_str(&format!("      <title>{}</title>\n", xml_escape(&row.title)));
        xml.push_str(&format!("      <link>{}</link>\n", xml_escape(&link)));
        xml.push_str(&format!(
            "      <guid isPermaLink=\"true\">{}</guid>\n",
            xml_escape(&link)
        ));
        xml.push_str(&format!(
            "      <pubDate>{}</pubDate>\n",
            xml_escape(&format_rfc2822_shanghai(row.created_at))
        ));
        if let Some(cat_name) = row.category_id.and_then(|cid| cats.get(&cid)) {
            xml.push_str(&format!(
                "      <category>{}</category>\n",
                xml_escape(cat_name)
            ));
        }
        xml.push_str(&format!(
            "      <description>{}</description>\n",
            xml_escape(&summary)
        ));
        xml.push_str("    </item>\n");
    }

    xml.push_str("  </channel>\n</rss>\n");
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")
        .header(header::CACHE_CONTROL, "public, max-age=600")
        .body(axum::body::Body::from(xml))
        .unwrap())
}

/// `GET /llms.txt`
pub async fn llms_txt(State(st): State<Arc<AppState>>) -> Result<Response, StatusCode> {
    let site = site_base().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let meta = load_site_meta(&st.db).await;

    let cats = category::Entity::find()
        .all(&st.db)
        .await
        .map_err(|error| {
            tracing::error!(event = "llms_categories_failed", %error, "Could not read categories");
            StatusCode::SERVICE_UNAVAILABLE
        })?;
    let cat_map: HashMap<i32, String> = cats.iter().map(|c| (c.id, c.name.clone())).collect();

    let notes = note::Entity::find()
        .filter(public_condition())
        .order_by_desc(note::Column::UpdatedAt)
        .order_by_desc(note::Column::Id)
        .limit(LLMS_ITEM_LIMIT)
        .all(&st.db)
        .await
        .map_err(|error| {
            tracing::error!(event = "llms_notes_failed", %error, "Could not read public notes");
            StatusCode::SERVICE_UNAVAILABLE
        })?;

    let mut out = format!("# {}\n\n> {}\n\n", meta.title, meta.description);
    if !meta.author.is_empty() {
        out.push_str(&format!("- Author: {}\n", meta.author));
    }
    if !meta.github.is_empty() {
        out.push_str(&format!("- GitHub: {}\n", meta.github));
    }
    if !meta.bilibili.is_empty() {
        out.push_str(&format!("- Bilibili: {}\n", meta.bilibili));
    }
    out.push_str("\n## Core Pages\n\n");
    out.push_str(&format!("- [首页]({})\n", page_url(&site, &[])));
    out.push_str(&format!("- [文章归档]({})\n", page_url(&site, &["times"])));
    out.push_str(&format!("- [说说与日常]({})\n", page_url(&site, &["talk"])));
    out.push_str(&format!("- [河灯留言板]({})\n", page_url(&site, &["guestbook"])));
    out.push_str(&format!("- [关于本站]({})\n", page_url(&site, &["about"])));
    out.push_str(&format!("- [RSS Feed]({})\n", page_url(&site, &["rss.xml"])));
    out.push_str(&format!("- [Sitemap]({})\n", page_url(&site, &["sitemap.xml"])));

    if !cats.is_empty() {
        out.push_str("\n## Categories\n\n");
        for cat in &cats {
            let slug = cat
                .path_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(cat.name.as_str());
            out.push_str(&format!(
                "- [{}]({})\n",
                cat.name,
                page_url(&site, &["category", slug])
            ));
        }
    }

    out.push_str("\n## Public Articles\n\n");
    out.push_str("Each public article also has a clean Markdown endpoint at `/article/{id}.md`.\n\n");
    for row in notes {
        let html_url = page_url(&site, &["article", &row.id.to_string()]);
        let md_url = page_url(&site, &["article", &format!("{}.md", row.id)]);
        let summary = article_summary(&row.description, &row.content).replace('\n', " ");
        let cat = row
            .category_id
            .and_then(|cid| cat_map.get(&cid))
            .map(|c| format!(" | {c}"))
            .unwrap_or_default();
        let date = row.updated_at.format("%Y-%m-%d");
        out.push_str(&format!(
            "- [{}]({}) ([Markdown]({})) — {}{}: {}\n",
            row.title, html_url, md_url, date, cat, summary
        ));
    }

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "public, max-age=600")
        .body(axum::body::Body::from(out))
        .unwrap())
}

/// `GET /article/{id}.md`
pub async fn article_markdown(
    State(st): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Response, StatusCode> {
    let id_str = slug.strip_suffix(".md").ok_or(StatusCode::NOT_FOUND)?;
    if id_str.is_empty() || !id_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(StatusCode::NOT_FOUND);
    }
    let id: i32 = id_str.parse().map_err(|_| StatusCode::NOT_FOUND)?;
    if id <= 0 {
        return Err(StatusCode::NOT_FOUND);
    }

    let site = site_base().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let row = note::Entity::find_by_id(id)
        .filter(public_condition())
        .one(&st.db)
        .await
        .map_err(|error| {
            tracing::error!(event = "article_md_query_failed", %error, article_id = id);
            StatusCode::SERVICE_UNAVAILABLE
        })?
        .ok_or(StatusCode::NOT_FOUND)?;

    let meta = load_site_meta(&st.db).await;
    let tags = load_article_tags(&st.db, &[row.id])
        .await
        .unwrap_or_default()
        .remove(&row.id)
        .unwrap_or_default();
    let cat_name = match row.category_id {
        Some(cid) => category::Entity::find_by_id(cid)
            .one(&st.db)
            .await
            .ok()
            .flatten()
            .map(|c| c.name),
        None => None,
    };

    let canonical = page_url(&site, &["article", &row.id.to_string()]);
    let summary = article_summary(&row.description, &row.content);
    let mut md = String::from("---\n");
    md.push_str(&format!("title: {}\n", yaml_quote(&row.title)));
    if !meta.author.is_empty() {
        md.push_str(&format!("author: {}\n", yaml_quote(&meta.author)));
    }
    md.push_str(&format!("url: {}\n", yaml_quote(&canonical)));
    md.push_str(&format!(
        "published: {}\n",
        yaml_quote(&row.created_at.format("%Y-%m-%dT%H:%M:%S+08:00").to_string())
    ));
    md.push_str(&format!(
        "updated: {}\n",
        yaml_quote(&row.updated_at.format("%Y-%m-%dT%H:%M:%S+08:00").to_string())
    ));
    if let Some(cat) = cat_name {
        md.push_str(&format!("category: {}\n", yaml_quote(&cat)));
    }
    if !tags.is_empty() {
        let list = tags
            .iter()
            .map(|t| yaml_quote(t))
            .collect::<Vec<_>>()
            .join(", ");
        md.push_str(&format!("tags: [{list}]\n"));
    }
    if !summary.is_empty() {
        md.push_str(&format!("summary: {}\n", yaml_quote(&summary)));
    }
    md.push_str("---\n\n");
    md.push_str(&format!("# {}\n\n", row.title));
    md.push_str(&row.content);
    if !md.ends_with('\n') {
        md.push('\n');
    }

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/markdown; charset=utf-8")
        .header(header::CACHE_CONTROL, "public, max-age=300")
        .body(axum::body::Body::from(md))
        .unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_and_yaml_helpers_escape_special_characters() {
        assert_eq!(xml_escape("a < b & \"c\""), "a &lt; b &amp; &quot;c&quot;");
        assert_eq!(yaml_quote("line1\n\"quoted\""), "\"line1 \\\"quoted\\\"\"");
    }

    #[test]
    fn rfc2822_formats_with_shanghai_offset() {
        let dt = chrono::NaiveDate::from_ymd_opt(2026, 12, 13)
            .unwrap()
            .and_hms_opt(18, 30, 0)
            .unwrap();
        let formatted = format_rfc2822_shanghai(dt);
        assert!(formatted.contains("13 Dec 2026 18:30:00 +0800"), "{formatted}");
    }

    #[test]
    fn db_metadata_overrides_env_fallback() {
        let mut info = HashMap::new();
        info.insert("site_title".into(), "DB Title".into());
        info.insert("site_description".into(), "DB Desc".into());
        info.insert("author".into(), "DB Author".into());
        info.insert("blog_title".into(), "Prefix".into());

        let meta = resolve_site_meta_from_map(
            &info,
            Some("Env Title".into()),
            Some("Env Desc".into()),
            Some("Env Author".into()),
        );
        assert_eq!(meta.title, "DB Title");
        assert_eq!(meta.description, "DB Desc");
        assert_eq!(meta.author, "DB Author");

        // Without site_title, env SITE_TITLE takes precedence over navbar prefix blog_title.
        info.remove("site_title");
        let meta = resolve_site_meta_from_map(
            &info,
            Some("Env Title".into()),
            None,
            None,
        );
        assert_eq!(meta.title, "Env Title");
    }

    #[test]
    fn render_index_html_injects_escaped_meta_and_bootstrap_json() {
        let tpl = r#"<!doctype html>
<html>
  <head>
    <meta data-rh="true" name="description" content="old" />
    <meta data-rh="true" property="og:site_name" content="old" />
    <meta data-rh="true" property="og:title" content="old" />
    <meta data-rh="true" property="og:description" content="old" />
    <meta data-rh="true" name="twitter:title" content="old" />
    <meta data-rh="true" name="twitter:description" content="old" />
    <link rel="alternate" type="application/rss+xml" title="old" href="http://localhost/rss.xml" />
    <title>old</title>
  </head>
  <body></body>
</html>"#;
        let meta = SiteMeta {
            title: r#"Saudade "Blog""#.into(),
            description: r#"Line </script> & <tag>"#.into(),
            author: "Sora".into(),
            github: String::new(),
            bilibili: String::new(),
        };
        let html = render_index_html(tpl, &meta, Some("https://saudade.site/"));
        assert!(html.contains(r#"<title>Saudade &quot;Blog&quot;</title>"#));
        assert!(html.contains(r#"content="Line &lt;/script&gt; &amp; &lt;tag&gt;""#));
        assert!(html.contains(r#"<meta name="author" content="Sora" />"#));
        assert!(html.contains(r#"href="https://saudade.site/rss.xml""#));
        assert!(html.contains(r#"content="https://saudade.site/""#));
        assert!(html.contains(r#"content="https://saudade.site/logo.png""#));
        assert!(html.contains(r#"<script id="saudade-site-meta" type="application/json">"#));
        assert!(!html.contains(r#"Line </script>"#));
        assert!(html.contains(r#"\u003c/script\u003e"#));
    }
}
