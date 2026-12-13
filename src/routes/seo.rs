//! Dynamic SEO & GEO (Generative Engine Optimization) endpoints:
//! - `GET /rss.xml`        : RSS 2.0 feed of recent public articles
//! - `GET /llms.txt`       : llmstxt.org Markdown index of the site and public articles
//! - `GET /article/{slug}` : clean YAML-frontmatter Markdown source for `/article/{id}.md`

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::Response,
};
use chrono::{FixedOffset, TimeZone};
use sea_orm::{EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use std::{collections::HashMap, sync::Arc};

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

struct SiteMeta {
    title: String,
    description: String,
    author: String,
    github: String,
    bilibili: String,
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn yaml_quote(input: &str) -> String {
    let cleaned = input.replace('\r', " ").replace('\n', " ");
    let escaped = cleaned.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

async fn load_site_meta(db: &sea_orm::DatabaseConnection) -> SiteMeta {
    let info: HashMap<String, String> = web_info::Entity::find()
        .all(db)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|row| (row.key_name, row.value.trim().to_owned()))
        .collect();

    let pick = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|k| info.get(*k).filter(|v| !v.is_empty()).cloned())
    };

    let title = env_non_empty("SITE_TITLE")
        .or_else(|| pick(&["blog_title", "blogTitle", "title"]))
        .unwrap_or_else(|| "Blog".to_owned());
    let description = env_non_empty("SITE_DESCRIPTION")
        .or_else(|| pick(&["site_description", "blogDescription", "description"]))
        .unwrap_or_else(|| "Personal blog and notes.".to_owned());
    let author = env_non_empty("SITE_AUTHOR")
        .or_else(|| pick(&["author", "nickname"]))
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
}
