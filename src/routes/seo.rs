//! Dynamic SEO & AEO/GEO (Answer/Generative Engine Optimization) endpoints:
//! - `GET /_site/index.html` : SPA HTML shell with runtime DB-backed site metadata & bootstrap JSON
//! - `GET /_site/home`       : Homepage HTML shell with `WebSite` JSON-LD & public article index snapshot
//! - `GET /article/{id}`     : Article HTML shell with `BlogPosting` JSON-LD, `.md` alternate link & safe semantic snapshot (404 if missing/private)
//! - `GET /category/{slug}`  : Category HTML shell with `CollectionPage` JSON-LD & article list snapshot (404 if missing)
//! - `GET /rss.xml`          : RSS 2.0 feed of recent public articles
//! - `GET /llms.txt`         : llmstxt.org Markdown index of the site and public articles
//! - `GET /article/{id}.md`  : clean YAML-frontmatter Markdown source for AEO/LLM crawlers

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::Response,
};
use chrono::{FixedOffset, TimeZone};
use sea_orm::{
    sea_query::Expr, ColumnTrait, EntityTrait, FromQueryResult, QueryFilter, QueryOrder,
    QuerySelect,
};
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
const HOME_SNAPSHOT_LIMIT: u64 = 30;
const CATEGORY_SNAPSHOT_LIMIT: u64 = 50;
const ARTICLE_SNAPSHOT_MAX_CHARS: usize = 24_000;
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

#[derive(FromQueryResult)]
struct SeoNoteRow {
    id: i32,
    title: String,
    description: Option<String>,
    content_preview: String,
    category_id: Option<i32>,
    created_at: chrono::NaiveDateTime,
    updated_at: chrono::NaiveDateTime,
}

fn select_seo_note_summary(select: sea_orm::Select<note::Entity>) -> sea_orm::Select<note::Entity> {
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
        .column(note::Column::CreatedAt)
        .column(note::Column::UpdatedAt)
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
        if let Some((fetched_at, meta)) = guard.as_ref()
            && fetched_at.elapsed() < SITE_META_TTL {
                return meta.clone();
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
        if let Some((cached_path, cached_mtime, cached_html)) = guard.as_ref()
            && cached_path == &path && cached_mtime.is_some() && cached_mtime == &mtime {
                return Ok(cached_html.clone());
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

fn resolve_safe_image_url(raw_cover: &str, base: Option<&str>) -> Option<String> {
    let fallback = base.map(|b| format!("{}/logo.png", b.trim_end_matches('/')));
    let trimmed = raw_cover.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_control() || c == '"' || c == '\'' || c == '<' || c == '>')
    {
        return fallback;
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return Some(trimmed.to_owned());
    }
    if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        if let Some(b) = base {
            return Some(format!("{}{trimmed}", b.trim_end_matches('/')));
        }
        return Some(trimmed.to_owned());
    }
    fallback
}

/// Remove HTML tag syntax (`<tag ...>`, `</tag>`, `<!-- ... -->`) while preserving
/// plain math comparisons like `a < b && c > d`; caller still runs `html_escape`.
fn strip_inline_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<'
            && let Some(&next) = chars.peek()
                && (next.is_ascii_alphabetic() || next == '/' || next == '!') {
                    for inner in chars.by_ref() {
                        if inner == '>' {
                            break;
                        }
                    }
                    continue;
                }
        out.push(ch);
    }
    out
}

fn is_safe_link_href(raw: &str) -> bool {
    let href = raw.trim();
    if href.is_empty()
        || href
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
    {
        return false;
    }
    if href.starts_with('/') {
        return !href.starts_with("//");
    }
    href.starts_with("https://") || href.starts_with("http://")
}

fn strip_md_inline_markers(text: &str) -> String {
    text.replace("**", "").replace("__", "").replace('`', "")
}

fn is_thematic_break(trimmed: &str) -> bool {
    if trimmed.len() < 3 {
        return false;
    }
    let first = trimmed.as_bytes()[0];
    if !matches!(first, b'-' | b'*' | b'_') {
        return false;
    }
    let count = trimmed.bytes().filter(|&b| b == first).count();
    count >= 3 && trimmed.bytes().all(|b| b == first || b == b' ')
}

/// Render inline Markdown links `[text](url)` into safe HTML-escaped `<a>` elements
/// while stripping raw `**`/`__`/`` ` `` markers and blocking unsafe URL schemes.
fn render_inline_markdown_safe(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(open_bracket) = rest.find('[') {
        let is_image = open_bracket > 0 && rest.as_bytes()[open_bracket - 1] == b'!';
        let prefix_end = if is_image {
            open_bracket - 1
        } else {
            open_bracket
        };
        let after_open = &rest[open_bracket + 1..];
        let Some(close_bracket) = after_open.find("](") else {
            out.push_str(&html_escape(&strip_md_inline_markers(
                &rest[..open_bracket + 1],
            )));
            rest = after_open;
            continue;
        };
        let label = &after_open[..close_bracket];
        let after_mid = &after_open[close_bracket + 2..];
        let Some(close_paren) = after_mid.find(')') else {
            out.push_str(&html_escape(&strip_md_inline_markers(
                &rest[..open_bracket + 1],
            )));
            rest = after_open;
            continue;
        };
        let href = after_mid[..close_paren].trim();
        out.push_str(&html_escape(&strip_md_inline_markers(&rest[..prefix_end])));
        let clean_label = strip_md_inline_markers(label);
        if !is_image && !clean_label.trim().is_empty() && is_safe_link_href(href) {
            out.push_str(r#"<a href=""#);
            out.push_str(&html_escape(href));
            out.push_str(r#"">"#);
            out.push_str(&html_escape(&clean_label));
            out.push_str("</a>");
        } else if !clean_label.is_empty() {
            out.push_str(&html_escape(&clean_label));
        }
        rest = &after_mid[close_paren + 1..];
    }

    if !rest.is_empty() {
        out.push_str(&html_escape(&strip_md_inline_markers(rest)));
    }
    out
}

fn author_person_json(meta: &SiteMeta, home: Option<&str>) -> Option<serde_json::Value> {
    if meta.author.trim().is_empty() {
        return None;
    }
    let mut person = serde_json::json!({
        "@type": "Person",
        "name": meta.author,
    });
    if let Some(url) = home {
        person["url"] = serde_json::json!(url);
    }
    let same_as: Vec<&str> = [meta.github.as_str(), meta.bilibili.as_str()]
        .into_iter()
        .map(str::trim)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .collect();
    if !same_as.is_empty() {
        person["sameAs"] = serde_json::json!(same_as);
    }
    Some(person)
}

/// Convert Markdown into strictly HTML-escaped semantic blocks (`h2`..`h4`, `p`, `pre>code`)
/// with safe `<a href>` internal/external links for search & AI crawlers. Never emits raw HTML.
fn markdown_to_safe_semantic_html(md: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut consumed = 0usize;
    let mut in_code_fence = false;
    let mut code_buf = String::new();
    let mut para_buf = String::new();

    let flush_para = |out: &mut String, para_buf: &mut String, consumed: &mut usize| {
        let cleaned = strip_inline_html_tags(para_buf).trim().to_owned();
        para_buf.clear();
        if cleaned.is_empty() || *consumed >= max_chars {
            return;
        }
        let remain = max_chars.saturating_sub(*consumed);
        let slice: String = cleaned.chars().take(remain).collect();
        *consumed += slice.chars().count();
        out.push_str("<p>");
        out.push_str(&render_inline_markdown_safe(&slice));
        out.push_str("</p>\n");
    };

    let flush_code = |out: &mut String, code_buf: &mut String, consumed: &mut usize| {
        let trimmed = code_buf.trim_end();
        if !trimmed.is_empty() && *consumed < max_chars {
            let remain = max_chars.saturating_sub(*consumed);
            let slice: String = trimmed.chars().take(remain).collect();
            *consumed += slice.chars().count();
            out.push_str("<pre><code>");
            out.push_str(&html_escape(&slice));
            out.push_str("</code></pre>\n");
        }
        code_buf.clear();
    };

    for raw_line in md.lines() {
        if consumed >= max_chars {
            break;
        }
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if in_code_fence {
                flush_code(&mut out, &mut code_buf, &mut consumed);
                in_code_fence = false;
            } else {
                flush_para(&mut out, &mut para_buf, &mut consumed);
                in_code_fence = true;
            }
            continue;
        }
        if in_code_fence {
            if !code_buf.is_empty() {
                code_buf.push('\n');
            }
            code_buf.push_str(raw_line);
            continue;
        }
        if trimmed.is_empty() || is_thematic_break(trimmed) {
            flush_para(&mut out, &mut para_buf, &mut consumed);
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            flush_para(&mut out, &mut para_buf, &mut consumed);
            let heading_text = strip_inline_html_tags(trimmed[hashes..].trim())
                .trim()
                .to_owned();
            if !heading_text.is_empty() {
                let tag = match hashes {
                    1 | 2 => "h2",
                    3 => "h3",
                    _ => "h4",
                };
                let remain = max_chars.saturating_sub(consumed);
                let slice: String = heading_text.chars().take(remain).collect();
                consumed += slice.chars().count();
                out.push('<');
                out.push_str(tag);
                out.push('>');
                out.push_str(&render_inline_markdown_safe(&slice));
                out.push_str("</");
                out.push_str(tag);
                out.push_str(">\n");
            }
            continue;
        }
        let line_text = trimmed.trim_start_matches('>').trim();
        if line_text.is_empty() {
            flush_para(&mut out, &mut para_buf, &mut consumed);
            continue;
        }
        if !para_buf.is_empty() {
            para_buf.push(' ');
        }
        para_buf.push_str(line_text);
    }

    if in_code_fence {
        flush_code(&mut out, &mut code_buf, &mut consumed);
    } else {
        flush_para(&mut out, &mut para_buf, &mut consumed);
    }
    out
}

fn inject_root_snapshot(html: &str, snapshot: &str) -> String {
    if snapshot.is_empty() {
        return html.to_owned();
    }
    let needle = r#"<div id="root"></div>"#;
    if let Some(pos) = html.find(needle) {
        let mut out = String::with_capacity(html.len() + snapshot.len());
        out.push_str(&html[..pos]);
        out.push_str(r#"<div id="root">"#);
        out.push_str(snapshot);
        out.push_str("</div>");
        out.push_str(&html[pos + needle.len()..]);
        return out;
    }
    html.to_owned()
}

struct PageSeoOverrides<'a> {
    title: String,
    description: String,
    canonical_url: Option<String>,
    og_type: &'a str,
    og_image: Option<String>,
    robots: &'a str,
    extra_head_tags: Vec<String>,
    json_ld: Option<serde_json::Value>,
    root_snapshot_html: String,
}

fn render_page_html(
    template: &str,
    meta: &SiteMeta,
    site_url: Option<&str>,
    overrides: PageSeoOverrides<'_>,
) -> String {
    let mut out = render_index_html(template, meta, site_url);
    let esc_title = html_escape(&overrides.title);
    let esc_desc = html_escape(&overrides.description);
    let esc_robots = html_escape(overrides.robots);
    let esc_og_type = html_escape(overrides.og_type);
    let mut extra_head = String::new();

    let (next, found) = replace_title_tag(&out, &esc_title);
    out = next;
    if !found {
        extra_head.push_str(&format!("    <title>{esc_title}</title>\n"));
    }

    let replacements: Vec<(&str, String)> = vec![
        (
            r#"name="description""#,
            format!(r#"<meta data-rh="true" name="description" content="{esc_desc}" />"#),
        ),
        (
            r#"name="robots""#,
            format!(r#"<meta data-rh="true" name="robots" content="{esc_robots}" />"#),
        ),
        (
            r#"property="og:type""#,
            format!(r#"<meta data-rh="true" property="og:type" content="{esc_og_type}" />"#),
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
    ];

    for (needle, tag) in replacements {
        let (next, found) = replace_html_tag(&out, "<meta", needle, &tag);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {tag}\n"));
        }
    }

    if let Some(ref canonical) = overrides.canonical_url {
        let esc_url = html_escape(canonical);
        let og_url = format!(r#"<meta data-rh="true" property="og:url" content="{esc_url}" />"#);
        let (next, found) = replace_html_tag(&out, "<meta", r#"property="og:url""#, &og_url);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {og_url}\n"));
        }
        let canonical_tag = format!(r#"<link data-rh="true" rel="canonical" href="{esc_url}" />"#);
        let (next, found) = replace_html_tag(&out, "<link", r#"rel="canonical""#, &canonical_tag);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {canonical_tag}\n"));
        }
    }

    if let Some(ref img) = overrides.og_image {
        let esc_img = html_escape(img);
        let og_img = format!(r#"<meta data-rh="true" property="og:image" content="{esc_img}" />"#);
        let (next, found) = replace_html_tag(&out, "<meta", r#"property="og:image""#, &og_img);
        out = next;
        if !found {
            extra_head.push_str(&format!("    {og_img}\n"));
        }
        extra_head.push_str(&format!(
            "    <meta data-rh=\"true\" name=\"twitter:image\" content=\"{esc_img}\" />\n"
        ));
    }

    for tag in &overrides.extra_head_tags {
        extra_head.push_str("    ");
        extra_head.push_str(tag);
        extra_head.push('\n');
    }

    if let Some(ref ld) = overrides.json_ld {
        extra_head.push_str(&format!(
            "    <script data-rh=\"true\" type=\"application/ld+json\">{}</script>\n",
            safe_inline_json(ld)
        ));
    }

    if !extra_head.is_empty() {
        if let Some(pos) = out.find("</head>") {
            let mut injected = String::with_capacity(out.len() + extra_head.len());
            injected.push_str(&out[..pos]);
            injected.push_str(&extra_head);
            injected.push_str(&out[pos..]);
            out = injected;
        } else {
            out.push_str(&extra_head);
        }
    }

    inject_root_snapshot(&out, &overrides.root_snapshot_html)
}

fn render_not_found_html(template: &str, meta: &SiteMeta, site_url: Option<&str>) -> Response {
    let html = render_page_html(
        template,
        meta,
        site_url,
        PageSeoOverrides {
            title: format!("页面未找到 - {}", meta.title),
            description: meta.description.clone(),
            canonical_url: None,
            og_type: "website",
            og_image: None,
            robots: "noindex, nofollow",
            extra_head_tags: vec![],
            json_ld: None,
            root_snapshot_html: "<main><h1>404 - 页面未找到</h1></main>".to_owned(),
        },
    );
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
        .header("X-Robots-Tag", "noindex, nofollow")
        .body(axum::body::Body::from(html))
        .unwrap()
}

/// `GET /_site/not-found` — True HTTP 404 SPA shell for unknown frontend paths (eliminates Soft 404).
pub async fn serve_not_found_html(State(st): State<Arc<AppState>>) -> Result<Response, StatusCode> {
    let template = load_index_template().await.map_err(|error| {
        tracing::error!(event = "not_found_html_read_failed", %error);
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let meta = load_site_meta(&st.db).await;
    let site = site_base();
    Ok(render_not_found_html(
        &template,
        &meta,
        site.as_ref().map(|u| u.as_str()),
    ))
}

/// `GET /_site/home` — Homepage HTML shell with `WebSite` JSON-LD and semantic article links for crawlers.
pub async fn serve_home_html(State(st): State<Arc<AppState>>) -> Result<Response, StatusCode> {
    let template = load_index_template().await.map_err(|error| {
        tracing::error!(event = "home_html_read_failed", %error);
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let meta = load_site_meta(&st.db).await;
    let site = site_base();
    let base_str = site.as_ref().map(|u| u.as_str());

    let notes = select_seo_note_summary(note::Entity::find().filter(public_condition()))
        .order_by_desc(note::Column::IsTop)
        .order_by_desc(note::Column::CreatedAt)
        .order_by_desc(note::Column::Id)
        .limit(HOME_SNAPSHOT_LIMIT)
        .into_model::<SeoNoteRow>()
        .all(&st.db)
        .await
        .unwrap_or_default();

    let mut snapshot = format!(
        "<main><h1>{}</h1><p>{}</p><section aria-label=\"最新文章\"><ul>",
        html_escape(&meta.title),
        html_escape(&meta.description),
    );
    for row in &notes {
        let summary = article_summary(&row.description, &row.content_preview);
        snapshot.push_str(&format!(
            "<li><a href=\"/article/{}\">{}</a> — {}</li>",
            row.id,
            html_escape(&row.title),
            html_escape(&summary),
        ));
    }
    snapshot.push_str("</ul></section></main>");

    let mut extra_head_tags = Vec::new();
    let canonical_url = site.as_ref().map(|s| page_url(s, &[]));
    if let Some(ref s) = site {
        let llms_url = html_escape(&page_url(s, &["llms.txt"]));
        extra_head_tags.push(format!(
            r#"<link rel="alternate" type="text/plain" title="LLMs Index" href="{llms_url}" />"#
        ));
    }

    let json_ld = canonical_url.as_ref().map(|home| {
        let author = author_person_json(&meta, Some(home));
        let mut website = serde_json::json!({
            "@type": "WebSite",
            "name": meta.title,
            "description": meta.description,
            "url": home,
            "inLanguage": "zh-CN",
        });
        let mut blog = serde_json::json!({
            "@type": "Blog",
            "name": meta.title,
            "description": meta.description,
            "url": home,
            "inLanguage": "zh-CN",
        });
        if let Some(ref person) = author {
            website["author"] = person.clone();
            blog["author"] = person.clone();
        }
        serde_json::json!({
            "@context": "https://schema.org",
            "@graph": [website, blog],
        })
    });

    let rendered = render_page_html(
        &template,
        &meta,
        base_str,
        PageSeoOverrides {
            title: meta.title.clone(),
            description: meta.description.clone(),
            canonical_url,
            og_type: "website",
            og_image: base_str.map(|b| format!("{}/logo.png", b.trim_end_matches('/'))),
            robots: "index, follow",
            extra_head_tags,
            json_ld,
            root_snapshot_html: snapshot,
        },
    );

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
        .body(axum::body::Body::from(rendered))
        .unwrap())
}

/// `GET /article/{slug}` — serves `/article/{id}.md` as clean Markdown and `/article/{id}` as SSR SEO/AEO HTML.
pub async fn article_route(
    state: State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Response, StatusCode> {
    if slug.ends_with(".md") {
        return article_markdown(state, Path(slug)).await;
    }
    article_html(state, Path(slug)).await
}

async fn article_html(
    State(st): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Response, StatusCode> {
    let template = load_index_template().await.map_err(|error| {
        tracing::error!(event = "article_html_read_failed", %error);
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let meta = load_site_meta(&st.db).await;
    let site = site_base();
    let base_str = site.as_ref().map(|u| u.as_str());

    if slug.is_empty() || !slug.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(render_not_found_html(&template, &meta, base_str));
    }
    let Ok(id) = slug.parse::<i32>() else {
        return Ok(render_not_found_html(&template, &meta, base_str));
    };
    if id <= 0 {
        return Ok(render_not_found_html(&template, &meta, base_str));
    }

    let Some(row) = note::Entity::find_by_id(id)
        .filter(public_condition())
        .one(&st.db)
        .await
        .map_err(|error| {
            tracing::error!(event = "article_html_query_failed", %error, article_id = id);
            StatusCode::SERVICE_UNAVAILABLE
        })?
    else {
        return Ok(render_not_found_html(&template, &meta, base_str));
    };

    let cat = match row.category_id {
        Some(cid) => category::Entity::find_by_id(cid)
            .one(&st.db)
            .await
            .ok()
            .flatten(),
        None => None,
    };
    let tags = load_article_tags(&st.db, &[row.id])
        .await
        .unwrap_or_default()
        .remove(&row.id)
        .unwrap_or_default();

    let canonical = site
        .as_ref()
        .map(|s| page_url(s, &["article", &row.id.to_string()]));
    let md_url = site
        .as_ref()
        .map(|s| page_url(s, &["article", &format!("{}.md", row.id)]));
    let summary = {
        let s = article_summary(&row.description, &row.content);
        if s.is_empty() {
            meta.description.clone()
        } else {
            s
        }
    };
    let published_iso = row.created_at.format("%Y-%m-%dT%H:%M:%S+08:00").to_string();
    let modified_iso = row.updated_at.format("%Y-%m-%dT%H:%M:%S+08:00").to_string();
    let og_image = resolve_safe_image_url(row.cover.as_deref().unwrap_or(""), base_str);

    let mut extra_head_tags = vec![
        format!(
            r#"<meta data-rh="true" property="article:published_time" content="{}" />"#,
            html_escape(&published_iso)
        ),
        format!(
            r#"<meta data-rh="true" property="article:modified_time" content="{}" />"#,
            html_escape(&modified_iso)
        ),
    ];
    if let Some(ref md) = md_url {
        extra_head_tags.push(format!(
            r#"<link rel="alternate" type="text/markdown" title="{} (Markdown)" href="{}" />"#,
            html_escape(&row.title),
            html_escape(md)
        ));
    }

    let word_count = row.content.chars().filter(|c| !c.is_whitespace()).count();
    let home_url = site.as_ref().map(|s| page_url(s, &[]));
    let mut blog_posting = serde_json::json!({
        "@type": "BlogPosting",
        "headline": row.title,
        "description": summary,
        "datePublished": published_iso,
        "dateModified": modified_iso,
        "inLanguage": "zh-CN",
        "wordCount": word_count,
    });
    if let Some(ref c) = canonical {
        blog_posting["mainEntityOfPage"] = serde_json::json!({ "@type": "WebPage", "@id": c });
    }
    if let Some(ref img) = og_image {
        blog_posting["image"] = serde_json::json!(img);
    }
    if let Some(person) = author_person_json(&meta, home_url.as_deref()) {
        blog_posting["author"] = person;
    }
    if let Some(ref home) = home_url {
        blog_posting["isPartOf"] = serde_json::json!({
            "@type": "Blog",
            "name": meta.title,
            "url": home,
        });
    }
    if let Some(b) = base_str {
        blog_posting["publisher"] = serde_json::json!({
            "@type": "Organization",
            "name": meta.title,
            "logo": { "@type": "ImageObject", "url": format!("{}/logo.png", b.trim_end_matches('/')) }
        });
    }
    if let Some(ref c) = cat {
        blog_posting["articleSection"] = serde_json::json!(c.name);
    }
    if !tags.is_empty() {
        blog_posting["keywords"] = serde_json::json!(tags.join(", "));
    }

    let json_ld = if let Some(ref s) = site {
        let mut items = vec![serde_json::json!({
            "@type": "ListItem",
            "position": 1,
            "name": meta.title,
            "item": page_url(s, &[]),
        })];
        let mut pos = 2;
        if let Some(ref c) = cat {
            let cat_slug = c
                .path_name
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .unwrap_or(c.name.as_str());
            items.push(serde_json::json!({
                "@type": "ListItem",
                "position": pos,
                "name": c.name,
                "item": page_url(s, &["category", cat_slug]),
            }));
            pos += 1;
        }
        if let Some(ref canon) = canonical {
            items.push(serde_json::json!({
                "@type": "ListItem",
                "position": pos,
                "name": row.title,
                "item": canon,
            }));
        }
        Some(serde_json::json!({
            "@context": "https://schema.org",
            "@graph": [
                blog_posting,
                {
                    "@type": "BreadcrumbList",
                    "itemListElement": items,
                }
            ]
        }))
    } else {
        Some(serde_json::json!({
            "@context": "https://schema.org",
            "@graph": [blog_posting]
        }))
    };

    let body_html = markdown_to_safe_semantic_html(&row.content, ARTICLE_SNAPSHOT_MAX_CHARS);
    let mut snapshot = format!(
        "<main><article><header><h1>{}</h1><p><time datetime=\"{}\">{}</time>",
        html_escape(&row.title),
        html_escape(&published_iso),
        html_escape(&row.created_at.format("%Y-%m-%d").to_string()),
    );
    if !meta.author.is_empty() {
        snapshot.push_str(&format!(" · {}", html_escape(&meta.author)));
    }
    if let Some(ref c) = cat {
        snapshot.push_str(&format!(" · {}", html_escape(&c.name)));
    }
    snapshot.push_str("</p>");
    if !summary.is_empty() {
        snapshot.push_str(&format!("<p>{}</p>", html_escape(&summary)));
    }
    snapshot.push_str("</header><section>");
    snapshot.push_str(&body_html);
    snapshot.push_str("</section></article></main>");

    let rendered = render_page_html(
        &template,
        &meta,
        base_str,
        PageSeoOverrides {
            title: format!("{} - {}", row.title, meta.title),
            description: summary,
            canonical_url: canonical,
            og_type: "article",
            og_image,
            robots: "index, follow",
            extra_head_tags,
            json_ld,
            root_snapshot_html: snapshot,
        },
    );

    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store, no-cache, must-revalidate")
        .body(axum::body::Body::from(rendered))
        .unwrap())
}

/// `GET /category/{slug}` — Category HTML shell with `CollectionPage` JSON-LD & public article list.
pub async fn category_html(
    State(st): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Response, StatusCode> {
    let template = load_index_template().await.map_err(|error| {
        tracing::error!(event = "category_html_read_failed", %error);
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let meta = load_site_meta(&st.db).await;
    let site = site_base();
    let base_str = site.as_ref().map(|u| u.as_str());

    let trimmed = slug.trim();
    if trimmed.is_empty() {
        return Ok(render_not_found_html(&template, &meta, base_str));
    }
    let Some(cat) = category::Entity::find()
        .filter(category::Column::PathName.eq(trimmed))
        .one(&st.db)
        .await
        .map_err(|error| {
            tracing::error!(event = "category_html_query_failed", %error);
            StatusCode::SERVICE_UNAVAILABLE
        })?
    else {
        return Ok(render_not_found_html(&template, &meta, base_str));
    };

    let notes = note::Entity::find()
        .select_only()
        .column(note::Column::Id)
        .column(note::Column::Title)
        .filter(public_condition())
        .filter(note::Column::CategoryId.eq(cat.id))
        .order_by_desc(note::Column::IsTop)
        .order_by_desc(note::Column::CreatedAt)
        .order_by_desc(note::Column::Id)
        .limit(CATEGORY_SNAPSHOT_LIMIT)
        .into_tuple::<(i32, String)>()
        .all(&st.db)
        .await
        .unwrap_or_default();

    let canonical = site.as_ref().map(|s| page_url(s, &["category", trimmed]));
    let desc = cat
        .introduce
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{} 分类下的全部公开文章 - {}", cat.name, meta.title));

    let mut snapshot = format!(
        "<main><h1>{}</h1><p>{}</p><ul>",
        html_escape(&cat.name),
        html_escape(&desc),
    );
    for (note_id, title) in &notes {
        snapshot.push_str(&format!(
            "<li><a href=\"/article/{}\">{}</a></li>",
            note_id,
            html_escape(title),
        ));
    }
    snapshot.push_str("</ul></main>");

    let json_ld = canonical.as_ref().map(|url| {
        serde_json::json!({
            "@context": "https://schema.org",
            "@type": "CollectionPage",
            "name": cat.name,
            "description": desc,
            "url": url,
            "inLanguage": "zh-CN",
        })
    });

    let rendered = render_page_html(
        &template,
        &meta,
        base_str,
        PageSeoOverrides {
            title: format!("{} - {}", cat.name, meta.title),
            description: desc,
            canonical_url: canonical,
            og_type: "website",
            og_image: base_str.map(|b| format!("{}/logo.png", b.trim_end_matches('/'))),
            robots: "index, follow",
            extra_head_tags: vec![],
            json_ld,
            root_snapshot_html: snapshot,
        },
    );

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

    let notes = select_seo_note_summary(note::Entity::find().filter(public_condition()))
        .order_by_desc(note::Column::CreatedAt)
        .order_by_desc(note::Column::Id)
        .limit(RSS_ITEM_LIMIT)
        .into_model::<SeoNoteRow>()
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
        let summary = article_summary(&row.description, &row.content_preview);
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

    let notes = select_seo_note_summary(note::Entity::find().filter(public_condition()))
        .order_by_desc(note::Column::UpdatedAt)
        .order_by_desc(note::Column::Id)
        .limit(LLMS_ITEM_LIMIT)
        .into_model::<SeoNoteRow>()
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
        let summary = article_summary(&row.description, &row.content_preview).replace('\n', " ");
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

    #[test]
    fn markdown_semantic_snapshot_escapes_html_and_blocks_xss() {
        let md = "# Intro\n\nHello <script>alert(1)</script> world <img src=x onerror=alert(2)>.\n\n## Details\n\n```rust\nfn main() { println!(\"<a>\"); }\n```";
        let html = markdown_to_safe_semantic_html(md, 4096);
        assert!(html.contains("<h2>Intro</h2>"));
        assert!(html.contains("<h2>Details</h2>"));
        assert!(html.contains("<pre><code>fn main() { println!(&quot;&lt;a&gt;&quot;); }</code></pre>"));
        assert!(!html.contains("<script"));
        assert!(!html.contains("onerror="));
        assert!(!html.contains("<img"));
    }

    #[test]
    fn markdown_semantic_snapshot_renders_safe_links_and_strips_rules() {
        let md = "见[《Agent 架构》](/article/168)与[恶意](javascript:alert(1))和**重点**。\n\n---\n\n> 引用文字";
        let html = markdown_to_safe_semantic_html(md, 4096);
        assert!(html.contains(r#"<a href="/article/168">《Agent 架构》</a>"#), "{html}");
        assert!(!html.contains("javascript:"), "{html}");
        assert!(html.contains("恶意"), "{html}");
        assert!(!html.contains("**重点**"), "{html}");
        assert!(html.contains("重点"), "{html}");
        assert!(!html.contains("<p>---</p>"), "{html}");
        assert!(html.contains("<p>引用文字</p>"), "{html}");
    }

    #[test]
    fn author_person_json_filters_safe_same_as_urls() {
        let meta = SiteMeta {
            title: "Saudade Blog".into(),
            description: "desc".into(),
            author: "Sora".into(),
            github: "https://github.com/BigLeopardCat".into(),
            bilibili: "javascript:evil()".into(),
        };
        let node = author_person_json(&meta, Some("https://saudade.site/")).unwrap();
        assert_eq!(node["url"], "https://saudade.site/");
        assert_eq!(node["sameAs"], serde_json::json!(["https://github.com/BigLeopardCat"]));
    }

    #[test]
    fn safe_image_url_rejects_javascript_and_resolves_relative_paths() {
        assert_eq!(
            resolve_safe_image_url("javascript:alert(1)", Some("https://saudade.site")),
            Some("https://saudade.site/logo.png".into())
        );
        assert_eq!(
            resolve_safe_image_url("/uploads/cover.png", Some("https://saudade.site/")),
            Some("https://saudade.site/uploads/cover.png".into())
        );
        assert_eq!(
            resolve_safe_image_url("https://cdn.example.com/a.webp", Some("https://saudade.site")),
            Some("https://cdn.example.com/a.webp".into())
        );
    }

    #[test]
    fn render_page_html_injects_article_meta_json_ld_and_root_snapshot() {
        let tpl = r#"<!doctype html>
<html>
  <head>
    <meta data-rh="true" name="description" content="old" />
    <meta data-rh="true" name="robots" content="index, follow" />
    <meta data-rh="true" property="og:site_name" content="old" />
    <meta data-rh="true" property="og:title" content="old" />
    <meta data-rh="true" property="og:description" content="old" />
    <meta data-rh="true" property="og:url" content="old" />
    <meta data-rh="true" property="og:type" content="website" />
    <meta data-rh="true" property="og:image" content="old" />
    <meta data-rh="true" name="twitter:title" content="old" />
    <meta data-rh="true" name="twitter:description" content="old" />
    <title>old</title>
  </head>
  <body><div id="root"></div></body>
</html>"#;
        let meta = SiteMeta {
            title: "Saudade".into(),
            description: "Site desc".into(),
            author: "Sora".into(),
            github: String::new(),
            bilibili: String::new(),
        };
        let html = render_page_html(
            tpl,
            &meta,
            Some("https://saudade.site"),
            PageSeoOverrides {
                title: "Rust SSR </script> - Saudade".into(),
                description: "Summary & <tag>".into(),
                canonical_url: Some("https://saudade.site/article/42".into()),
                og_type: "article",
                og_image: Some("https://saudade.site/uploads/c.png".into()),
                robots: "index, follow",
                extra_head_tags: vec![
                    r#"<link rel="alternate" type="text/markdown" href="https://saudade.site/article/42.md" />"#.into(),
                ],
                json_ld: Some(serde_json::json!({
                    "@context": "https://schema.org",
                    "@type": "BlogPosting",
                    "headline": "Rust SSR </script>",
                })),
                root_snapshot_html: "<main><article><h1>Rust SSR</h1></article></main>".into(),
            },
        );
        assert!(html.contains("<title>Rust SSR &lt;/script&gt; - Saudade</title>"));
        assert!(html.contains(r#"property="og:type" content="article""#));
        assert!(html.contains(r#"rel="canonical" href="https://saudade.site/article/42""#));
        assert!(html.contains(r#"type="text/markdown" href="https://saudade.site/article/42.md""#));
        assert!(html.contains(r#"type="application/ld+json""#));
        assert!(html.contains(r#"\u003c/script\u003e"#));
        assert!(html.contains(r#"<div id="root"><main><article><h1>Rust SSR</h1></article></main></div>"#));
    }
}
