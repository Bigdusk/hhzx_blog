use axum::{
    Extension, Json,
    extract::{Path, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, Set,
};
use serde::Deserialize;
use std::collections::HashMap;

use crate::{
    auth::AuthUser,
    dto::CategoryView,
    entity::{article, category},
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
    utils::{
        now,
        text::{optional_text, required_text},
    },
};

#[derive(Debug, Deserialize)]
pub struct CategoryPayload {
    pub name: String,
    pub icon: Option<String>,
}

pub async fn category_views(state: &AppState) -> AppResult<Vec<CategoryView>> {
    if let Some(cached) = state.cache.get::<Vec<CategoryView>>("categories") {
        return Ok(cached);
    }
    let rows = category::Entity::find()
        .order_by_asc(category::Column::Id)
        .all(&state.db)
        .await?;
    let category_ids: Vec<Option<i64>> = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .select_only()
        .column(article::Column::CategoryId)
        .into_tuple()
        .all(&state.db)
        .await?;
    let mut counts: HashMap<i64, u64> = HashMap::new();
    for category_id in category_ids.into_iter().flatten() {
        *counts.entry(category_id).or_insert(0) += 1;
    }
    let views: Vec<CategoryView> = rows
        .into_iter()
        .map(|row| CategoryView {
            article_count: *counts.get(&row.id).unwrap_or(&0),
            id: row.id,
            name: row.category_name,
            icon: row.ioc,
        })
        .collect();
    state.cache.set(
        "categories".to_string(),
        views.clone(),
        std::time::Duration::from_secs(60),
    );
    Ok(views)
}

pub async fn list(
    State(state): State<AppState>,
) -> AppResult<Json<ApiResponse<Vec<CategoryView>>>> {
    Ok(success(category_views(&state).await?))
}

async fn validate_payload(
    state: &AppState,
    payload: CategoryPayload,
    exclude_id: Option<i64>,
) -> AppResult<(String, Option<String>)> {
    let name = required_text("分类名称", &payload.name, 1, 30)?;
    let icon = optional_text("分类图标", payload.icon.as_deref(), 40)?;
    let mut query =
        category::Entity::find().filter(category::Column::CategoryName.eq(name.clone()));
    if let Some(id) = exclude_id {
        query = query.filter(category::Column::Id.ne(id));
    }
    if query.one(&state.db).await?.is_some() {
        return Err(AppError::Conflict("分类名称已存在".to_string()));
    }
    Ok((name, icon))
}

pub async fn create(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<CategoryPayload>,
) -> AppResult<Json<ApiResponse<CategoryView>>> {
    let (name, icon) = validate_payload(&state, payload, None).await?;
    let timestamp = now();
    let created = category::ActiveModel {
        id: sea_orm::NotSet,
        category_name: Set(name),
        ioc: Set(icon),
        create_time: Set(Some(timestamp)),
        update_time: Set(Some(timestamp)),
    }
    .insert(&state.db)
    .await?;
    state.invalidate_content_cache();
    Ok(success(CategoryView {
        id: created.id,
        name: created.category_name,
        icon: created.ioc,
        article_count: 0,
    }))
}

pub async fn update(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<CategoryPayload>,
) -> AppResult<Json<ApiResponse<CategoryView>>> {
    let existing = category::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("分类不存在".to_string()))?;
    let (name, icon) = validate_payload(&state, payload, Some(id)).await?;
    let mut active = existing.into_active_model();
    active.category_name = Set(name);
    active.ioc = Set(icon);
    active.update_time = Set(Some(now()));
    let updated = active.update(&state.db).await?;
    state.invalidate_content_cache();
    let count = article::Entity::find()
        .filter(article::Column::CategoryId.eq(id))
        .filter(article::Column::Status.eq(1))
        .count(&state.db)
        .await?;
    Ok(success(CategoryView {
        id: updated.id,
        name: updated.category_name,
        icon: updated.ioc,
        article_count: count,
    }))
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let existing = category::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("分类不存在".to_string()))?;
    let count = article::Entity::find()
        .filter(article::Column::CategoryId.eq(id))
        .count(&state.db)
        .await?;
    if count > 0 {
        return Err(AppError::Conflict(
            "该分类下还有文章，请先移动或删除这些文章".to_string(),
        ));
    }
    category::Entity::delete_by_id(existing.id)
        .exec(&state.db)
        .await?;
    state.invalidate_content_cache();
    Ok(success(true))
}
