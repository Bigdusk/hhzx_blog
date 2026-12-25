use std::collections::{HashMap, HashSet};

use axum::{
    Extension, Json,
    extract::{Path, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder,
    QuerySelect, Set, TransactionTrait,
};
use serde::Deserialize;

use crate::{
    auth::AuthUser,
    dto::TagView,
    entity::{article, article_tags, tags},
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
    utils::{now, text::required_text},
};

use super::article_controller::recompute_legacy_article_tags;

#[derive(Debug, Deserialize)]
pub struct TagPayload {
    pub name: String,
}

async fn build_tag_views(state: &AppState) -> AppResult<Vec<TagView>> {
    if let Some(cached) = state.cache.get::<Vec<TagView>>("tags") {
        return Ok(cached);
    }
    let rows = tags::Entity::find()
        .order_by_asc(tags::Column::Id)
        .all(&state.db)
        .await?;
    let published_ids: Vec<i64> = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .select_only()
        .column(article::Column::Id)
        .into_tuple()
        .all(&state.db)
        .await?;
    let mut counts: HashMap<i64, u64> = HashMap::new();
    if !published_ids.is_empty() {
        let links = article_tags::Entity::find()
            .filter(article_tags::Column::ArticleId.is_in(published_ids))
            .all(&state.db)
            .await?;
        for link in links {
            *counts.entry(link.tag_id).or_insert(0) += 1;
        }
    }
    let views: Vec<TagView> = rows
        .into_iter()
        .map(|row| TagView {
            article_count: *counts.get(&row.id).unwrap_or(&0),
            id: row.id,
            name: row.tag_name,
        })
        .collect();
    state.cache.set(
        "tags".to_string(),
        views.clone(),
        std::time::Duration::from_secs(60),
    );
    Ok(views)
}

pub async fn list(State(state): State<AppState>) -> AppResult<Json<ApiResponse<Vec<TagView>>>> {
    Ok(success(build_tag_views(&state).await?))
}

async fn validate_name(state: &AppState, raw: &str, exclude_id: Option<i64>) -> AppResult<String> {
    let name = required_text("标签名称", raw.trim().trim_start_matches('#'), 1, 20)?;
    let mut query = tags::Entity::find().filter(tags::Column::TagName.eq(name.clone()));
    if let Some(id) = exclude_id {
        query = query.filter(tags::Column::Id.ne(id));
    }
    if query.one(&state.db).await?.is_some() {
        return Err(AppError::Conflict("标签名称已存在".to_string()));
    }
    Ok(name)
}

pub async fn create(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<TagPayload>,
) -> AppResult<Json<ApiResponse<TagView>>> {
    let name = validate_name(&state, &payload.name, None).await?;
    let timestamp = now();
    let created = tags::ActiveModel {
        id: sea_orm::NotSet,
        tag_name: Set(name),
        created_at: Set(timestamp),
        updated_at: Set(timestamp),
    }
    .insert(&state.db)
    .await?;
    state.invalidate_content_cache();
    Ok(success(TagView {
        id: created.id,
        name: created.tag_name,
        article_count: 0,
    }))
}

pub async fn update(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<TagPayload>,
) -> AppResult<Json<ApiResponse<TagView>>> {
    let existing = tags::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("标签不存在".to_string()))?;
    let name = validate_name(&state, &payload.name, Some(id)).await?;
    let mut active = existing.into_active_model();
    active.tag_name = Set(name);
    active.updated_at = Set(now());
    let updated = active.update(&state.db).await?;

    let links = article_tags::Entity::find()
        .filter(article_tags::Column::TagId.eq(id))
        .all(&state.db)
        .await?;
    let affected: HashSet<i64> = links.iter().map(|link| link.article_id).collect();
    for article_id in affected {
        recompute_legacy_article_tags(&state.db, article_id).await?;
    }
    state.invalidate_content_cache();
    let views = build_tag_views(&state).await?;
    let view = views
        .into_iter()
        .find(|tag| tag.id == updated.id)
        .unwrap_or(TagView {
            id: updated.id,
            name: updated.tag_name,
            article_count: 0,
        });
    Ok(success(view))
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let existing = tags::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("标签不存在".to_string()))?;
    let txn = state.db.begin().await?;
    let links = article_tags::Entity::find()
        .filter(article_tags::Column::TagId.eq(id))
        .all(&txn)
        .await?;
    let affected: HashSet<i64> = links.iter().map(|link| link.article_id).collect();
    article_tags::Entity::delete_many()
        .filter(article_tags::Column::TagId.eq(id))
        .exec(&txn)
        .await?;
    tags::Entity::delete_by_id(existing.id).exec(&txn).await?;
    for article_id in affected {
        recompute_legacy_article_tags(&txn, article_id).await?;
    }
    txn.commit().await?;
    state.invalidate_content_cache();
    Ok(success(true))
}
