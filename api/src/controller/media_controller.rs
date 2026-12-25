use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ColumnTrait, Condition, EntityTrait, Order, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::{article, article_revisions, k_v, media, user},
    error::{AppError, AppResult},
    response::{ApiResponse, PageData, normalize_page, success},
    state::AppState,
    utils::format_datetime,
};

use super::file_controller::delete_uploaded_url;

#[derive(Debug, Serialize)]
pub struct MediaView {
    pub id: i64,
    pub file_name: String,
    pub original_name: String,
    pub url: String,
    pub thumbnail_url: Option<String>,
    pub medium_url: Option<String>,
    pub mime_type: String,
    pub size_bytes: i64,
    pub width: i32,
    pub height: i32,
    pub uploaded_by: Option<i64>,
    pub created_at: Option<String>,
}

impl From<media::Model> for MediaView {
    fn from(row: media::Model) -> Self {
        Self {
            id: row.id,
            file_name: row.file_name,
            original_name: row.original_name,
            url: row.url,
            thumbnail_url: row.thumbnail_url,
            medium_url: row.medium_url,
            mime_type: row.mime_type,
            size_bytes: row.size_bytes,
            width: row.width,
            height: row.height,
            uploaded_by: row.uploaded_by,
            created_at: format_datetime(row.created_at),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct MediaQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OrphanList {
    pub count: usize,
    pub total_bytes: i64,
    pub items: Vec<MediaView>,
}

#[derive(Debug, Serialize)]
pub struct CleanupResult {
    pub deleted_count: usize,
    pub freed_bytes: i64,
}

async fn url_referenced<C: sea_orm::ConnectionTrait>(db: &C, url: &str) -> AppResult<bool> {
    let pattern = format!("%{url}%");
    let article_count = article::Entity::find()
        .filter(
            Condition::any()
                .add(article::Column::Cover.eq(url))
                .add(article::Column::OgImage.eq(url))
                .add(article::Column::Markdown.like(&pattern)),
        )
        .count(db)
        .await?;
    if article_count > 0 {
        return Ok(true);
    }
    let revision_count = article_revisions::Entity::find()
        .filter(
            Condition::any()
                .add(article_revisions::Column::Cover.eq(url))
                .add(article_revisions::Column::Markdown.like(&pattern)),
        )
        .count(db)
        .await?;
    if revision_count > 0 {
        return Ok(true);
    }
    let user_count = user::Entity::find()
        .filter(user::Column::Avatar.eq(url))
        .count(db)
        .await?;
    if user_count > 0 {
        return Ok(true);
    }
    let kv_count = k_v::Entity::find()
        .filter(k_v::Column::Value.like(&pattern))
        .count(db)
        .await?;
    Ok(kv_count > 0)
}

async fn media_referenced(state: &AppState, row: &media::Model) -> AppResult<bool> {
    if url_referenced(&state.db, &row.url).await? {
        return Ok(true);
    }
    if let Some(thumb) = row.thumbnail_url.as_deref()
        && url_referenced(&state.db, thumb).await?
    {
        return Ok(true);
    }
    if let Some(medium) = row.medium_url.as_deref()
        && url_referenced(&state.db, medium).await?
    {
        return Ok(true);
    }
    Ok(false)
}

pub async fn list(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<MediaQuery>,
) -> AppResult<Json<ApiResponse<PageData<MediaView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 24, 100);
    let mut select = media::Entity::find();
    if !auth.can("media:manage") {
        select = select.filter(media::Column::UploadedBy.eq(auth.user.id));
    }
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if keyword.chars().count() > 60 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 60 个字符".to_string(),
            ));
        }
        select = select.filter(media::Column::OriginalName.like(format!("%{keyword}%")));
    }
    let paginator = select
        .order_by(media::Column::Id, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    Ok(success(PageData::new(
        rows.into_iter().map(MediaView::from).collect(),
        total,
        page,
        size,
    )))
}

pub async fn remove(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let row = media::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("媒体文件不存在".to_string()))?;
    if !auth.can("media:manage") && row.uploaded_by != Some(auth.user.id) {
        return Err(AppError::Forbidden(
            "只能删除自己上传的媒体文件".to_string(),
        ));
    }
    if media_referenced(&state, &row).await? {
        return Err(AppError::Conflict(
            "该图片仍被文章、头像或站点设置引用，请先解除引用后再删除".to_string(),
        ));
    }
    media::Entity::delete_by_id(row.id).exec(&state.db).await?;
    delete_uploaded_url(&state, &row.url).await;
    if let Some(thumb) = row.thumbnail_url.as_deref() {
        delete_uploaded_url(&state, thumb).await;
    }
    if let Some(medium) = row.medium_url.as_deref() {
        delete_uploaded_url(&state, medium).await;
    }
    Ok(success(true))
}

pub async fn orphans(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<OrphanList>>> {
    if !auth.can("media:manage") {
        return Err(AppError::Forbidden(
            "扫描孤立媒体需要媒体管理权限".to_string(),
        ));
    }
    let rows = media::Entity::find().all(&state.db).await?;
    let mut items = Vec::new();
    let mut total_bytes = 0;
    for row in rows {
        if !media_referenced(&state, &row).await? {
            total_bytes += row.size_bytes;
            items.push(MediaView::from(row));
        }
    }
    Ok(success(OrphanList {
        count: items.len(),
        total_bytes,
        items,
    }))
}

pub async fn cleanup(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<CleanupResult>>> {
    if !auth.can("media:manage") && !auth.can("control:manage") {
        return Err(AppError::Forbidden(
            "清理孤立媒体需要媒体管理权限".to_string(),
        ));
    }
    let rows = media::Entity::find().all(&state.db).await?;
    let mut deleted_count = 0;
    let mut freed_bytes = 0;
    for row in rows {
        if media_referenced(&state, &row).await? {
            continue;
        }
        media::Entity::delete_by_id(row.id).exec(&state.db).await?;
        delete_uploaded_url(&state, &row.url).await;
        if let Some(thumb) = row.thumbnail_url.as_deref() {
            delete_uploaded_url(&state, thumb).await;
        }
        if let Some(medium) = row.medium_url.as_deref() {
            delete_uploaded_url(&state, medium).await;
        }
        deleted_count += 1;
        freed_bytes += row.size_bytes;
    }
    let _ = media::Entity::find()
        .select_only()
        .column(media::Column::Id)
        .all(&state.db)
        .await;
    Ok(success(CleanupResult {
        deleted_count,
        freed_bytes,
    }))
}
