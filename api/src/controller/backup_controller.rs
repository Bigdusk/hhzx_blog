use std::collections::HashMap;

use axum::{Extension, Json, extract::State};
use chrono::NaiveDateTime;
use nanoid::nanoid;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    controller::{
        article_controller::sync_article_tags,
        settings_controller::{SiteSettings, read_settings, upsert_setting, validate_settings},
    },
    entity::{article, article_tags, category, comment, tags},
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
    utils::{
        format_datetime, now,
        text::{normalize_tags, optional_text},
    },
};

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupPayload {
    pub version: u32,
    pub exported_at: Option<String>,
    pub settings: SiteSettings,
    #[serde(default)]
    pub categories: Vec<BackupCategory>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub articles: Vec<BackupArticle>,
    #[serde(default)]
    pub comments: Vec<BackupComment>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupCategory {
    pub name: String,
    pub icon: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupArticle {
    pub title: String,
    pub slug: Option<String>,
    pub markdown: String,
    pub status: i8,
    pub category_name: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub cover: Option<String>,
    pub seo_title: Option<String>,
    pub seo_description: Option<String>,
    pub seo_keywords: Option<String>,
    pub og_image: Option<String>,
    pub canonical_url: Option<String>,
    pub publish_time: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupComment {
    pub article_slug: String,
    pub qq: String,
    pub web_url: Option<String>,
    pub content: String,
    pub status: i8,
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize, Default)]
pub struct ImportResult {
    pub categories_created: usize,
    pub tags_created: usize,
    pub articles_created: usize,
    pub comments_created: usize,
    pub settings_updated: bool,
    pub skipped_articles: Vec<String>,
}

fn parse_time(value: Option<&str>) -> Option<NaiveDateTime> {
    let value = value?.trim();
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(value) {
        return Some(parsed.naive_utc());
    }
    for format in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(value, format) {
            return Some(parsed);
        }
    }
    None
}

pub async fn build_backup(state: &AppState) -> AppResult<BackupPayload> {
    let settings = read_settings(&state.db).await?;
    let category_rows = category::Entity::find()
        .order_by_asc(category::Column::Id)
        .all(&state.db)
        .await?;
    let categories = category_rows
        .iter()
        .map(|row| BackupCategory {
            name: row.category_name.clone(),
            icon: row.ioc.clone(),
        })
        .collect::<Vec<_>>();
    let category_map: HashMap<i64, String> = category_rows
        .into_iter()
        .map(|row| (row.id, row.category_name))
        .collect();
    let tag_rows = tags::Entity::find()
        .order_by_asc(tags::Column::Id)
        .all(&state.db)
        .await?;
    let tag_map: HashMap<i64, String> = tag_rows
        .iter()
        .map(|row| (row.id, row.tag_name.clone()))
        .collect();
    let article_rows = article::Entity::find()
        .filter(article::Column::DeletedAt.is_null())
        .order_by_asc(article::Column::Id)
        .all(&state.db)
        .await?;
    let mut backup_articles = Vec::with_capacity(article_rows.len());
    let mut slug_by_id = HashMap::new();
    let mut articles_slug = Vec::new();
    for row in &article_rows {
        let slug = row.slug.clone().unwrap_or_else(|| row.id.to_string());
        slug_by_id.insert(row.id, slug.clone());
        articles_slug.push(slug.clone());
        let links = article_tags::Entity::find()
            .filter(article_tags::Column::ArticleId.eq(row.id))
            .all(&state.db)
            .await?;
        let article_tag_names = links
            .iter()
            .filter_map(|link| tag_map.get(&link.tag_id).cloned())
            .collect::<Vec<_>>();
        backup_articles.push(BackupArticle {
            title: row.title.clone(),
            slug: Some(slug),
            markdown: row.markdown.clone().unwrap_or_default(),
            status: if row.status == 1 { 1 } else { 0 },
            category_name: row
                .category_id
                .and_then(|id| category_map.get(&id).cloned()),
            tags: article_tag_names,
            cover: row.cover.clone(),
            seo_title: row.seo_title.clone(),
            seo_description: row.seo_description.clone(),
            seo_keywords: row.seo_keywords.clone(),
            og_image: row.og_image.clone(),
            canonical_url: row.canonical_url.clone(),
            publish_time: format_datetime(row.publish_time),
        });
    }
    let comment_rows = comment::Entity::find()
        .order_by_asc(comment::Column::Id)
        .all(&state.db)
        .await?;
    let comments = comment_rows
        .into_iter()
        .filter_map(|row| {
            let slug = slug_by_id.get(&row.article_id)?.clone();
            Some(BackupComment {
                article_slug: slug,
                qq: row.qq,
                web_url: row.web_url,
                content: row.content,
                status: row.status,
                created_at: format_datetime(row.create_time),
            })
        })
        .collect();
    let _ = articles_slug;
    Ok(BackupPayload {
        version: 1,
        exported_at: format_datetime(Some(now())),
        settings,
        categories,
        tags: tag_map.into_values().collect(),
        articles: backup_articles,
        comments,
    })
}

pub async fn export(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<BackupPayload>>> {
    Ok(success(build_backup(&state).await?))
}

pub async fn offsite(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<crate::services::offsite_backup::OffsiteResult>>> {
    let result = crate::services::offsite_backup::run_backup(&state).await?;
    Ok(success(result))
}

pub async fn import(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<BackupPayload>,
) -> AppResult<Json<ApiResponse<ImportResult>>> {
    if payload.version != 1 {
        return Err(AppError::BadRequest(
            "不支持的备份版本，仅支持 version=1".to_string(),
        ));
    }
    if payload.articles.len() > 5000 || payload.comments.len() > 50_000 {
        return Err(AppError::BadRequest(
            "备份数据量过大，请拆分后导入".to_string(),
        ));
    }
    let mut settings = validate_settings(payload.settings)?;
    if !auth.can("*") {
        // Imported backups must not let a settings delegate inject executable footer markup.
        settings.footer_html = read_settings(&state.db).await?.footer_html;
    }
    let txn = state.db.begin().await?;
    let mut result = ImportResult::default();

    for (key, value) in settings.as_pairs() {
        upsert_setting(&txn, key, &value).await?;
    }
    result.settings_updated = true;

    let mut category_ids: HashMap<String, i64> = category::Entity::find()
        .all(&txn)
        .await?
        .into_iter()
        .map(|row| (row.category_name, row.id))
        .collect();
    for item in payload.categories {
        if let std::collections::hash_map::Entry::Vacant(entry) =
            category_ids.entry(item.name.clone())
        {
            let created = category::ActiveModel {
                id: sea_orm::NotSet,
                category_name: Set(item.name.clone()),
                ioc: Set(item.icon),
                create_time: Set(Some(now())),
                update_time: Set(Some(now())),
            }
            .insert(&txn)
            .await?;
            entry.insert(created.id);
            result.categories_created += 1;
        }
    }
    let default_category_id = if let Some(id) = category_ids.get("默认") {
        *id
    } else {
        let created = category::ActiveModel {
            id: sea_orm::NotSet,
            category_name: Set("默认".to_string()),
            ioc: Set(Some("🌱".to_string())),
            create_time: Set(Some(now())),
            update_time: Set(Some(now())),
        }
        .insert(&txn)
        .await?;
        category_ids.insert("默认".to_string(), created.id);
        result.categories_created += 1;
        created.id
    };

    let existing_tags = tags::Entity::find().all(&txn).await?.len() as i64;
    let mut slug_to_id: HashMap<String, i64> = HashMap::new();
    for item in payload.articles {
        let title = item.title.trim().to_string();
        let markdown = item.markdown.trim().to_string();
        if title.is_empty() || markdown.is_empty() || title.chars().count() > 120 {
            result.skipped_articles.push(title);
            continue;
        }
        let raw_slug = item
            .slug
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| title.clone());
        let slug = crate::database::unique_slug(&txn, &raw_slug, None)
            .await
            .map_err(AppError::Internal)?;
        let title_count = article::Entity::find()
            .filter(article::Column::Title.eq(title.clone()))
            .all(&txn)
            .await?
            .len();
        if title_count > 0 {
            result.skipped_articles.push(title);
            continue;
        }
        let category_id = item
            .category_name
            .as_deref()
            .and_then(|name| category_ids.get(name).copied())
            .unwrap_or(default_category_id);
        let status = if item.status == 1 { 1 } else { 0 };
        let tag_list = normalize_tags(item.tags).unwrap_or_default();
        let created = article::ActiveModel {
            id: sea_orm::NotSet,
            user_id: Set(Some(auth.user.id)),
            category_id: Set(Some(category_id)),
            article_tags: Set(Some(tag_list.join(","))),
            title: Set(title),
            cover: Set(item.cover),
            router: Set(None),
            markdown: Set(Some(markdown)),
            html: Set(None),
            publish_time: Set(if status == 1 {
                parse_time(item.publish_time.as_deref()).or(Some(now()))
            } else {
                None
            }),
            update_time: Set(Some(now())),
            status: Set(status),
            views: Set(Some(0)),
            likes: Set(Some(0)),
            slug: Set(Some(slug.clone())),
            seo_title: Set(
                optional_text("SEO 标题", item.seo_title.as_deref(), 120).unwrap_or(None)
            ),
            seo_description: Set(
                optional_text("SEO 描述", item.seo_description.as_deref(), 300).unwrap_or(None),
            ),
            seo_keywords: Set(
                optional_text("SEO 关键词", item.seo_keywords.as_deref(), 200).unwrap_or(None),
            ),
            og_image: Set(item.og_image),
            canonical_url: Set(item.canonical_url),
            preview_token: Set(Some(nanoid!(24))),
            deleted_at: Set(None),
        }
        .insert(&txn)
        .await?;
        sync_article_tags(&txn, created.id, &tag_list).await?;
        slug_to_id.insert(slug, created.id);
        result.articles_created += 1;
    }
    let new_tags = tags::Entity::find().all(&txn).await?.len() as i64;
    result.tags_created = (new_tags - existing_tags).max(0) as usize;

    for item in payload.comments {
        let Some(article_id) = slug_to_id.get(&item.article_slug).copied() else {
            continue;
        };
        let content = item.content.trim();
        let qq = item.qq.trim();
        if content.is_empty()
            || content.chars().count() > 1000
            || qq.is_empty()
            || qq.chars().count() > 20
        {
            continue;
        }
        comment::ActiveModel {
            id: sea_orm::NotSet,
            comment_id: Set(None),
            article_id: Set(article_id),
            user_id: Set(None),
            qq: Set(qq.to_string()),
            web_url: Set(item.web_url),
            content: Set(content.to_string()),
            create_time: Set(parse_time(item.created_at.as_deref()).or(Some(now()))),
            update_time: Set(Some(now())),
            status: Set(if matches!(item.status, 0..=2) {
                item.status
            } else {
                1
            }),
            manage_token_hash: Set(None),
            ip: Set(None),
        }
        .insert(&txn)
        .await?;
        result.comments_created += 1;
    }
    txn.commit().await?;
    state.invalidate_settings_cache();
    state.invalidate_content_cache();
    Ok(success(result))
}
