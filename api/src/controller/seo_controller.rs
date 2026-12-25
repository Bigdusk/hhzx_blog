use axum::{
    body::to_bytes,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, html};
use sea_orm::{
    ColumnTrait, EntityTrait, Order, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

use crate::{
    controller::settings_controller::{read_settings, theme_color_or_default},
    entity::{article, article_slug_history, article_tags, category, tags, timeline, user},
    error::{AppError, AppResult},
    state::AppState,
    utils::{now, text::markdown_excerpt},
};

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn xml_escape(value: &str) -> String {
    escape_html(value)
}

/// Allow only web, mail and relative destinations in rendered Markdown.
///
/// `pulldown-cmark` escapes HTML attributes but deliberately leaves URL schemes to the caller.
/// Returning `false` for every other scheme prevents `javascript:`, `data:` and similar links from
/// being emitted into server-rendered pages.
fn markdown_url_is_safe(value: &str, allow_mailto: bool) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return true;
    }
    if value.chars().any(char::is_control) {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return true;
    }
    if allow_mailto && lower.starts_with("mailto:") {
        return true;
    }
    // Protocol-relative URLs are rejected so the output never depends on the page's scheme.
    if value.starts_with("//") {
        return false;
    }
    // A colon before the first path/query/fragment delimiter introduces a URL scheme. All schemes
    // other than the explicitly allowed ones above are rejected, including mixed-case variants.
    let boundary = value.find(['/', '?', '#']).unwrap_or(value.len());
    !value[..boundary].contains(':')
}

pub fn render_markdown_safe(markdown: &str) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_FOOTNOTES);
    let parser = Parser::new_ext(markdown, options).filter_map(|event| match event {
        Event::Html(_) | Event::InlineHtml(_) => None,
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => Some(Event::Start(Tag::Link {
            link_type,
            dest_url: if markdown_url_is_safe(&dest_url, true) {
                dest_url
            } else {
                CowStr::Borrowed("#")
            },
            title,
            id,
        })),
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => Some(Event::Start(Tag::Image {
            link_type,
            dest_url: if markdown_url_is_safe(&dest_url, false) {
                dest_url
            } else {
                CowStr::Borrowed("")
            },
            title,
            id,
        })),
        other => Some(other),
    });
    let mut output = String::new();
    html::push_html(&mut output, parser);
    output
}

fn absolute_url(public_url: &str, value: &str) -> String {
    if value.starts_with("http://") || value.starts_with("https://") {
        value.to_string()
    } else if value.starts_with('/') {
        format!("{public_url}{value}")
    } else {
        format!("{public_url}/{value}")
    }
}

fn public_article_url(state: &AppState, model: &article::Model) -> String {
    let slug = model.slug.clone().unwrap_or_else(|| model.id.to_string());
    format!("{}/article/{}", state.config.public_url, slug)
}

async fn find_published_article(state: &AppState, id_or_slug: &str) -> AppResult<article::Model> {
    let mut query = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null());
    if let Ok(id) = id_or_slug.parse::<i64>() {
        query = query.filter(article::Column::Id.eq(id));
    } else {
        query = query.filter(article::Column::Slug.eq(id_or_slug));
    }
    query
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在或尚未发布".to_string()))
}

fn html_response(body: String, status: StatusCode) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        body,
    )
        .into_response()
}

pub async fn prerender_article(
    State(state): State<AppState>,
    Path(id_or_slug): Path<String>,
) -> Response {
    match render_article_page(&state, &id_or_slug).await {
        Ok((_, body)) => html_response(body, StatusCode::OK),
        Err(_) => {
            if id_or_slug.parse::<i64>().is_err()
                && let Ok(Some(history)) = article_slug_history::Entity::find()
                    .filter(article_slug_history::Column::Slug.eq(id_or_slug))
                    .one(&state.db)
                    .await
                && let Ok(target) =
                    find_published_article(&state, &history.article_id.to_string()).await
            {
                let new_slug = target.slug.unwrap_or_else(|| target.id.to_string());
                let location = format!(
                    "{}/article/{new_slug}",
                    state.config.public_url.trim_end_matches('/')
                );
                return (
                    StatusCode::MOVED_PERMANENTLY,
                    [(header::LOCATION, location)],
                )
                    .into_response();
            }
            html_response(
                "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"robots\" content=\"noindex,nofollow\"><title>文章不存在</title></head><body><h1>文章不存在或尚未发布</h1></body></html>".to_string(),
                StatusCode::NOT_FOUND,
            )
        }
    }
}

async fn render_article_page(
    state: &AppState,
    id_or_slug: &str,
) -> AppResult<(article::Model, String)> {
    let model = find_published_article(state, id_or_slug).await?;
    let settings = read_settings(&state.db).await?;
    let site_name = settings.site_name.clone();
    let theme_color = theme_color_or_default(&settings.theme_color);
    let title = model
        .seo_title
        .clone()
        .unwrap_or_else(|| model.title.clone());
    let markdown = model.markdown.clone().unwrap_or_default();
    let description = model
        .seo_description
        .clone()
        .unwrap_or_else(|| markdown_excerpt(&markdown, 160));
    let card = crate::controller::article_controller::article_cards(&state.db, vec![model.clone()])
        .await?
        .pop()
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    let author_name = card.author_name.clone();
    let author_url = card.author_id.map(|id| {
        format!(
            "{}/author/{}",
            state.config.public_url.trim_end_matches('/'),
            id
        )
    });
    let author_avatar = card
        .author_avatar
        .as_deref()
        .map(|value| absolute_url(&state.config.public_url, value));
    let category_name = card.category_name.clone();
    let tag_names: Vec<String> = card.tags.iter().map(|tag| tag.name.clone()).collect();
    let keywords = model
        .seo_keywords
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| tag_names.join(", "));
    let article_url = public_article_url(state, &model);
    let canonical = model
        .canonical_url
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| article_url.clone());
    let image_value = model
        .og_image
        .clone()
        .or_else(|| model.cover.clone())
        .unwrap_or_default();
    let image = if image_value.is_empty() {
        String::new()
    } else {
        absolute_url(&state.config.public_url, &image_value)
    };
    let published = model
        .publish_time
        .map(|time| time.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default();
    let modified = model
        .update_time
        .map(|time| time.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default();
    let rendered = render_markdown_safe(&markdown);
    let mut posting = json!({
        "@type": "BlogPosting",
        "@id": format!("{canonical}#article"),
        "headline": title,
        "description": description,
        "image": if image.is_empty() { json!([]) } else { json!([image.clone()]) },
        "datePublished": published,
        "dateModified": modified,
        "url": canonical,
        "mainEntityOfPage": { "@type": "WebPage", "@id": canonical },
        "inLanguage": "zh-CN",
        "isAccessibleForFree": true,
        "author": {
            "@type": "Person",
            "name": author_name,
        },
        "publisher": {
            "@type": "Organization",
            "name": site_name,
            "url": format!("{}/", state.config.public_url.trim_end_matches('/')),
        },
        "articleSection": category_name,
        "keywords": tag_names.join(", "),
    });
    if let Some(author_url) = &author_url {
        posting["author"]["url"] = json!(author_url);
    }
    if let Some(avatar) = &author_avatar {
        posting["author"]["image"] = json!(avatar);
        posting["publisher"]["logo"] = json!({ "@type": "ImageObject", "url": avatar });
    }
    let base = state.config.public_url.trim_end_matches('/');
    let mut breadcrumb_items = vec![
        json!({ "@type": "ListItem", "position": 1, "name": "首页", "item": format!("{base}/") }),
    ];
    if let Some(category_id) = model.category_id {
        breadcrumb_items.push(json!({
            "@type": "ListItem",
            "position": breadcrumb_items.len() + 1,
            "name": category_name,
            "item": format!("{base}/category/{category_id}"),
        }));
    }
    breadcrumb_items.push(json!({
        "@type": "ListItem",
        "position": breadcrumb_items.len() + 1,
        "name": title,
        "item": canonical,
    }));
    let json_ld = json!({
        "@context": "https://schema.org",
        "@graph": [
            posting,
            { "@type": "BreadcrumbList", "itemListElement": breadcrumb_items },
        ],
    })
    .to_string()
    .replace('<', "\\u003c");
    let og_image = if image.is_empty() {
        String::new()
    } else {
        format!(
            "<meta property=\"og:image\" content=\"{0}\">\n<meta property=\"og:image:alt\" content=\"{1}\">\n<meta name=\"twitter:image\" content=\"{0}\">",
            escape_html(&image),
            escape_html(&title)
        )
    };
    let keywords_meta = if keywords.is_empty() {
        String::new()
    } else {
        format!(
            "<meta name=\"keywords\" content=\"{}\">",
            escape_html(&keywords)
        )
    };
    let article_tags_meta = tag_names
        .iter()
        .map(|tag| {
            format!(
                "<meta property=\"article:tag\" content=\"{}\">",
                escape_html(tag)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let author_meta = author_url
        .as_deref()
        .map(|url| {
            format!(
                "<meta property=\"article:author\" content=\"{}\">",
                escape_html(url)
            )
        })
        .unwrap_or_default();
    let body = format!(
        "<!doctype html>
<html lang=\"zh-CN\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<meta name=\"robots\" content=\"index,follow,max-image-preview:large,max-snippet:-1,max-video-preview:-1\">
<title>{title} - {site}</title>
<meta name=\"description\" content=\"{description}\">
{keywords_meta}
<link rel=\"canonical\" href=\"{canonical}\">
<link rel=\"alternate\" type=\"application/rss+xml\" title=\"{site} RSS\" href=\"{rss_url}\">
<meta property=\"og:type\" content=\"article\">
<meta property=\"og:site_name\" content=\"{site}\">
<meta property=\"og:title\" content=\"{title}\">
<meta property=\"og:description\" content=\"{description}\">
<meta property=\"og:url\" content=\"{canonical}\">
{og_image}
<meta name=\"twitter:card\" content=\"summary_large_image\">
<meta name=\"twitter:title\" content=\"{title}\">
<meta name=\"twitter:description\" content=\"{description}\">
<meta property=\"article:published_time\" content=\"{published}\">
<meta property=\"article:modified_time\" content=\"{modified}\">
<meta property=\"article:section\" content=\"{category}\">
{author_meta}
{article_tags_meta}
<script type=\"application/ld+json\">{json_ld}</script>
<style>
:root{{--ink:#1d231f;--muted:#6e766d;--line:#ddd6c6;--accent:{theme_color};--bg:#f5f2e9}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--ink);font-family:system-ui,-apple-system,\"PingFang SC\",\"Microsoft YaHei\",sans-serif;line-height:1.85}}
header{{border-bottom:1px solid var(--line);background:#fffdf8}}header .inner{{max-width:860px;margin:0 auto;padding:18px 24px;display:flex;justify-content:space-between;align-items:center}}
header a{{color:inherit;text-decoration:none;font-weight:800}}main{{max-width:860px;margin:40px auto;padding:0 24px 80px}}
h1{{font-family:Georgia,\"Songti SC\",serif;font-size:clamp(32px,6vw,50px);line-height:1.25;margin:0 0 12px}}.meta{{color:var(--muted);font-size:14px;margin-bottom:28px}}
article{{background:#fffdf8;border:1px solid var(--line);border-radius:20px;padding:34px 40px;overflow-wrap:anywhere}}article img{{max-width:100%;height:auto;border-radius:12px}}pre{{overflow:auto;padding:16px;border-radius:12px;background:#1b211c;color:#f2efe5}}code{{font-family:ui-monospace,Consolas,monospace}}blockquote{{margin:18px 0;padding:10px 18px;border-left:4px solid var(--accent);background:#fff1ca}}a{{color:#9b7007}}footer{{margin-top:28px;text-align:center;color:var(--muted);font-size:13px}}
</style>
</head>
<body>
<header><div class=\"inner\"><a href=\"{public_url}/\">{site}</a><a href=\"{canonical}\">文章阅读页</a></div></header>
<main>
<h1>{title}</h1>
<div class=\"meta\">{site} · 发布于 {published}</div>
<article>{rendered}</article>
<footer><a href=\"{canonical}\">在 {site} 阅读与评论</a></footer>
</main>
</body>
</html>",
        title = escape_html(&title),
        site = escape_html(&site_name),
        description = escape_html(&description),
        keywords_meta = keywords_meta,
        canonical = escape_html(&canonical),
        og_image = og_image,
        published = published,
        modified = modified,
        json_ld = json_ld,
        public_url = escape_html(&state.config.public_url),
        rendered = rendered,
        theme_color = theme_color,
        category = escape_html(&category_name),
        rss_url = escape_html(&format!("{}/rss.xml", state.config.public_url.trim_end_matches('/'))),
    );
    Ok((model, body))
}

pub async fn sitemap(State(state): State<AppState>) -> Response {
    if !crate::services::features::effective(&state)
        .await
        .map(|features| features.sitemap_enabled)
        .unwrap_or(true)
    {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "sitemap is disabled",
        )
            .into_response();
    }
    if let Some(body) = state.cache.get::<String>("seo:sitemap") {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
            body,
        )
            .into_response();
    }
    match build_sitemap(&state).await {
        Ok(body) => {
            state.cache.set(
                "seo:sitemap".to_string(),
                body.clone(),
                std::time::Duration::from_secs(60),
            );
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
                body,
            )
                .into_response()
        }
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "sitemap generation failed",
        )
            .into_response(),
    }
}

async fn build_sitemap(state: &AppState) -> AppResult<String> {
    let base = &state.config.public_url;
    let mut urls: Vec<(String, Option<String>, &str)> = vec![
        (format!("{base}/"), None, "daily"),
        (format!("{base}/archive"), None, "weekly"),
        (format!("{base}/timeline"), None, "weekly"),
    ];
    let articles = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .order_by(article::Column::UpdateTime, Order::Desc)
        .all(&state.db)
        .await?;
    let published_ids: Vec<i64> = articles.iter().map(|item| item.id).collect();
    let author_ids: HashSet<i64> = articles.iter().filter_map(|item| item.user_id).collect();
    let category_ids: HashSet<i64> = articles
        .iter()
        .filter_map(|item| item.category_id)
        .collect();
    let used_tag_ids: HashSet<i64> = if published_ids.is_empty() {
        HashSet::new()
    } else {
        article_tags::Entity::find()
            .filter(article_tags::Column::ArticleId.is_in(published_ids))
            .all(&state.db)
            .await?
            .into_iter()
            .map(|link| link.tag_id)
            .collect()
    };
    for item in articles {
        let loc = public_article_url(state, &item);
        let lastmod = item
            .update_time
            .map(|time| time.format("%Y-%m-%dT%H:%M:%SZ").to_string());
        urls.push((loc, lastmod, "weekly"));
    }
    for row in category::Entity::find()
        .order_by_asc(category::Column::Id)
        .all(&state.db)
        .await?
    {
        if category_ids.contains(&row.id) {
            urls.push((format!("{base}/category/{}", row.id), None, "weekly"));
        }
    }
    for row in tags::Entity::find()
        .order_by_asc(tags::Column::Id)
        .all(&state.db)
        .await?
    {
        if used_tag_ids.contains(&row.id) {
            urls.push((format!("{base}/tag/{}", row.id), None, "weekly"));
        }
    }
    if !author_ids.is_empty() {
        let authors = user::Entity::find()
            .filter(user::Column::Id.is_in(author_ids.into_iter().collect::<Vec<_>>()))
            .order_by_asc(user::Column::Id)
            .all(&state.db)
            .await?;
        for author in authors {
            urls.push((format!("{base}/author/{}", author.id), None, "weekly"));
        }
    }
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for (loc, lastmod, freq) in urls {
        xml.push_str("  <url><loc>");
        xml.push_str(&xml_escape(&loc));
        xml.push_str("</loc>");
        if let Some(lastmod) = lastmod {
            xml.push_str(&format!("<lastmod>{lastmod}</lastmod>"));
        }
        xml.push_str(&format!("<changefreq>{freq}</changefreq></url>\n"));
    }
    xml.push_str("</urlset>");
    Ok(xml)
}

pub async fn rss(State(state): State<AppState>) -> Response {
    if !crate::services::features::effective(&state)
        .await
        .map(|features| features.rss_enabled)
        .unwrap_or(true)
    {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "RSS is disabled",
        )
            .into_response();
    }
    if let Some(body) = state.cache.get::<String>("seo:rss") {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")],
            body,
        )
            .into_response();
    }
    match build_rss(&state).await {
        Ok(body) => {
            state.cache.set(
                "seo:rss".to_string(),
                body.clone(),
                std::time::Duration::from_secs(60),
            );
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")],
                body,
            )
                .into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "rss generation failed").into_response(),
    }
}

async fn build_rss(state: &AppState) -> AppResult<String> {
    let settings = read_settings(&state.db).await?;
    let base = &state.config.public_url;
    let articles: Vec<article::Model> = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .order_by(article::Column::PublishTime, Order::Desc)
        .all(&state.db)
        .await?
        .into_iter()
        .take(30)
        .collect();
    let item_ids: Vec<i64> = articles.iter().map(|item| item.id).collect();
    let category_names: HashMap<i64, String> = category::Entity::find()
        .all(&state.db)
        .await?
        .into_iter()
        .map(|row| (row.id, row.category_name))
        .collect();
    let tag_names: HashMap<i64, String> = tags::Entity::find()
        .all(&state.db)
        .await?
        .into_iter()
        .map(|row| (row.id, row.tag_name))
        .collect();
    let mut item_tags: HashMap<i64, Vec<String>> = HashMap::new();
    if !item_ids.is_empty() {
        for link in article_tags::Entity::find()
            .filter(article_tags::Column::ArticleId.is_in(item_ids))
            .all(&state.db)
            .await?
        {
            if let Some(name) = tag_names.get(&link.tag_id) {
                item_tags
                    .entry(link.article_id)
                    .or_default()
                    .push(name.clone());
            }
        }
    }
    let last_build = articles
        .iter()
        .filter_map(|item| item.publish_time.or(item.update_time))
        .max()
        .unwrap_or_else(now)
        .format("%a, %d %b %Y %H:%M:%S +0000")
        .to_string();
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rss version=\"2.0\" xmlns:content=\"http://purl.org/rss/1.0/modules/content/\" xmlns:atom=\"http://www.w3.org/2005/Atom\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<channel>\n<title>{}</title>\n<link>{}/</link>\n<description>{}</description>\n<language>zh-CN</language>\n<atom:link href=\"{}/rss.xml\" rel=\"self\" type=\"application/rss+xml\"/>\n<lastBuildDate>{}</lastBuildDate>\n<generator>Hhzx Blog</generator>\n",
        xml_escape(&settings.site_name),
        xml_escape(base),
        xml_escape(&settings.site_description),
        xml_escape(base.trim_end_matches('/')),
        xml_escape(&last_build)
    );
    for item in articles {
        let link = public_article_url(state, &item);
        let markdown = item.markdown.unwrap_or_default();
        let description = item
            .seo_description
            .clone()
            .unwrap_or_else(|| markdown_excerpt(&markdown, 220));
        let content = render_markdown_safe(&markdown);
        let pub_date = item
            .publish_time
            .map(|time| time.format("%a, %d %b %Y %H:%M:%S +0000").to_string())
            .unwrap_or_default();
        xml.push_str("  <item>\n");
        xml.push_str(&format!("    <title>{}</title>\n", xml_escape(&item.title)));
        xml.push_str(&format!("    <link>{}</link>\n", xml_escape(&link)));
        xml.push_str(&format!(
            "    <guid isPermaLink=\"true\">{}</guid>\n",
            xml_escape(&link)
        ));
        xml.push_str(&format!(
            "    <pubDate>{}</pubDate>\n",
            xml_escape(&pub_date)
        ));
        xml.push_str(&format!(
            "    <dc:creator>{}</dc:creator>\n",
            xml_escape(&settings.site_name)
        ));
        if let Some(category_id) = item.category_id
            && let Some(category_name) = category_names.get(&category_id)
        {
            xml.push_str(&format!(
                "    <category>{}</category>\n",
                xml_escape(category_name)
            ));
        }
        for tag in item_tags.get(&item.id).into_iter().flatten() {
            xml.push_str(&format!("    <category>{}</category>\n", xml_escape(tag)));
        }
        xml.push_str(&format!(
            "    <description>{}</description>\n",
            xml_escape(&description)
        ));
        xml.push_str(&format!(
            "    <content:encoded>{}</content:encoded>\n",
            xml_escape(&content)
        ));
        xml.push_str("  </item>\n");
    }
    xml.push_str("</channel>\n</rss>");
    Ok(xml)
}

pub async fn robots(State(state): State<AppState>) -> Response {
    if let Some(body) = state.cache.get::<String>("seo:robots") {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            body,
        )
            .into_response();
    }
    let body = format!(
        "User-agent: *\nAllow: /\nDisallow: /admin\nDisallow: /api/\nDisallow: /preview/\nDisallow: /setup\nDisallow: /login\nDisallow: /forgot-password\nDisallow: /reset-password\nDisallow: /verify-email\nDisallow: /forbidden\nDisallow: /newsletter/\n\nSitemap: {}/sitemap.xml\n",
        state.config.public_url.trim_end_matches('/')
    );
    state.cache.set(
        "seo:robots".to_string(),
        body.clone(),
        std::time::Duration::from_secs(60),
    );
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body,
    )
        .into_response()
}

/// Public IndexNow ownership file referenced by `keyLocation` in submissions.
pub async fn indexnow_key(State(state): State<AppState>) -> Response {
    let Ok(settings) = crate::services::seo_push::load_settings(&state).await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to load IndexNow key",
        )
            .into_response();
    };
    if !settings.indexnow_enabled {
        return (StatusCode::NOT_FOUND, "IndexNow is disabled").into_response();
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            // The admin can rotate this key at runtime; never let a shared cache pin an old value.
            (header::CACHE_CONTROL, "no-store, max-age=0"),
        ],
        settings.indexnow_key,
    )
        .into_response()
}

pub async fn prerender_alias(State(state): State<AppState>, Path(slug): Path<String>) -> Response {
    prerender_article(State(state), Path(slug)).await
}

struct ListingItem {
    title: String,
    url: String,
    meta: String,
    summary: String,
}

fn article_listing_item(base: &str, item: &article::Model) -> ListingItem {
    let slug = item.slug.clone().unwrap_or_else(|| item.id.to_string());
    let date = item
        .publish_time
        .map(|time| time.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    ListingItem {
        title: item.title.clone(),
        url: format!("{base}/article/{slug}"),
        meta: date,
        summary: markdown_excerpt(item.markdown.as_deref().unwrap_or(""), 140),
    }
}

async fn render_listing_page(
    state: &AppState,
    page_title: &str,
    description: &str,
    canonical: &str,
    indexable: bool,
    intro: &str,
    items: &[ListingItem],
) -> AppResult<String> {
    let settings = read_settings(&state.db).await?;
    let site_name = settings.site_name.clone();
    let base = state.config.public_url.trim_end_matches('/');
    let title = if page_title == site_name || page_title.starts_with(&format!("{site_name} - ")) {
        page_title.to_string()
    } else {
        format!("{page_title} - {site_name}")
    };
    let robots = if indexable {
        "index,follow,max-image-preview:large,max-snippet:-1,max-video-preview:-1"
    } else {
        "noindex,follow"
    };
    let item_list: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            json!({
                "@type": "ListItem",
                "position": index + 1,
                "url": item.url,
                "name": item.title,
            })
        })
        .collect();
    let json_ld = json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "CollectionPage",
                "@id": format!("{canonical}#page"),
                "url": canonical,
                "name": title,
                "description": description,
                "inLanguage": "zh-CN",
                "isPartOf": { "@type": "WebSite", "name": site_name, "url": format!("{base}/") },
                "mainEntity": { "@type": "ItemList", "itemListElement": item_list },
            },
            {
                "@type": "BreadcrumbList",
                "itemListElement": [
                    { "@type": "ListItem", "position": 1, "name": "首页", "item": format!("{base}/") },
                    { "@type": "ListItem", "position": 2, "name": page_title, "item": canonical },
                ],
            }
        ]
    })
    .to_string()
    .replace('<', "\\u003c");
    let theme_color = theme_color_or_default(&settings.theme_color);
    let article_html = if items.is_empty() {
        "<p class=\"empty\">暂时没有可展示的内容。</p>".to_string()
    } else {
        items
            .iter()
            .map(|item| {
                format!(
                    "<article class=\"item\"><h2><a href=\"{}\">{}</a></h2><div class=\"meta\">{}</div><p>{}</p></article>",
                    escape_html(&item.url),
                    escape_html(&item.title),
                    escape_html(&item.meta),
                    escape_html(&item.summary),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(format!(
        "<!doctype html>
<html lang=\"zh-CN\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<meta name=\"robots\" content=\"{robots}\">
<title>{title}</title>
<meta name=\"description\" content=\"{description}\">
<link rel=\"canonical\" href=\"{canonical}\">
<link rel=\"alternate\" type=\"application/rss+xml\" title=\"{site_name} RSS\" href=\"{base}/rss.xml\">
<meta property=\"og:type\" content=\"website\">
<meta property=\"og:site_name\" content=\"{site_name}\">
<meta property=\"og:title\" content=\"{title}\">
<meta property=\"og:description\" content=\"{description}\">
<meta property=\"og:url\" content=\"{canonical}\">
<meta name=\"twitter:card\" content=\"summary\">
<meta name=\"twitter:title\" content=\"{title}\">
<meta name=\"twitter:description\" content=\"{description}\">
<script type=\"application/ld+json\">{json_ld}</script>
<style>
:root{{--ink:#1d231f;--muted:#6e766d;--line:#ddd6c6;--accent:{theme_color};--bg:#f5f2e9}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--ink);font-family:system-ui,-apple-system,\"PingFang SC\",\"Microsoft YaHei\",sans-serif;line-height:1.8}}
header{{border-bottom:1px solid var(--line);background:#fffdf8}}header .inner{{max-width:900px;margin:0 auto;padding:18px 24px;display:flex;justify-content:space-between;gap:16px;align-items:center;flex-wrap:wrap}}
header a{{color:inherit;text-decoration:none;font-weight:700}}header nav a{{margin-left:16px;font-weight:500;color:var(--muted)}}header nav a:hover{{color:#9b7007}}
main{{max-width:900px;margin:36px auto 72px;padding:0 24px}}h1{{font-family:Georgia,\"Songti SC\",serif;font-size:clamp(30px,5vw,46px);line-height:1.25;margin:0 0 10px}}.intro{{color:var(--muted);margin:0 0 26px}}
.item{{background:#fffdf8;border:1px solid var(--line);border-radius:16px;padding:22px 26px;margin-bottom:16px}}.item h2{{margin:0 0 4px;font-family:Georgia,\"Songti SC\",serif;font-size:22px;line-height:1.4}}.item h2 a{{color:inherit;text-decoration:none}}.item h2 a:hover{{color:#9b7007}}
.meta{{color:var(--muted);font-size:13px}}.item p{{margin:8px 0 0;color:var(--muted);font-size:14px}}.empty{{color:var(--muted)}}footer{{text-align:center;color:var(--muted);font-size:12px;padding:24px}}
</style>
</head>
<body>
<header><div class=\"inner\"><a href=\"{base}/\">{site_name}</a><nav><a href=\"{base}/\">首页</a><a href=\"{base}/archive\">归档</a><a href=\"{base}/timeline\">时间线</a><a href=\"{base}/rss.xml\">RSS</a></nav></div></header>
<main><h1>{page_title}</h1><p class=\"intro\">{intro}</p>{article_html}</main>
<footer>© {site_name} · 服务端预渲染页面 · <a href=\"{base}/\">返回博客</a></footer>
</body></html>",
        robots = robots,
        title = escape_html(&title),
        description = escape_html(description),
        canonical = escape_html(canonical),
        site_name = escape_html(&site_name),
        base = escape_html(base),
        page_title = escape_html(page_title),
        intro = escape_html(intro),
        article_html = article_html,
        json_ld = json_ld,
        theme_color = theme_color,
    ))
}

pub async fn prerender_home(State(state): State<AppState>) -> Response {
    let base = state.config.public_url.trim_end_matches('/');
    let items: Vec<ListingItem> = match article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .limit(20)
        .all(&state.db)
        .await
    {
        Ok(rows) => rows
            .iter()
            .map(|row| article_listing_item(base, row))
            .collect(),
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "failed to render home").into_response();
        }
    };
    let settings = match read_settings(&state.db).await {
        Ok(settings) => settings,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "failed to render home").into_response();
        }
    };
    match render_listing_page(
        &state,
        &settings.site_name,
        &settings.site_description,
        &format!("{base}/"),
        true,
        &settings.site_description,
        &items,
    )
    .await
    {
        Ok(body) => html_response(body, StatusCode::OK),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "failed to render home").into_response(),
    }
}

pub async fn prerender_category(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    let base = state.config.public_url.trim_end_matches('/');
    let Ok(Some(category)) = category::Entity::find_by_id(id).one(&state.db).await else {
        return html_response("<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"robots\" content=\"noindex\"><title>分类不存在</title></head><body><h1>分类不存在</h1></body></html>".to_string(), StatusCode::NOT_FOUND);
    };
    let rows = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .filter(article::Column::CategoryId.eq(id))
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .limit(50)
        .all(&state.db)
        .await
        .unwrap_or_default();
    let items: Vec<ListingItem> = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let title = format!("分类：{}", category.category_name);
    let description = format!(
        "{} 分类下的公开文章，共 {} 篇。",
        category.category_name,
        rows.len()
    );
    match render_listing_page(
        &state,
        &title,
        &description,
        &format!("{base}/category/{id}"),
        !items.is_empty(),
        &description,
        &items,
    )
    .await
    {
        Ok(body) => html_response(body, StatusCode::OK),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to render category",
        )
            .into_response(),
    }
}

pub async fn prerender_tag(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    let base = state.config.public_url.trim_end_matches('/');
    let Ok(Some(tag)) = tags::Entity::find_by_id(id).one(&state.db).await else {
        return html_response("<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"robots\" content=\"noindex\"><title>标签不存在</title></head><body><h1>标签不存在</h1></body></html>".to_string(), StatusCode::NOT_FOUND);
    };
    let ids: Vec<i64> = article_tags::Entity::find()
        .filter(article_tags::Column::TagId.eq(id))
        .all(&state.db)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|link| link.article_id)
        .collect();
    let rows = if ids.is_empty() {
        Vec::new()
    } else {
        article::Entity::find()
            .filter(article::Column::Status.eq(1))
            .filter(article::Column::DeletedAt.is_null())
            .filter(article::Column::Id.is_in(ids))
            .order_by(article::Column::PublishTime, Order::Desc)
            .limit(50)
            .all(&state.db)
            .await
            .unwrap_or_default()
    };
    let items: Vec<ListingItem> = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let title = format!("标签：{}", tag.tag_name);
    let description = format!(
        "标记为 #{} 的公开文章，共 {} 篇。",
        tag.tag_name,
        rows.len()
    );
    match render_listing_page(
        &state,
        &title,
        &description,
        &format!("{base}/tag/{id}"),
        !items.is_empty(),
        &description,
        &items,
    )
    .await
    {
        Ok(body) => html_response(body, StatusCode::OK),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "failed to render tag").into_response(),
    }
}

pub async fn prerender_author(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    let base = state.config.public_url.trim_end_matches('/');
    let Ok(Some(author)) = user::Entity::find_by_id(id).one(&state.db).await else {
        return html_response("<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"robots\" content=\"noindex\"><title>作者不存在</title></head><body><h1>作者不存在</h1></body></html>".to_string(), StatusCode::NOT_FOUND);
    };
    let rows = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .filter(article::Column::UserId.eq(id))
        .order_by(article::Column::PublishTime, Order::Desc)
        .limit(50)
        .all(&state.db)
        .await
        .unwrap_or_default();
    let display_name = author
        .nickname
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| author.username.clone());
    let items: Vec<ListingItem> = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let description = format!("{} 的公开文章，共 {} 篇。", display_name, rows.len());
    match render_listing_page(
        &state,
        &display_name,
        &description,
        &format!("{base}/author/{id}"),
        !items.is_empty(),
        &description,
        &items,
    )
    .await
    {
        Ok(body) => html_response(body, StatusCode::OK),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "failed to render author").into_response(),
    }
}

pub async fn prerender_archive(State(state): State<AppState>) -> Response {
    let base = state.config.public_url.trim_end_matches('/');
    let rows = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .limit(500)
        .all(&state.db)
        .await
        .unwrap_or_default();
    let items: Vec<ListingItem> = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let description = format!("按发布时间归档的全部公开文章，共 {} 篇。", rows.len());
    match render_listing_page(
        &state,
        "文章归档",
        &description,
        &format!("{base}/archive"),
        true,
        &description,
        &items,
    )
    .await
    {
        Ok(body) => html_response(body, StatusCode::OK),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to render archive",
        )
            .into_response(),
    }
}

pub async fn prerender_timeline(State(state): State<AppState>) -> Response {
    let base = state.config.public_url.trim_end_matches('/');
    let rows = timeline::Entity::find()
        .order_by(timeline::Column::Time, Order::Desc)
        .order_by(timeline::Column::Id, Order::Desc)
        .limit(200)
        .all(&state.db)
        .await
        .unwrap_or_default();
    let items: Vec<ListingItem> = rows
        .into_iter()
        .map(|row| ListingItem {
            title: row.title,
            url: format!("{base}/timeline"),
            meta: row
                .time
                .map(|time| time.format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            summary: row.content.unwrap_or_default(),
        })
        .collect();
    let description = format!("站点的重要节点与更新记录，共 {} 条。", items.len());
    match render_listing_page(
        &state,
        "时间线",
        &description,
        &format!("{base}/timeline"),
        true,
        &description,
        &items,
    )
    .await
    {
        Ok(body) => html_response(body, StatusCode::OK),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to render timeline",
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// Unified public SSR: paginated listings, real 404s and optional SPA takeover.
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct ListPageQuery {
    pub page: Option<u64>,
}

struct ListingPagination {
    page: u64,
    total: u64,
    per_page: u64,
    path: String,
}

impl ListingPagination {
    fn total_pages(&self) -> u64 {
        if self.total == 0 {
            0
        } else {
            self.total.div_ceil(self.per_page)
        }
    }

    fn relative_url(&self, page: u64) -> String {
        if page <= 1 {
            self.path.clone()
        } else {
            format!("{}?page={page}", self.path)
        }
    }
}

fn pagination_or_not_found(
    page: u64,
    total: u64,
    per_page: u64,
    path: &str,
) -> Result<ListingPagination, ()> {
    let pagination = ListingPagination {
        page,
        total,
        per_page,
        path: path.to_string(),
    };
    if page > 1 && page > pagination.total_pages() {
        return Err(());
    }
    Ok(pagination)
}

async fn render_paginated_listing(
    state: &AppState,
    page_title: &str,
    description: &str,
    indexable: bool,
    intro: &str,
    items: &[ListingItem],
    pagination: &ListingPagination,
) -> AppResult<String> {
    let settings = read_settings(&state.db).await?;
    let site_name = settings.site_name.clone();
    let base = state.config.public_url.trim_end_matches('/');
    let title = if page_title == site_name || page_title.starts_with(&format!("{site_name} - ")) {
        page_title.to_string()
    } else {
        format!("{page_title} - {site_name}")
    };
    let canonical = format!("{base}{}", pagination.relative_url(pagination.page));
    let total_pages = pagination.total_pages();
    let robots = if indexable {
        "index,follow,max-image-preview:large,max-snippet:-1,max-video-preview:-1"
    } else {
        "noindex,follow"
    };
    let offset = (pagination.page.saturating_sub(1)).saturating_mul(pagination.per_page);
    let item_list: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            json!({
                "@type": "ListItem",
                "position": offset + index as u64 + 1,
                "url": item.url,
                "name": item.title,
            })
        })
        .collect();
    let mut prev_next = String::new();
    if pagination.page > 1 && pagination.page <= total_pages {
        prev_next.push_str(&format!(
            "<link rel=\"prev\" href=\"{}\">\n",
            escape_html(&format!(
                "{base}{}",
                pagination.relative_url(pagination.page - 1)
            ))
        ));
    }
    if pagination.page < total_pages {
        prev_next.push_str(&format!(
            "<link rel=\"next\" href=\"{}\">\n",
            escape_html(&format!(
                "{base}{}",
                pagination.relative_url(pagination.page + 1)
            ))
        ));
    }
    let json_ld = json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "CollectionPage",
                "@id": format!("{canonical}#page"),
                "url": canonical,
                "name": title,
                "description": description,
                "inLanguage": "zh-CN",
                "isPartOf": { "@type": "WebSite", "name": site_name, "url": format!("{base}/") },
                "mainEntity": { "@type": "ItemList", "itemListElement": item_list },
            },
            {
                "@type": "BreadcrumbList",
                "itemListElement": [
                    { "@type": "ListItem", "position": 1, "name": "首页", "item": format!("{base}/") },
                    { "@type": "ListItem", "position": 2, "name": page_title, "item": canonical },
                ],
            }
        ]
    })
    .to_string()
    .replace('<', "\\u003c");
    let theme_color = theme_color_or_default(&settings.theme_color);
    let article_html = if items.is_empty() {
        "<p class=\"empty\">暂时没有可展示的内容。</p>".to_string()
    } else {
        items
            .iter()
            .map(|item| {
                format!(
                    "<article class=\"item\"><h2><a href=\"{}\">{}</a></h2><div class=\"meta\">{}</div><p>{}</p></article>",
                    escape_html(&item.url),
                    escape_html(&item.title),
                    escape_html(&item.meta),
                    escape_html(&item.summary),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let pagination_html = if total_pages > 1 {
        let mut html = String::from("<nav class=\"pagination\" aria-label=\"分页\">");
        if pagination.page > 1 {
            html.push_str(&format!(
                "<a href=\"{}\">上一页</a>",
                escape_html(&pagination.relative_url(pagination.page - 1))
            ));
        }
        html.push_str(&format!(
            "<span>第 {} / {} 页 · 共 {} 条</span>",
            pagination.page, total_pages, pagination.total
        ));
        if pagination.page < total_pages {
            html.push_str(&format!(
                "<a href=\"{}\">下一页</a>",
                escape_html(&pagination.relative_url(pagination.page + 1))
            ));
        }
        html.push_str("</nav>");
        html
    } else {
        String::new()
    };
    Ok(format!(
        "<!doctype html>
<html lang=\"zh-CN\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<meta name=\"robots\" content=\"{robots}\">
<title>{title}</title>
<meta name=\"description\" content=\"{description}\">
<link rel=\"canonical\" href=\"{canonical}\">
{prev_next}<link rel=\"alternate\" type=\"application/rss+xml\" title=\"{site_name} RSS\" href=\"{base}/rss.xml\">
<meta property=\"og:type\" content=\"website\">
<meta property=\"og:site_name\" content=\"{site_name}\">
<meta property=\"og:title\" content=\"{title}\">
<meta property=\"og:description\" content=\"{description}\">
<meta property=\"og:url\" content=\"{canonical}\">
<meta name=\"twitter:card\" content=\"summary\">
<meta name=\"twitter:title\" content=\"{title}\">
<meta name=\"twitter:description\" content=\"{description}\">
<script type=\"application/ld+json\">{json_ld}</script>
<style>
:root{{--ink:#1d231f;--muted:#6e766d;--line:#ddd6c6;--accent:{theme_color};--bg:#f5f2e9}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--ink);font-family:system-ui,-apple-system,\"PingFang SC\",\"Microsoft YaHei\",sans-serif;line-height:1.8}}
header{{border-bottom:1px solid var(--line);background:#fffdf8}}header .inner{{max-width:900px;margin:0 auto;padding:18px 24px;display:flex;justify-content:space-between;gap:16px;align-items:center;flex-wrap:wrap}}
header a{{color:inherit;text-decoration:none;font-weight:700}}header nav a{{margin-left:16px;font-weight:500;color:var(--muted)}}header nav a:hover{{color:#9b7007}}
main{{max-width:900px;margin:36px auto 72px;padding:0 24px}}h1{{font-family:Georgia,\"Songti SC\",serif;font-size:clamp(30px,5vw,46px);line-height:1.25;margin:0 0 10px}}.intro{{color:var(--muted);margin:0 0 26px}}
.item{{background:#fffdf8;border:1px solid var(--line);border-radius:16px;padding:22px 26px;margin-bottom:16px}}.item h2{{margin:0 0 4px;font-family:Georgia,\"Songti SC\",serif;font-size:22px;line-height:1.4}}.item h2 a{{color:inherit;text-decoration:none}}.item h2 a:hover{{color:#9b7007}}
.meta{{color:var(--muted);font-size:13px}}.item p{{margin:8px 0 0;color:var(--muted);font-size:14px}}.empty{{color:var(--muted)}}footer{{text-align:center;color:var(--muted);font-size:12px;padding:24px}}
.pagination{{display:flex;align-items:center;justify-content:center;gap:18px;margin:26px 0 0;color:var(--muted);font-size:14px}}.pagination a{{padding:7px 14px;border:1px solid var(--line);border-radius:999px;background:#fffdf8;color:inherit;text-decoration:none}}.pagination a:hover{{color:#9b7007;border-color:var(--accent)}}
</style>
</head>
<body>
<header><div class=\"inner\"><a href=\"{base}/\">{site_name}</a><nav><a href=\"{base}/\">首页</a><a href=\"{base}/archive\">归档</a><a href=\"{base}/timeline\">时间线</a><a href=\"{base}/rss.xml\">RSS</a></nav></div></header>
<main><h1>{page_title}</h1><p class=\"intro\">{intro}</p>{article_html}{pagination_html}</main>
<footer>© {site_name} · 服务端渲染页面 · <a href=\"{base}/\">返回博客</a></footer>
</body></html>",
        robots = robots,
        title = escape_html(&title),
        description = escape_html(description),
        canonical = escape_html(&canonical),
        prev_next = prev_next,
        site_name = escape_html(&site_name),
        base = escape_html(base),
        page_title = escape_html(page_title),
        intro = escape_html(intro),
        article_html = article_html,
        pagination_html = pagination_html,
        json_ld = json_ld,
        theme_color = theme_color,
    ))
}

fn list_not_found(message: &str) -> String {
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"robots\" content=\"noindex,nofollow\"><title>{message}</title></head><body><h1>{message}</h1></body></html>"
    )
}

pub async fn public_home(
    State(state): State<AppState>,
    Query(query): Query<ListPageQuery>,
) -> Response {
    let page = query.page.unwrap_or(1).clamp(1, 100_000);
    let per_page = 10;
    let paginator = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .paginate(&state.db, per_page);
    let total = match paginator.num_items().await {
        Ok(total) => total,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "failed to render home").into_response();
        }
    };
    let rows = if page > 1 && page > total.div_ceil(per_page) {
        Vec::new()
    } else {
        match paginator.fetch_page(page - 1).await {
            Ok(rows) => rows,
            Err(_) => {
                return (StatusCode::INTERNAL_SERVER_ERROR, "failed to render home")
                    .into_response();
            }
        }
    };
    let Ok(pagination) = pagination_or_not_found(page, total, per_page, "/") else {
        return progressive_response(
            &state,
            html_response(list_not_found("页面不存在"), StatusCode::NOT_FOUND),
        )
        .await;
    };
    let Ok(settings) = read_settings(&state.db).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "failed to render home").into_response();
    };
    let base = state.config.public_url.trim_end_matches('/');
    let items: Vec<ListingItem> = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let page_title = if page > 1 {
        format!("{} - 第 {page} 页", settings.site_name)
    } else {
        settings.site_name.clone()
    };
    let body = match render_paginated_listing(
        &state,
        &page_title,
        &settings.site_description,
        true,
        &settings.site_description,
        &items,
        &pagination,
    )
    .await
    {
        Ok(body) => body,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "failed to render home").into_response();
        }
    };
    progressive_response(&state, html_response(body, StatusCode::OK)).await
}

pub async fn public_article(State(state): State<AppState>, Path(slug): Path<String>) -> Response {
    let response = prerender_article(State(state.clone()), Path(slug)).await;
    progressive_response(&state, response).await
}

async fn listing_public_response(
    state: &AppState,
    title: String,
    description: String,
    items: Vec<ListingItem>,
    pagination: ListingPagination,
    status: StatusCode,
) -> Response {
    let body = match render_paginated_listing(
        state,
        &title,
        &description,
        pagination.page > 1 || !items.is_empty(),
        &description,
        &items,
        &pagination,
    )
    .await
    {
        Ok(body) => body,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed to render listing",
            )
                .into_response();
        }
    };
    progressive_response(state, html_response(body, status)).await
}

pub async fn public_category(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<ListPageQuery>,
) -> Response {
    let page = query.page.unwrap_or(1).clamp(1, 100_000);
    let Ok(Some(category)) = category::Entity::find_by_id(id).one(&state.db).await else {
        return public_missing(&state, "分类不存在").await;
    };
    let per_page = 10;
    let paginator = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .filter(article::Column::CategoryId.eq(id))
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .paginate(&state.db, per_page);
    let total = paginator.num_items().await.unwrap_or(0);
    let Ok(pagination) = pagination_or_not_found(page, total, per_page, &format!("/category/{id}"))
    else {
        return public_missing(&state, "页面不存在").await;
    };
    let rows = paginator.fetch_page(page - 1).await.unwrap_or_default();
    let base = state.config.public_url.trim_end_matches('/');
    let items = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let title = if page > 1 {
        format!("分类：{} - 第 {page} 页", category.category_name)
    } else {
        format!("分类：{}", category.category_name)
    };
    let description = format!(
        "{} 分类下的公开文章，共 {} 篇。",
        category.category_name, total
    );
    listing_public_response(
        &state,
        title,
        description,
        items,
        pagination,
        StatusCode::OK,
    )
    .await
}

pub async fn public_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<ListPageQuery>,
) -> Response {
    let page = query.page.unwrap_or(1).clamp(1, 100_000);
    let Ok(Some(tag)) = tags::Entity::find_by_id(id).one(&state.db).await else {
        return public_missing(&state, "标签不存在").await;
    };
    let ids: Vec<i64> = article_tags::Entity::find()
        .filter(article_tags::Column::TagId.eq(id))
        .all(&state.db)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|link| link.article_id)
        .collect();
    let per_page = 10;
    let (total, rows) = if ids.is_empty() {
        (0, Vec::new())
    } else {
        let paginator = article::Entity::find()
            .filter(article::Column::Status.eq(1))
            .filter(article::Column::DeletedAt.is_null())
            .filter(article::Column::Id.is_in(ids))
            .order_by(article::Column::PublishTime, Order::Desc)
            .order_by(article::Column::Id, Order::Desc)
            .paginate(&state.db, per_page);
        let total = paginator.num_items().await.unwrap_or(0);
        let rows = if page > 1 && page > total.div_ceil(per_page) {
            Vec::new()
        } else {
            paginator.fetch_page(page - 1).await.unwrap_or_default()
        };
        (total, rows)
    };
    let Ok(pagination) = pagination_or_not_found(page, total, per_page, &format!("/tag/{id}"))
    else {
        return public_missing(&state, "页面不存在").await;
    };
    let base = state.config.public_url.trim_end_matches('/');
    let items = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let title = if page > 1 {
        format!("标签：{} - 第 {page} 页", tag.tag_name)
    } else {
        format!("标签：{}", tag.tag_name)
    };
    let description = format!("标记为 #{} 的公开文章，共 {} 篇。", tag.tag_name, total);
    listing_public_response(
        &state,
        title,
        description,
        items,
        pagination,
        StatusCode::OK,
    )
    .await
}

pub async fn public_author(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<ListPageQuery>,
) -> Response {
    let page = query.page.unwrap_or(1).clamp(1, 100_000);
    let Ok(Some(author)) = user::Entity::find_by_id(id).one(&state.db).await else {
        return public_missing(&state, "作者不存在").await;
    };
    let per_page = 10;
    let paginator = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .filter(article::Column::UserId.eq(id))
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .paginate(&state.db, per_page);
    let total = paginator.num_items().await.unwrap_or(0);
    let Ok(pagination) = pagination_or_not_found(page, total, per_page, &format!("/author/{id}"))
    else {
        return public_missing(&state, "页面不存在").await;
    };
    let rows = paginator.fetch_page(page - 1).await.unwrap_or_default();
    let base = state.config.public_url.trim_end_matches('/');
    let items = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let display_name = author
        .nickname
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| author.username.clone());
    let title = if page > 1 {
        format!("{display_name} - 第 {page} 页")
    } else {
        display_name.clone()
    };
    let description = format!("{} 的公开文章，共 {} 篇。", display_name, total);
    listing_public_response(
        &state,
        title,
        description,
        items,
        pagination,
        StatusCode::OK,
    )
    .await
}

pub async fn public_archive(
    State(state): State<AppState>,
    Query(query): Query<ListPageQuery>,
) -> Response {
    let page = query.page.unwrap_or(1).clamp(1, 100_000);
    let per_page = 50;
    let paginator = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .paginate(&state.db, per_page);
    let total = paginator.num_items().await.unwrap_or(0);
    let Ok(pagination) = pagination_or_not_found(page, total, per_page, "/archive") else {
        return public_missing(&state, "页面不存在").await;
    };
    let rows = paginator.fetch_page(page - 1).await.unwrap_or_default();
    let base = state.config.public_url.trim_end_matches('/');
    let items = rows
        .iter()
        .map(|row| article_listing_item(base, row))
        .collect();
    let title = if page > 1 {
        format!("文章归档 - 第 {page} 页")
    } else {
        "文章归档".to_string()
    };
    let description = format!("按发布时间归档的全部公开文章，共 {total} 篇。");
    listing_public_response(
        &state,
        title,
        description,
        items,
        pagination,
        StatusCode::OK,
    )
    .await
}

pub async fn public_timeline(
    State(state): State<AppState>,
    Query(query): Query<ListPageQuery>,
) -> Response {
    let page = query.page.unwrap_or(1).clamp(1, 100_000);
    let per_page = 20;
    let paginator = timeline::Entity::find()
        .order_by(timeline::Column::Time, Order::Desc)
        .order_by(timeline::Column::Id, Order::Desc)
        .paginate(&state.db, per_page);
    let total = paginator.num_items().await.unwrap_or(0);
    let Ok(pagination) = pagination_or_not_found(page, total, per_page, "/timeline") else {
        return public_missing(&state, "页面不存在").await;
    };
    let rows = paginator.fetch_page(page - 1).await.unwrap_or_default();
    let base = state.config.public_url.trim_end_matches('/');
    let items: Vec<ListingItem> = rows
        .into_iter()
        .map(|row| ListingItem {
            title: row.title,
            url: format!("{base}/timeline?page={page}"),
            meta: row
                .time
                .map(|time| time.format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            summary: row.content.unwrap_or_default(),
        })
        .collect();
    let title = if page > 1 {
        format!("时间线 - 第 {page} 页")
    } else {
        "时间线".to_string()
    };
    let description = format!("站点的重要节点与更新记录，共 {total} 条。");
    listing_public_response(
        &state,
        title,
        description,
        items,
        pagination,
        StatusCode::OK,
    )
    .await
}

async fn public_missing(state: &AppState, message: &str) -> Response {
    let body = list_not_found(message);
    progressive_response(state, html_response(body, StatusCode::NOT_FOUND)).await
}

fn extract_spa_assets(template: &str) -> (String, String) {
    let mut head = String::new();
    let mut body = String::new();
    let mut rest = template;
    while let Some(position) = rest.find('<') {
        let tail = &rest[position..];
        if tail.starts_with("<script")
            && let Some(end) = tail.find("</script>")
        {
            let tag = &tail[..end + "</script>".len()];
            if tag.contains("type=\"module\"") || tag.contains("type='module'") {
                body.push_str(tag);
                body.push('\n');
            }
            rest = &tail[end + "</script>".len()..];
            continue;
        }
        if tail.starts_with("<link")
            && let Some(end) = tail.find('>')
        {
            let tag = &tail[..=end];
            if tag.contains("stylesheet") || tag.contains("modulepreload") {
                head.push_str(tag);
                head.push('\n');
            }
            rest = &tail[end + 1..];
            continue;
        }
        rest = &tail[1..];
    }
    (head, body)
}

fn inject_spa_shell(ssr: &str, spa_index: &str) -> Option<String> {
    let (head_assets, body_assets) = extract_spa_assets(spa_index);
    if body_assets.is_empty() {
        return None;
    }
    let mut document = ssr.to_string();
    if let Some(start) = document.find("<style>")
        && let Some(relative_end) = document[start..].find("</style>")
    {
        let end = start + relative_end + "</style>".len();
        document.replace_range(start..end, "");
    }
    const SCOPED_CSS: &str = "<style>
#ssr-shell{background:#f5f2e9;color:#1d231f;font-family:system-ui,-apple-system,\"PingFang SC\",\"Microsoft YaHei\",sans-serif;line-height:1.8;min-height:100vh}
#ssr-shell *{box-sizing:border-box}
#ssr-shell a{color:#9b7007}
#ssr-shell header{border-bottom:1px solid #ddd6c6;background:#fffdf8}
#ssr-shell header .inner{max-width:900px;margin:0 auto;padding:18px 24px;display:flex;justify-content:space-between;gap:16px;align-items:center;flex-wrap:wrap}
#ssr-shell header a{color:inherit;text-decoration:none;font-weight:700}
#ssr-shell header nav a{margin-left:16px;font-weight:500;color:#6e766d}
#ssr-shell main{max-width:900px;margin:36px auto 72px;padding:0 24px}
#ssr-shell h1{font-family:Georgia,\"Songti SC\",serif;font-size:clamp(30px,5vw,46px);line-height:1.25;margin:0 0 10px}
#ssr-shell .intro{color:#6e766d;margin:0 0 26px}
#ssr-shell .item{background:#fffdf8;border:1px solid #ddd6c6;border-radius:16px;padding:22px 26px;margin-bottom:16px}
#ssr-shell .item h2{margin:0 0 4px;font-family:Georgia,\"Songti SC\",serif;font-size:22px;line-height:1.4}
#ssr-shell .item h2 a{color:inherit;text-decoration:none}
#ssr-shell .meta{color:#6e766d;font-size:13px}
#ssr-shell .item p{margin:8px 0 0;color:#6e766d;font-size:14px}
#ssr-shell .empty{color:#6e766d}
#ssr-shell footer{text-align:center;color:#6e766d;font-size:12px;padding:24px;margin-top:28px}
#ssr-shell article{background:#fffdf8;border:1px solid #ddd6c6;border-radius:20px;padding:34px 40px;overflow-wrap:anywhere;line-height:1.85}
#ssr-shell article img{max-width:100%;height:auto;border-radius:12px}
#ssr-shell pre{overflow:auto;padding:16px;border-radius:12px;background:#1b211c;color:#f2efe5}
#ssr-shell code{font-family:ui-monospace,Consolas,monospace}
#ssr-shell blockquote{margin:18px 0;padding:10px 18px;border-left:4px solid #d6a01c;background:#fff1ca}
#ssr-shell .pagination{display:flex;align-items:center;justify-content:center;gap:18px;margin:26px 0 0;color:#6e766d;font-size:14px}
#ssr-shell .pagination a{padding:7px 14px;border:1px solid #ddd6c6;border-radius:999px;background:#fffdf8;color:inherit;text-decoration:none}
#ssr-shell .pagination a:hover{color:#9b7007}
</style>
";
    if let Some(position) = document.find("</head>") {
        let injected = format!("{head_assets}{SCOPED_CSS}");
        document.insert_str(position, &injected);
    }
    if document.contains("<body>") {
        document = document.replacen("<body>", "<body><div id=\"ssr-shell\">", 1);
        let takeover = format!(
            "</div><div id=\"app\"></div>\n{body_assets}<script>(function(){{var a=document.getElementById('app'),s=document.getElementById('ssr-shell');if(!a||!s)return;var h=function(){{if(a.childElementCount>0)s.style.display='none';}};new MutationObserver(h).observe(a,{{childList:true}});h();}})();</script>\n</body>"
        );
        document = document.replacen("</body>", &takeover, 1);
    } else {
        return None;
    }
    Some(document)
}

async fn progressive_response(state: &AppState, response: Response) -> Response {
    let status = response.status();
    if status != StatusCode::OK && status != StatusCode::NOT_FOUND {
        return response;
    }
    let Some(path) = state.config.spa_index_file.as_ref() else {
        return response;
    };
    let Ok(template) = tokio::fs::read_to_string(path).await else {
        tracing::warn!(path = %path.display(), "无法读取 SPA_INDEX_FILE，回退为纯服务端 HTML");
        return response;
    };
    let Ok(bytes) = to_bytes(response.into_body(), 4 * 1024 * 1024).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "failed to read ssr body").into_response();
    };
    let body = String::from_utf8_lossy(&bytes).into_owned();
    match inject_spa_shell(&body, &template) {
        Some(document) => html_response(document, status),
        None => {
            tracing::warn!("SPA_INDEX_FILE 未包含构建后的 module 脚本，回退为纯服务端 HTML");
            html_response(body, status)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::render_markdown_safe;

    #[test]
    fn markdown_renderer_rejects_active_url_schemes() {
        for markdown in [
            "[x](javascript:alert(1))",
            "[x](JaVaScRiPt:alert(1))",
            "[x](java&#x73;cript:alert(1))",
            "[x](data:text/html,<script>alert(1)</script>)",
            "[x](vbscript:msgbox(1))",
            "[x](//evil.example/path)",
            "![x](javascript:alert(1))",
        ] {
            let rendered = render_markdown_safe(markdown);
            assert!(
                !rendered.to_ascii_lowercase().contains("javascript:")
                    && !rendered.to_ascii_lowercase().contains("vbscript:")
                    && !rendered.contains("https://evil"),
                "unsafe URL survived rendering: {rendered}"
            );
        }
    }

    #[test]
    fn markdown_renderer_keeps_web_mail_upload_and_relative_links() {
        let markdown = "[web](https://example.com/a?b=1) [mail](mailto:me@example.com) [rel](/article/hello) [upload](/uploads/a.png) ![img](/uploads/a.png)";
        let rendered = render_markdown_safe(markdown);
        assert!(rendered.contains("href=\"https://example.com/a?b=1\""));
        assert!(rendered.contains("href=\"mailto:me@example.com\""));
        assert!(rendered.contains("href=\"/article/hello\""));
        assert!(rendered.contains("src=\"/uploads/a.png\""));
        assert!(!rendered.contains("javascript:"));
    }
}
