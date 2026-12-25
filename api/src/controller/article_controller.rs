use std::collections::{HashMap, HashSet};

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime};
use nanoid::nanoid;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, IntoActiveModel, Order,
    PaginatorTrait, QueryFilter, QueryOrder, Set, TransactionTrait, sea_query::Expr,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{AuthUser, optional_auth},
    dto::TagView,
    entity::{
        article, article_likes, article_revisions, article_slug_history, article_tags, category,
        comment, tags, user,
    },
    error::{AppError, AppResult},
    extract::ClientIp,
    response::{ApiResponse, PageData, normalize_page, success},
    services::{
        analytics::{StatField, bump_daily_stat},
        content_sync::schedule_article_sync,
        mail::schedule_subscriber_notification,
        seo_push::schedule_article_push,
    },
    state::AppState,
    utils::{
        format_datetime, now,
        text::{
            markdown_excerpt, normalize_tags, reading_minutes, required_text, slugify,
            validate_article_status, validate_optional_http_url, validate_optional_url,
        },
    },
};

#[derive(Debug, Clone, Serialize)]
pub struct ArticleCard {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub summary: String,
    pub cover: Option<String>,
    pub author_id: Option<i64>,
    pub author_name: String,
    pub author_avatar: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub tags: Vec<TagView>,
    pub publish_time: Option<String>,
    pub update_time: Option<String>,
    pub status: i8,
    pub views: i64,
    pub likes: i64,
    pub reading_minutes: u64,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArticleNav {
    pub id: i64,
    pub slug: String,
    pub title: String,
}

#[derive(Debug, Serialize)]
pub struct ArticleDetail {
    #[serde(flatten)]
    pub card: ArticleCard,
    pub markdown: String,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub seo_keywords: Option<String>,
    pub og_image: Option<String>,
    pub canonical_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_token: Option<String>,
    pub liked: bool,
    pub prev: Option<ArticleNav>,
    pub next: Option<ArticleNav>,
}

#[derive(Debug, Deserialize)]
pub struct ArticleQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
    pub q: Option<String>,
    pub category_id: Option<i64>,
    pub tag_id: Option<i64>,
    pub author_id: Option<i64>,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub sort: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AdminArticleQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
    pub status: Option<i8>,
}

#[derive(Debug, Deserialize)]
pub struct ArticlePayload {
    pub title: String,
    pub category_id: i64,
    pub markdown: String,
    pub cover: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub status: i8,
    pub slug: Option<String>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub seo_keywords: Option<String>,
    pub og_image: Option<String>,
    pub canonical_url: Option<String>,
    pub scheduled_time: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LikeResponse {
    pub likes: i64,
    pub liked: bool,
}

#[derive(Debug, Serialize)]
pub struct RevisionMeta {
    pub id: i64,
    pub title: String,
    pub editor_name: Option<String>,
    pub status: i8,
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RevisionDetail {
    pub id: i64,
    pub article_id: i64,
    pub title: String,
    pub markdown: String,
    pub category_id: Option<i64>,
    pub tags: Vec<String>,
    pub cover: Option<String>,
    pub status: i8,
    pub created_at: Option<String>,
}

struct ValidatedArticle {
    title: String,
    category_id: i64,
    markdown: String,
    cover: Option<String>,
    tags: Vec<String>,
    status: i8,
    slug: Option<String>,
    seo_title: Option<String>,
    seo_description: Option<String>,
    seo_keywords: Option<String>,
    og_image: Option<String>,
    canonical_url: Option<String>,
    publish_time: Option<NaiveDateTime>,
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn parse_datetime(value: Option<&str>) -> AppResult<Option<NaiveDateTime>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Ok(Some(parsed.naive_utc()));
    }
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(value, format) {
            return Ok(Some(parsed));
        }
    }
    Err(AppError::BadRequest("时间格式不正确".to_string()))
}

fn validate_slug(value: Option<&str>) -> AppResult<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let slug = value.to_ascii_lowercase();
    if slug.chars().count() > 120
        || !slug.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
        || slug.starts_with('-')
        || slug.ends_with('-')
        || slug.chars().all(|character| character.is_ascii_digit())
    {
        return Err(AppError::BadRequest(
            "slug 只能包含小写字母、数字和连字符，不能全为数字，长度不超过 120".to_string(),
        ));
    }
    Ok(Some(slug))
}

async fn validate_article_payload(
    state: &AppState,
    payload: ArticlePayload,
) -> AppResult<ValidatedArticle> {
    let title = required_text("文章标题", &payload.title, 1, 120)?;
    let markdown = required_text("文章内容", &payload.markdown, 1, 200_000)?;
    let cover = validate_optional_url("封面地址", payload.cover.as_deref(), 1000)?;
    let og_image = validate_optional_url("分享图地址", payload.og_image.as_deref(), 1000)?;
    let canonical_url =
        validate_optional_http_url("Canonical 地址", payload.canonical_url.as_deref(), 1000)?;
    let seo_title =
        crate::utils::text::optional_text("SEO 标题", payload.seo_title.as_deref(), 120)?;
    let seo_description =
        crate::utils::text::optional_text("SEO 描述", payload.seo_description.as_deref(), 300)?;
    let seo_keywords =
        crate::utils::text::optional_text("SEO 关键词", payload.seo_keywords.as_deref(), 200)?;
    let slug = validate_slug(payload.slug.as_deref())?;
    let tags = normalize_tags(payload.tags)?;
    validate_article_status(payload.status)?;
    let category_exists = category::Entity::find_by_id(payload.category_id)
        .one(&state.db)
        .await?
        .is_some();
    if !category_exists {
        return Err(AppError::BadRequest("所选分类不存在".to_string()));
    }

    let scheduled = parse_datetime(payload.scheduled_time.as_deref())?;
    let publish_time = match payload.status {
        0 => None,
        1 => Some(now()),
        _ => {
            let time = scheduled
                .ok_or_else(|| AppError::BadRequest("定时发布必须填写发布时间".to_string()))?;
            if time <= now() {
                return Err(AppError::BadRequest(
                    "定时发布时间必须晚于当前时间".to_string(),
                ));
            }
            Some(time)
        }
    };

    Ok(ValidatedArticle {
        title,
        category_id: payload.category_id,
        markdown,
        cover,
        tags,
        status: payload.status,
        slug,
        seo_title,
        seo_description,
        seo_keywords,
        og_image,
        canonical_url,
        publish_time,
    })
}

async fn tags_for_articles<C: ConnectionTrait>(
    db: &C,
    article_ids: &[i64],
) -> AppResult<HashMap<i64, Vec<TagView>>> {
    if article_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let links = article_tags::Entity::find()
        .filter(article_tags::Column::ArticleId.is_in(article_ids.to_vec()))
        .all(db)
        .await?;
    let tag_ids: Vec<i64> = links.iter().map(|link| link.tag_id).collect();
    let tag_rows = if tag_ids.is_empty() {
        Vec::new()
    } else {
        tags::Entity::find()
            .filter(tags::Column::Id.is_in(tag_ids))
            .order_by_asc(tags::Column::Id)
            .all(db)
            .await?
    };
    let tag_map: HashMap<i64, &tags::Model> = tag_rows.iter().map(|tag| (tag.id, tag)).collect();
    let mut result: HashMap<i64, Vec<TagView>> = HashMap::new();
    for link in links {
        if let Some(tag) = tag_map.get(&link.tag_id) {
            result.entry(link.article_id).or_default().push(TagView {
                id: tag.id,
                name: tag.tag_name.clone(),
                article_count: 0,
            });
        }
    }
    Ok(result)
}

pub async fn article_cards<C: ConnectionTrait>(
    db: &C,
    models: Vec<article::Model>,
) -> AppResult<Vec<ArticleCard>> {
    if models.is_empty() {
        return Ok(Vec::new());
    }
    let article_ids: Vec<i64> = models.iter().map(|item| item.id).collect();
    let user_ids: Vec<i64> = models.iter().filter_map(|item| item.user_id).collect();
    let category_ids: Vec<i64> = models.iter().filter_map(|item| item.category_id).collect();

    let users = if user_ids.is_empty() {
        Vec::new()
    } else {
        user::Entity::find()
            .filter(user::Column::Id.is_in(user_ids))
            .all(db)
            .await?
    };
    let categories = if category_ids.is_empty() {
        Vec::new()
    } else {
        category::Entity::find()
            .filter(category::Column::Id.is_in(category_ids))
            .all(db)
            .await?
    };
    let mut tag_map = tags_for_articles(db, &article_ids).await?;

    let mut cards = Vec::with_capacity(models.len());
    for model in models {
        let author = model
            .user_id
            .and_then(|id| users.iter().find(|user| user.id == id));
        let category = model
            .category_id
            .and_then(|id| categories.iter().find(|category| category.id == id));
        let markdown = model.markdown.as_deref().unwrap_or_default();
        cards.push(ArticleCard {
            id: model.id,
            slug: model.slug.clone().unwrap_or_else(|| model.id.to_string()),
            title: model.title,
            summary: markdown_excerpt(markdown, 150),
            cover: model.cover,
            author_id: model.user_id,
            author_name: author
                .and_then(|user| {
                    user.nickname
                        .clone()
                        .filter(|name| !name.trim().is_empty())
                        .or_else(|| Some(user.username.clone()))
                })
                .unwrap_or_else(|| "已注销用户".to_string()),
            author_avatar: author.and_then(|user| user.avatar.clone()),
            category_id: model.category_id,
            category_name: category
                .map(|category| category.category_name.clone())
                .unwrap_or_else(|| "未分类".to_string()),
            tags: tag_map.remove(&model.id).unwrap_or_default(),
            publish_time: format_datetime(model.publish_time),
            update_time: format_datetime(model.update_time),
            status: model.status,
            views: model.views.unwrap_or(0),
            likes: model.likes.unwrap_or(0),
            reading_minutes: reading_minutes(markdown),
            deleted_at: format_datetime(model.deleted_at),
        });
    }
    Ok(cards)
}

async fn nav_for<C: ConnectionTrait>(
    db: &C,
    model: &article::Model,
    newer: bool,
) -> AppResult<Option<ArticleNav>> {
    let Some(publish_time) = model.publish_time else {
        return Ok(None);
    };
    let condition = if newer {
        Condition::any()
            .add(article::Column::PublishTime.gt(publish_time))
            .add(
                Condition::all()
                    .add(article::Column::PublishTime.eq(publish_time))
                    .add(article::Column::Id.gt(model.id)),
            )
    } else {
        Condition::any()
            .add(article::Column::PublishTime.lt(publish_time))
            .add(
                Condition::all()
                    .add(article::Column::PublishTime.eq(publish_time))
                    .add(article::Column::Id.lt(model.id)),
            )
    };
    let mut query = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .filter(condition);
    query = if newer {
        query
            .order_by_asc(article::Column::PublishTime)
            .order_by_asc(article::Column::Id)
    } else {
        query
            .order_by_desc(article::Column::PublishTime)
            .order_by_desc(article::Column::Id)
    };
    Ok(query.one(db).await?.map(|item| ArticleNav {
        id: item.id,
        slug: item.slug.unwrap_or_else(|| item.id.to_string()),
        title: item.title,
    }))
}

async fn detail_for_model<C: ConnectionTrait>(
    db: &C,
    model: article::Model,
    preview_token: Option<String>,
    liked: bool,
    include_nav: bool,
) -> AppResult<ArticleDetail> {
    let markdown = model.markdown.clone().unwrap_or_default();
    let seo_title = model.seo_title.clone();
    let seo_description = model.seo_description.clone();
    let seo_keywords = model.seo_keywords.clone();
    let og_image = model.og_image.clone();
    let canonical_url = model.canonical_url.clone();
    let prev = if include_nav {
        nav_for(db, &model, false).await?
    } else {
        None
    };
    let next = if include_nav {
        nav_for(db, &model, true).await?
    } else {
        None
    };
    let mut cards = article_cards(db, vec![model]).await?;
    let card = cards
        .pop()
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    Ok(ArticleDetail {
        card,
        markdown,
        seo_title,
        seo_description,
        seo_keywords,
        og_image,
        canonical_url,
        preview_token,
        liked,
        prev,
        next,
    })
}

fn ensure_can_edit(auth: &AuthUser, model: &article::Model) -> AppResult<()> {
    if auth.can("article:manage")
        || (auth.can("article:write") && model.user_id == Some(auth.user.id))
    {
        Ok(())
    } else {
        Err(AppError::Forbidden("只能管理自己发布的文章".to_string()))
    }
}

pub fn visitor_key(headers: &HeaderMap, client: &ClientIp, auth: &Option<AuthUser>) -> String {
    if let Some(auth) = auth {
        format!("user:{}", auth.user.id)
    } else {
        let ua = headers
            .get("user-agent")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("unknown");
        format!(
            "ip:{}:{}",
            client.0,
            crate::services::analytics::hash_token(ua)
                .chars()
                .take(12)
                .collect::<String>()
        )
    }
}

async fn is_liked<C: ConnectionTrait>(db: &C, article_id: i64, key: &str) -> AppResult<bool> {
    Ok(article_likes::Entity::find()
        .filter(article_likes::Column::ArticleId.eq(article_id))
        .filter(article_likes::Column::VisitorKey.eq(key))
        .one(db)
        .await?
        .is_some())
}

async fn find_public_article<C: ConnectionTrait>(
    db: &C,
    id_or_slug: &str,
) -> AppResult<Option<article::Model>> {
    let mut query = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null());
    if let Ok(id) = id_or_slug.parse::<i64>() {
        query = query.filter(article::Column::Id.eq(id));
    } else {
        query = query.filter(article::Column::Slug.eq(id_or_slug));
    }
    Ok(query.one(db).await?)
}

pub async fn publish_due_articles(state: &AppState) -> AppResult<u64> {
    let due = article::Entity::find()
        .filter(article::Column::Status.eq(2))
        .filter(article::Column::DeletedAt.is_null())
        .filter(article::Column::PublishTime.lte(now()))
        .all(&state.db)
        .await?;
    let count = due.len() as u64;
    for item in due {
        let mut active = item.clone().into_active_model();
        active.status = Set(1);
        active.update_time = Set(Some(now()));
        let updated = active.update(&state.db).await?;
        schedule_subscriber_notification(state, &updated).await;
        if let Err(error) = schedule_article_sync(state, &updated, false).await {
            tracing::warn!(error = %error, article_id = updated.id, "创建文章同步任务失败");
        }
        schedule_article_push(state, &updated, false);
    }
    if count > 0 {
        state.invalidate_content_cache();
    }
    Ok(count)
}

async fn collect_filtered_article_ids<C: ConnectionTrait>(
    db: &C,
    keyword: &str,
    pattern: &str,
) -> AppResult<(Vec<i64>, Vec<i64>, Vec<i64>)> {
    let matching_tags = tags::Entity::find()
        .filter(tags::Column::TagName.like(pattern))
        .all(db)
        .await?;
    let tag_ids: Vec<i64> = matching_tags.iter().map(|tag| tag.id).collect();
    let tag_article_ids = if tag_ids.is_empty() {
        Vec::new()
    } else {
        article_tags::Entity::find()
            .filter(article_tags::Column::TagId.is_in(tag_ids))
            .all(db)
            .await?
            .into_iter()
            .map(|link| link.article_id)
            .collect()
    };
    let category_ids = category::Entity::find()
        .filter(category::Column::CategoryName.like(pattern))
        .all(db)
        .await?
        .into_iter()
        .map(|item| item.id)
        .collect();
    let _ = keyword;
    let author_ids = user::Entity::find()
        .filter(
            Condition::any()
                .add(user::Column::Username.like(pattern))
                .add(user::Column::Nickname.like(pattern)),
        )
        .all(db)
        .await?
        .into_iter()
        .map(|item| item.id)
        .collect();
    Ok((tag_article_ids, category_ids, author_ids))
}

fn score_article(
    model: &article::Model,
    keyword_lower: &str,
    tag_ids: &HashSet<i64>,
    category_names: &[String],
) -> i64 {
    let title = model.title.to_lowercase();
    let markdown = model.markdown.as_deref().unwrap_or_default().to_lowercase();
    let mut score = 0;
    if title == keyword_lower {
        score += 40;
    } else if title.contains(keyword_lower) {
        score += 20;
    }
    if model
        .seo_keywords
        .as_deref()
        .unwrap_or_default()
        .to_lowercase()
        .contains(keyword_lower)
    {
        score += 12;
    }
    if model
        .seo_description
        .as_deref()
        .unwrap_or_default()
        .to_lowercase()
        .contains(keyword_lower)
    {
        score += 8;
    }
    score += markdown.matches(keyword_lower).count().min(10) as i64 * 2;
    if tag_ids.contains(&model.id) {
        score += 10;
    }
    if category_names
        .iter()
        .any(|name| name.to_lowercase().contains(keyword_lower))
    {
        score += 5;
    }
    score
}

pub async fn list_public(
    State(state): State<AppState>,
    Query(query): Query<ArticleQuery>,
) -> AppResult<Json<ApiResponse<PageData<ArticleCard>>>> {
    let _ = publish_due_articles(&state).await;
    let search_requested = query
        .keyword
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || query
            .q
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
    if search_requested
        && !crate::services::features::effective(&state)
            .await?
            .search_enabled
    {
        return Err(AppError::Forbidden("搜索功能已关闭".to_string()));
    }
    let cache_key = format!("articles:list:{query:?}");
    if let Some(cached) = state.cache.get::<PageData<ArticleCard>>(&cache_key) {
        return Ok(success(cached));
    }
    let page = list_public_uncached(&state, query).await?;
    state
        .cache
        .set(cache_key, page.clone(), std::time::Duration::from_secs(15));
    Ok(success(page))
}

async fn list_public_uncached(
    state: &AppState,
    query: ArticleQuery,
) -> AppResult<PageData<ArticleCard>> {
    let (page, size) = normalize_page(query.page, query.size, 6, 50);
    let mut select = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null());

    if let Some(category_id) = query.category_id {
        select = select.filter(article::Column::CategoryId.eq(category_id));
    }
    if let Some(author_id) = query.author_id {
        select = select.filter(article::Column::UserId.eq(author_id));
    }
    if let Some(tag_id) = query.tag_id {
        let links = article_tags::Entity::find()
            .filter(article_tags::Column::TagId.eq(tag_id))
            .all(&state.db)
            .await?;
        let ids: Vec<i64> = links.iter().map(|link| link.article_id).collect();
        if ids.is_empty() {
            return Ok(PageData::new(Vec::new(), 0, page, size));
        }
        select = select.filter(article::Column::Id.is_in(ids));
    }
    if let Some(year) = query.year {
        let month = query.month.unwrap_or(1).clamp(1, 12);
        let start = NaiveDate::from_ymd_opt(year, month, 1)
            .ok_or_else(|| AppError::BadRequest("归档日期不正确".to_string()))?;
        let (end_year, end_month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        let end = NaiveDate::from_ymd_opt(end_year, end_month, 1)
            .ok_or_else(|| AppError::BadRequest("归档日期不正确".to_string()))?;
        select = select
            .filter(article::Column::PublishTime.gte(start.and_hms_opt(0, 0, 0).unwrap()))
            .filter(article::Column::PublishTime.lt(end.and_hms_opt(0, 0, 0).unwrap()));
    }

    let keyword = query
        .keyword
        .as_deref()
        .or(query.q.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);

    if let Some(keyword) = keyword {
        if keyword.chars().count() > 50 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 50 个字符".to_string(),
            ));
        }
        let pattern = format!("%{}%", escape_like(&keyword));
        let (tag_article_ids, category_ids, author_ids) =
            collect_filtered_article_ids(&state.db, &keyword, &pattern).await?;
        // Content fields use the database full-text index (SQLite FTS5 / MySQL FULLTEXT).
        // Short terms below the tokenizer minimum, unsupported backends, or a missing index fall
        // back to the normalized LIKE query. Tags/categories/authors remain small metadata lookups.
        let mut condition =
            match crate::services::search::search_article_ids(&state.db, &keyword).await? {
                Some(ids) => {
                    if ids.is_empty() {
                        None
                    } else {
                        Some(Condition::any().add(article::Column::Id.is_in(ids)))
                    }
                }
                None => Some(
                    Condition::any()
                        .add(article::Column::Title.like(&pattern))
                        .add(article::Column::Markdown.like(&pattern))
                        .add(article::Column::SeoTitle.like(&pattern))
                        .add(article::Column::SeoDescription.like(&pattern))
                        .add(article::Column::SeoKeywords.like(&pattern)),
                ),
            };
        if !tag_article_ids.is_empty() {
            condition = Some(
                condition
                    .unwrap_or_else(Condition::any)
                    .add(article::Column::Id.is_in(tag_article_ids.clone())),
            );
        }
        if !category_ids.is_empty() {
            condition = Some(
                condition
                    .unwrap_or_else(Condition::any)
                    .add(article::Column::CategoryId.is_in(category_ids.clone())),
            );
        }
        if !author_ids.is_empty() {
            condition = Some(
                condition
                    .unwrap_or_else(Condition::any)
                    .add(article::Column::UserId.is_in(author_ids)),
            );
        }
        let Some(condition) = condition else {
            return Ok(PageData::new(Vec::new(), 0, page, size));
        };
        select = select.filter(condition);
        let mut candidates = select
            .order_by(article::Column::PublishTime, Order::Desc)
            .order_by(article::Column::Id, Order::Desc)
            .all(&state.db)
            .await?;
        let keyword_lower = keyword.to_lowercase();
        let matched_tag_ids: HashSet<i64> = tag_article_ids.into_iter().collect();
        let category_names: Vec<String> = category::Entity::find()
            .filter(category::Column::Id.is_in(category_ids))
            .all(&state.db)
            .await?
            .into_iter()
            .map(|item| item.category_name)
            .collect();
        candidates.sort_by_key(|item| {
            -score_article(item, &keyword_lower, &matched_tag_ids, &category_names)
        });
        let total = candidates.len() as u64;
        let start = ((page - 1) * size) as usize;
        let selected: Vec<article::Model> = candidates
            .into_iter()
            .skip(start)
            .take(size as usize)
            .collect();
        let items = article_cards(&state.db, selected).await?;
        return Ok(PageData::new(items, total, page, size));
    }

    let sort = query.sort.as_deref().unwrap_or("latest");
    select = match sort {
        "oldest" => select
            .order_by(article::Column::PublishTime, Order::Asc)
            .order_by(article::Column::Id, Order::Asc),
        "hot" => select
            .order_by(article::Column::Views, Order::Desc)
            .order_by(article::Column::Id, Order::Desc),
        "liked" => select
            .order_by(article::Column::Likes, Order::Desc)
            .order_by(article::Column::Id, Order::Desc),
        _ => select
            .order_by(article::Column::PublishTime, Order::Desc)
            .order_by(article::Column::Id, Order::Desc),
    };
    let paginator = select.paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let models = paginator.fetch_page(page - 1).await?;
    let items = article_cards(&state.db, models).await?;
    Ok(PageData::new(items, total, page, size))
}

pub async fn get_public(
    State(state): State<AppState>,
    Path(id_or_slug): Path<String>,
    headers: HeaderMap,
    client: ClientIp,
) -> AppResult<Response> {
    let _ = publish_due_articles(&state).await;
    let Some(mut model) = find_public_article(&state.db, &id_or_slug).await? else {
        if id_or_slug.parse::<i64>().is_err()
            && let Some(history) = article_slug_history::Entity::find()
                .filter(article_slug_history::Column::Slug.eq(id_or_slug.clone()))
                .one(&state.db)
                .await?
            && let Some(target) =
                find_public_article(&state.db, &history.article_id.to_string()).await?
        {
            let new_slug = target.slug.unwrap_or_else(|| target.id.to_string());
            return Ok((
                StatusCode::MOVED_PERMANENTLY,
                [(header::LOCATION, format!("/api/articles/{new_slug}"))],
            )
                .into_response());
        }
        return Err(AppError::NotFound("文章不存在或尚未发布".to_string()));
    };

    article::Entity::update_many()
        .col_expr(article::Column::Views, Expr::cust("COALESCE(views, 0) + 1"))
        .filter(article::Column::Id.eq(model.id))
        .exec(&state.db)
        .await?;
    model.views = Some(model.views.unwrap_or(0) + 1);
    let _ = bump_daily_stat(&state.db, StatField::Views, 1).await;
    let auth = optional_auth(&state, &headers).await;
    let key = visitor_key(&headers, &client, &auth);
    let liked = is_liked(&state.db, model.id, &key).await?;
    let detail = detail_for_model(&state.db, model, None, liked, true).await?;
    Ok(success(detail).into_response())
}

pub async fn get_preview(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    client: ClientIp,
) -> AppResult<Json<ApiResponse<ArticleDetail>>> {
    let model = article::Entity::find()
        .filter(article::Column::PreviewToken.eq(token))
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("预览链接无效或文章已被删除".to_string()))?;
    let auth = optional_auth(&state, &headers).await;
    let key = visitor_key(&headers, &client, &auth);
    let liked = is_liked(&state.db, model.id, &key).await?;
    Ok(success(
        detail_for_model(&state.db, model, None, liked, false).await?,
    ))
}

pub async fn like(
    State(state): State<AppState>,
    Path(id_or_slug): Path<String>,
    headers: HeaderMap,
    client: ClientIp,
) -> AppResult<Json<ApiResponse<LikeResponse>>> {
    if !crate::services::features::effective(&state)
        .await?
        .likes_enabled
    {
        return Err(AppError::Forbidden("点赞功能已关闭".to_string()));
    }
    let model = find_public_article(&state.db, &id_or_slug)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在或尚未发布".to_string()))?;
    let auth = optional_auth(&state, &headers).await;
    let key = visitor_key(&headers, &client, &auth);
    if !is_liked(&state.db, model.id, &key).await? {
        article_likes::ActiveModel {
            id: sea_orm::NotSet,
            article_id: Set(model.id),
            visitor_key: Set(key),
            created_at: Set(Some(now())),
        }
        .insert(&state.db)
        .await?;
        article::Entity::update_many()
            .col_expr(article::Column::Likes, Expr::cust("COALESCE(likes, 0) + 1"))
            .filter(article::Column::Id.eq(model.id))
            .exec(&state.db)
            .await?;
        let _ = bump_daily_stat(&state.db, StatField::Likes, 1).await;
        state.cache.invalidate("articles:");
    }
    let likes = article::Entity::find_by_id(model.id)
        .one(&state.db)
        .await?
        .and_then(|item| item.likes)
        .unwrap_or(0);
    Ok(success(LikeResponse { likes, liked: true }))
}

pub async fn unlike(
    State(state): State<AppState>,
    Path(id_or_slug): Path<String>,
    headers: HeaderMap,
    client: ClientIp,
) -> AppResult<Json<ApiResponse<LikeResponse>>> {
    if !crate::services::features::effective(&state)
        .await?
        .likes_enabled
    {
        return Err(AppError::Forbidden("点赞功能已关闭".to_string()));
    }
    let model = find_public_article(&state.db, &id_or_slug)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在或尚未发布".to_string()))?;
    let auth = optional_auth(&state, &headers).await;
    let key = visitor_key(&headers, &client, &auth);
    let removed = article_likes::Entity::delete_many()
        .filter(article_likes::Column::ArticleId.eq(model.id))
        .filter(article_likes::Column::VisitorKey.eq(key))
        .exec(&state.db)
        .await?;
    if removed.rows_affected > 0 {
        article::Entity::update_many()
            .col_expr(
                article::Column::Likes,
                Expr::cust("CASE WHEN likes > 0 THEN likes - 1 ELSE 0 END"),
            )
            .filter(article::Column::Id.eq(model.id))
            .exec(&state.db)
            .await?;
        let _ = bump_daily_stat(&state.db, StatField::Likes, -1).await;
        state.cache.invalidate("articles:");
    }
    let likes = article::Entity::find_by_id(model.id)
        .one(&state.db)
        .await?
        .and_then(|item| item.likes)
        .unwrap_or(0);
    Ok(success(LikeResponse {
        likes,
        liked: false,
    }))
}

pub async fn list_related(
    State(state): State<AppState>,
    Path(id_or_slug): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> AppResult<Json<ApiResponse<Vec<ArticleCard>>>> {
    let limit = params
        .get("limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(4)
        .clamp(1, 12);
    let cache_key = format!("articles:related:{id_or_slug}:{limit}");
    if let Some(cached) = state.cache.get::<Vec<ArticleCard>>(&cache_key) {
        return Ok(success(cached));
    }
    let current = find_public_article(&state.db, &id_or_slug)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在或尚未发布".to_string()))?;
    let links = article_tags::Entity::find()
        .filter(article_tags::Column::ArticleId.eq(current.id))
        .all(&state.db)
        .await?;
    let tag_ids: HashSet<i64> = links.iter().map(|link| link.tag_id).collect();
    // Pre-filter in SQL: only articles sharing a tag or the same category can score above zero.
    // This avoids loading every published article on large sites.
    let tag_candidate_ids: Vec<i64> = if tag_ids.is_empty() {
        Vec::new()
    } else {
        article_tags::Entity::find()
            .filter(article_tags::Column::TagId.is_in(tag_ids.iter().copied().collect::<Vec<_>>()))
            .filter(article_tags::Column::ArticleId.ne(current.id))
            .all(&state.db)
            .await?
            .into_iter()
            .map(|link| link.article_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect()
    };
    let same_category_id = current.category_id;
    if tag_candidate_ids.is_empty() && same_category_id.is_none() {
        return Ok(success(Vec::new()));
    }
    let mut candidate_query = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .filter(article::Column::Id.ne(current.id));
    if !tag_candidate_ids.is_empty() {
        candidate_query = candidate_query.filter(match current.category_id {
            Some(category_id) => Condition::any()
                .add(article::Column::Id.is_in(tag_candidate_ids.clone()))
                .add(article::Column::CategoryId.eq(category_id)),
            None => article::Column::Id.is_in(tag_candidate_ids.clone()).into(),
        });
    } else if let Some(category_id) = same_category_id {
        candidate_query = candidate_query.filter(article::Column::CategoryId.eq(category_id));
    }
    let candidates = candidate_query
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .all(&state.db)
        .await?;
    let candidate_ids: Vec<i64> = candidates.iter().map(|candidate| candidate.id).collect();
    let candidate_links = if candidate_ids.is_empty() {
        Vec::new()
    } else {
        article_tags::Entity::find()
            .filter(article_tags::Column::ArticleId.is_in(candidate_ids))
            .all(&state.db)
            .await?
    };
    let mut shared_counts: HashMap<i64, i64> = HashMap::new();
    for link in candidate_links {
        if tag_ids.contains(&link.tag_id) {
            *shared_counts.entry(link.article_id).or_insert(0) += 1;
        }
    }
    let mut scored: Vec<(i64, article::Model)> = Vec::new();
    for candidate in candidates {
        let shared = shared_counts.get(&candidate.id).copied().unwrap_or(0);
        let same_category =
            if candidate.category_id.is_some() && candidate.category_id == current.category_id {
                3
            } else {
                0
            };
        let score = shared * 10 + same_category;
        if score > 0 {
            scored.push((score, candidate));
        }
    }
    scored.sort_by_key(|(score, item)| (-*score, std::cmp::Reverse(item.publish_time)));
    let selected: Vec<article::Model> = scored
        .into_iter()
        .take(limit)
        .map(|(_, item)| item)
        .collect();
    let cards = article_cards(&state.db, selected).await?;
    state
        .cache
        .set(cache_key, cards.clone(), std::time::Duration::from_secs(30));
    Ok(success(cards))
}

pub async fn list_admin(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AdminArticleQuery>,
) -> AppResult<Json<ApiResponse<PageData<ArticleCard>>>> {
    let (page, size) = normalize_page(query.page, query.size, 10, 100);
    let mut select = article::Entity::find().filter(article::Column::DeletedAt.is_null());
    if !auth.can("article:manage") {
        select = select.filter(article::Column::UserId.eq(auth.user.id));
    }
    if let Some(status) = query.status {
        validate_article_status(status)?;
        select = select.filter(article::Column::Status.eq(status));
    }
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if keyword.chars().count() > 50 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 50 个字符".to_string(),
            ));
        }
        let pattern = format!("%{}%", escape_like(keyword));
        select = select.filter(
            Condition::any()
                .add(article::Column::Title.like(&pattern))
                .add(article::Column::Slug.like(&pattern)),
        );
    }
    let paginator = select
        .order_by(article::Column::UpdateTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let models = paginator.fetch_page(page - 1).await?;
    let items = article_cards(&state.db, models).await?;
    Ok(success(PageData::new(items, total, page, size)))
}

pub async fn list_trash(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AdminArticleQuery>,
) -> AppResult<Json<ApiResponse<PageData<ArticleCard>>>> {
    let (page, size) = normalize_page(query.page, query.size, 10, 100);
    let mut select = article::Entity::find().filter(article::Column::DeletedAt.is_not_null());
    if !auth.can("article:manage") {
        select = select.filter(article::Column::UserId.eq(auth.user.id));
    }
    let paginator = select
        .order_by(article::Column::DeletedAt, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let models = paginator.fetch_page(page - 1).await?;
    let items = article_cards(&state.db, models).await?;
    Ok(success(PageData::new(items, total, page, size)))
}

pub async fn get_admin(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<ArticleDetail>>> {
    let model = article::Entity::find_by_id(id)
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    ensure_can_edit(&auth, &model)?;
    let preview_token = model.preview_token.clone();
    Ok(success(
        detail_for_model(&state.db, model, preview_token, false, false).await?,
    ))
}

pub(crate) async fn sync_article_tags<C: ConnectionTrait>(
    db: &C,
    article_id: i64,
    tag_names: &[String],
) -> AppResult<()> {
    article_tags::Entity::delete_many()
        .filter(article_tags::Column::ArticleId.eq(article_id))
        .exec(db)
        .await?;
    for tag_name in tag_names {
        let existing = tags::Entity::find()
            .filter(tags::Column::TagName.eq(tag_name.clone()))
            .one(db)
            .await?;
        let tag_id = if let Some(tag) = existing {
            let mut active = tag.into_active_model();
            active.updated_at = Set(now());
            active.update(db).await?.id
        } else {
            tags::ActiveModel {
                id: sea_orm::NotSet,
                tag_name: Set(tag_name.clone()),
                created_at: Set(now()),
                updated_at: Set(now()),
            }
            .insert(db)
            .await?
            .id
        };
        let linked = article_tags::Entity::find()
            .filter(article_tags::Column::ArticleId.eq(article_id))
            .filter(article_tags::Column::TagId.eq(tag_id))
            .one(db)
            .await?;
        if linked.is_none() {
            article_tags::ActiveModel {
                id: sea_orm::NotSet,
                article_id: Set(article_id),
                tag_id: Set(tag_id),
            }
            .insert(db)
            .await?;
        }
    }
    Ok(())
}

async fn save_revision<C: ConnectionTrait>(
    db: &C,
    existing: &article::Model,
    editor_id: i64,
) -> AppResult<()> {
    article_revisions::ActiveModel {
        id: sea_orm::NotSet,
        article_id: Set(existing.id),
        editor_id: Set(Some(editor_id)),
        title: Set(existing.title.clone()),
        markdown: Set(existing.markdown.clone().unwrap_or_default()),
        category_id: Set(existing.category_id),
        tags: Set(existing.article_tags.clone()),
        cover: Set(existing.cover.clone()),
        status: Set(if existing.status == 2 {
            0
        } else {
            existing.status
        }),
        created_at: Set(Some(now())),
    }
    .insert(db)
    .await?;
    let revisions = article_revisions::Entity::find()
        .filter(article_revisions::Column::ArticleId.eq(existing.id))
        .order_by_desc(article_revisions::Column::Id)
        .all(db)
        .await?;
    if revisions.len() > 30 {
        let ids: Vec<i64> = revisions.into_iter().skip(30).map(|item| item.id).collect();
        article_revisions::Entity::delete_many()
            .filter(article_revisions::Column::Id.is_in(ids))
            .exec(db)
            .await?;
    }
    Ok(())
}

pub async fn create(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<ArticlePayload>,
) -> AppResult<Json<ApiResponse<ArticleDetail>>> {
    let validated = validate_article_payload(&state, payload).await?;
    let timestamp = now();
    let raw_slug = validated
        .slug
        .clone()
        .unwrap_or_else(|| slugify(&validated.title));
    let slug = crate::database::unique_slug(&state.db, &raw_slug, None)
        .await
        .map_err(AppError::Internal)?;
    let preview_token = nanoid!(24);
    let publish_time = if validated.status == 1 {
        Some(timestamp)
    } else {
        validated.publish_time
    };
    let txn = state.db.begin().await?;
    let created = article::ActiveModel {
        id: sea_orm::NotSet,
        user_id: Set(Some(auth.user.id)),
        category_id: Set(Some(validated.category_id)),
        article_tags: Set(Some(validated.tags.join(","))),
        title: Set(validated.title),
        cover: Set(validated.cover),
        router: Set(None),
        markdown: Set(Some(validated.markdown)),
        html: Set(None),
        publish_time: Set(publish_time),
        update_time: Set(Some(timestamp)),
        status: Set(validated.status),
        views: Set(Some(0)),
        likes: Set(Some(0)),
        slug: Set(Some(slug)),
        seo_title: Set(validated.seo_title),
        seo_description: Set(validated.seo_description),
        seo_keywords: Set(validated.seo_keywords),
        og_image: Set(validated.og_image),
        canonical_url: Set(validated.canonical_url),
        preview_token: Set(Some(preview_token.clone())),
        deleted_at: Set(None),
    }
    .insert(&txn)
    .await?;
    sync_article_tags(&txn, created.id, &validated.tags).await?;
    txn.commit().await?;
    state.invalidate_content_cache();
    let _ = bump_daily_stat(&state.db, StatField::Articles, 1).await;
    if created.status == 1 {
        schedule_subscriber_notification(&state, &created).await;
        if let Err(error) = schedule_article_sync(&state, &created, false).await {
            tracing::warn!(error = %error, article_id = created.id, "创建文章同步任务失败");
        }
        schedule_article_push(&state, &created, false);
    }
    Ok(success(
        detail_for_model(&state.db, created, Some(preview_token), false, false).await?,
    ))
}

pub async fn update(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<ArticlePayload>,
) -> AppResult<Json<ApiResponse<ArticleDetail>>> {
    let existing = article::Entity::find_by_id(id)
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    ensure_can_edit(&auth, &existing)?;
    let validated = validate_article_payload(&state, payload).await?;
    let timestamp = now();
    let raw_slug = validated
        .slug
        .clone()
        .or_else(|| existing.slug.clone())
        .unwrap_or_else(|| slugify(&validated.title));
    let slug = crate::database::unique_slug(&state.db, &raw_slug, Some(id))
        .await
        .map_err(AppError::Internal)?;
    let publish_time = match validated.status {
        1 => {
            if existing.status == 1 {
                existing.publish_time.or(Some(timestamp))
            } else {
                Some(timestamp)
            }
        }
        2 => validated.publish_time,
        _ => None,
    };
    let preview_token = existing
        .preview_token
        .clone()
        .filter(|token| !token.is_empty())
        .unwrap_or_else(|| nanoid!(24));
    let previous_slug = existing.slug.clone();

    let txn = state.db.begin().await?;
    save_revision(&txn, &existing, auth.user.id).await?;
    let mut active = existing.clone().into_active_model();
    active.category_id = Set(Some(validated.category_id));
    active.article_tags = Set(Some(validated.tags.join(",")));
    active.title = Set(validated.title);
    active.cover = Set(validated.cover);
    active.markdown = Set(Some(validated.markdown));
    active.html = Set(None);
    active.publish_time = Set(publish_time);
    active.update_time = Set(Some(timestamp));
    active.status = Set(validated.status);
    active.slug = Set(Some(slug));
    active.seo_title = Set(validated.seo_title);
    active.seo_description = Set(validated.seo_description);
    active.seo_keywords = Set(validated.seo_keywords);
    active.og_image = Set(validated.og_image);
    active.canonical_url = Set(validated.canonical_url);
    active.preview_token = Set(Some(preview_token.clone()));
    let updated = active.update(&txn).await?;
    sync_article_tags(&txn, updated.id, &validated.tags).await?;
    if let Some(old_slug) = previous_slug
        .as_deref()
        .map(str::trim)
        .filter(|slug| !slug.is_empty())
    {
        let new_slug = updated.slug.as_deref().unwrap_or_default();
        if !new_slug.is_empty() && old_slug != new_slug {
            // Remember the old address so search engines and bookmarks get a permanent 301.
            article_slug_history::Entity::delete_many()
                .filter(article_slug_history::Column::Slug.eq(old_slug))
                .exec(&txn)
                .await?;
            article_slug_history::Entity::delete_many()
                .filter(article_slug_history::Column::ArticleId.eq(updated.id))
                .filter(article_slug_history::Column::Slug.eq(new_slug))
                .exec(&txn)
                .await?;
            article_slug_history::ActiveModel {
                id: sea_orm::NotSet,
                article_id: Set(updated.id),
                slug: Set(old_slug.to_string()),
                created_at: Set(Some(timestamp)),
            }
            .insert(&txn)
            .await?;
        }
    }
    txn.commit().await?;
    state.invalidate_content_cache();

    if updated.status == 1 && existing.status != 1 {
        schedule_subscriber_notification(&state, &updated).await;
    }
    if updated.status == 1
        && let Err(error) = schedule_article_sync(&state, &updated, false).await
    {
        tracing::warn!(error = %error, article_id = updated.id, "更新文章同步任务失败");
    }
    if updated.status == 1 {
        schedule_article_push(&state, &updated, false);
    }
    Ok(success(
        detail_for_model(&state.db, updated, Some(preview_token), false, false).await?,
    ))
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let existing = article::Entity::find_by_id(id)
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    ensure_can_edit(&auth, &existing)?;
    let mut active = existing.into_active_model();
    active.deleted_at = Set(Some(now()));
    active.status = Set(0);
    active.publish_time = Set(None);
    active.update_time = Set(Some(now()));
    active.update(&state.db).await?;
    state.invalidate_content_cache();
    Ok(success(true))
}

pub async fn restore_from_trash(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let existing = article::Entity::find_by_id(id)
        .filter(article::Column::DeletedAt.is_not_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("回收站中没有这篇文章".to_string()))?;
    ensure_can_edit(&auth, &existing)?;
    let mut active = existing.into_active_model();
    active.deleted_at = Set(None);
    active.status = Set(0);
    active.update_time = Set(Some(now()));
    active.update(&state.db).await?;
    state.invalidate_content_cache();
    Ok(success(true))
}

pub async fn purge(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let existing = article::Entity::find_by_id(id)
        .filter(article::Column::DeletedAt.is_not_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("回收站中没有这篇文章".to_string()))?;
    ensure_can_edit(&auth, &existing)?;
    let txn = state.db.begin().await?;
    article_tags::Entity::delete_many()
        .filter(article_tags::Column::ArticleId.eq(id))
        .exec(&txn)
        .await?;
    comment::Entity::delete_many()
        .filter(comment::Column::ArticleId.eq(id))
        .exec(&txn)
        .await?;
    article_revisions::Entity::delete_many()
        .filter(article_revisions::Column::ArticleId.eq(id))
        .exec(&txn)
        .await?;
    article_likes::Entity::delete_many()
        .filter(article_likes::Column::ArticleId.eq(id))
        .exec(&txn)
        .await?;
    article_slug_history::Entity::delete_many()
        .filter(article_slug_history::Column::ArticleId.eq(id))
        .exec(&txn)
        .await?;
    article::Entity::delete_by_id(id).exec(&txn).await?;
    txn.commit().await?;
    state.invalidate_content_cache();
    Ok(success(true))
}

pub async fn list_revisions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<Vec<RevisionMeta>>>> {
    let existing = article::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    ensure_can_edit(&auth, &existing)?;
    let rows = article_revisions::Entity::find()
        .filter(article_revisions::Column::ArticleId.eq(id))
        .order_by_desc(article_revisions::Column::Id)
        .all(&state.db)
        .await?;
    let editor_ids: Vec<i64> = rows.iter().filter_map(|item| item.editor_id).collect();
    let editors = if editor_ids.is_empty() {
        Vec::new()
    } else {
        user::Entity::find()
            .filter(user::Column::Id.is_in(editor_ids))
            .all(&state.db)
            .await?
    };
    let items = rows
        .into_iter()
        .map(|row| RevisionMeta {
            id: row.id,
            title: row.title,
            editor_name: row.editor_id.and_then(|editor_id| {
                editors
                    .iter()
                    .find(|editor| editor.id == editor_id)
                    .map(|editor| {
                        editor
                            .nickname
                            .clone()
                            .unwrap_or_else(|| editor.username.clone())
                    })
            }),
            status: row.status,
            created_at: format_datetime(row.created_at),
        })
        .collect();
    Ok(success(items))
}

pub async fn get_revision(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, revision_id)): Path<(i64, i64)>,
) -> AppResult<Json<ApiResponse<RevisionDetail>>> {
    let existing = article::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    ensure_can_edit(&auth, &existing)?;
    let row = article_revisions::Entity::find_by_id(revision_id)
        .filter(article_revisions::Column::ArticleId.eq(id))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("历史版本不存在".to_string()))?;
    let tags = row
        .tags
        .as_deref()
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(success(RevisionDetail {
        id: row.id,
        article_id: row.article_id,
        title: row.title,
        markdown: row.markdown,
        category_id: row.category_id,
        tags,
        cover: row.cover,
        status: row.status,
        created_at: format_datetime(row.created_at),
    }))
}

pub async fn restore_revision(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, revision_id)): Path<(i64, i64)>,
) -> AppResult<Json<ApiResponse<ArticleDetail>>> {
    let existing = article::Entity::find_by_id(id)
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    ensure_can_edit(&auth, &existing)?;
    let row = article_revisions::Entity::find_by_id(revision_id)
        .filter(article_revisions::Column::ArticleId.eq(id))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("历史版本不存在".to_string()))?;
    let tags_raw = row
        .tags
        .clone()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    let tags = normalize_tags(tags_raw)?;
    let timestamp = now();
    let txn = state.db.begin().await?;
    save_revision(&txn, &existing, auth.user.id).await?;
    let mut active = existing.clone().into_active_model();
    active.title = Set(row.title);
    active.markdown = Set(Some(row.markdown));
    active.category_id = Set(row.category_id);
    active.article_tags = Set(Some(tags.join(",")));
    active.cover = Set(row.cover);
    let status = if row.status == 1 { 1 } else { 0 };
    active.status = Set(status);
    if status == 1 && existing.status != 1 {
        active.publish_time = Set(Some(timestamp));
    } else if status == 0 {
        active.publish_time = Set(None);
    }
    active.update_time = Set(Some(timestamp));
    let updated = active.update(&txn).await?;
    sync_article_tags(&txn, updated.id, &tags).await?;
    txn.commit().await?;
    state.invalidate_content_cache();
    if updated.status == 1 {
        schedule_article_push(&state, &updated, false);
    }
    let preview_token = updated.preview_token.clone();
    Ok(success(
        detail_for_model(&state.db, updated, preview_token, false, false).await?,
    ))
}

pub async fn archives(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> AppResult<Json<ApiResponse<Vec<ArchiveYear>>>> {
    let _ = publish_due_articles(&state).await;
    let mut select = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null());
    if let Some(author_id) = query
        .get("author_id")
        .and_then(|value| value.parse::<i64>().ok())
    {
        select = select.filter(article::Column::UserId.eq(author_id));
    }
    let rows = select
        .order_by(article::Column::PublishTime, Order::Desc)
        .all(&state.db)
        .await?;
    let mut years: Vec<ArchiveYear> = Vec::new();
    for row in rows {
        let Some(time) = row.publish_time else {
            continue;
        };
        let year = time.year();
        let month = time.month();
        let article = ArchiveArticle {
            id: row.id,
            slug: row.slug.unwrap_or_else(|| row.id.to_string()),
            title: row.title,
            publish_time: format_datetime(Some(time)),
        };
        let year_entry = if let Some(entry) = years.iter_mut().find(|entry| entry.year == year) {
            entry
        } else {
            years.push(ArchiveYear {
                year,
                count: 0,
                months: Vec::new(),
            });
            years.last_mut().unwrap()
        };
        year_entry.count += 1;
        if let Some(month_entry) = year_entry
            .months
            .iter_mut()
            .find(|entry| entry.month == month)
        {
            month_entry.articles.push(article);
        } else {
            year_entry.months.push(ArchiveMonth {
                month,
                articles: vec![article],
            });
        }
    }
    for year in &mut years {
        year.months
            .sort_by_key(|month| std::cmp::Reverse(month.month));
        year.months.iter_mut().for_each(|month| {
            month
                .articles
                .sort_by(|a, b| b.publish_time.cmp(&a.publish_time));
        });
    }
    Ok(success(years))
}

#[derive(Debug, Serialize)]
pub struct ArchiveArticle {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub publish_time: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ArchiveMonth {
    pub month: u32,
    pub articles: Vec<ArchiveArticle>,
}

#[derive(Debug, Serialize)]
pub struct ArchiveYear {
    pub year: i32,
    pub count: usize,
    pub months: Vec<ArchiveMonth>,
}

/// Keep the legacy `article.article_tags` comma-separated mirror in sync after tag rename/delete.
pub async fn recompute_legacy_article_tags<C: ConnectionTrait>(
    db: &C,
    article_id: i64,
) -> AppResult<()> {
    let links = article_tags::Entity::find()
        .filter(article_tags::Column::ArticleId.eq(article_id))
        .all(db)
        .await?;
    let tag_ids: Vec<i64> = links.iter().map(|link| link.tag_id).collect();
    let tag_rows = if tag_ids.is_empty() {
        Vec::new()
    } else {
        tags::Entity::find()
            .filter(tags::Column::Id.is_in(tag_ids))
            .order_by_asc(tags::Column::Id)
            .all(db)
            .await?
    };
    let joined = tag_rows
        .iter()
        .map(|tag| tag.tag_name.clone())
        .collect::<Vec<_>>()
        .join(",");
    article::Entity::update_many()
        .col_expr(article::Column::ArticleTags, Expr::value(Some(joined)))
        .filter(article::Column::Id.eq(article_id))
        .exec(db)
        .await?;
    Ok(())
}
