use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter,
    QueryOrder, Set, sea_query::Expr,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::notifications,
    error::{AppError, AppResult},
    response::{ApiResponse, normalize_page, success},
    state::AppState,
    utils::{format_datetime, now},
};

#[derive(Debug, Serialize)]
pub struct NotificationView {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub content: String,
    pub link: Option<String>,
    pub read: bool,
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct NotificationPage {
    pub items: Vec<NotificationView>,
    pub total: u64,
    pub unread: u64,
    pub page: u64,
    pub size: u64,
}

#[derive(Debug, Deserialize)]
pub struct NotificationQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub unread_only: Option<bool>,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<NotificationQuery>,
) -> AppResult<Json<ApiResponse<NotificationPage>>> {
    let (page, size) = normalize_page(query.page, query.size, 10, 50);
    let unread = notifications::Entity::find()
        .filter(notifications::Column::UserId.eq(auth.user.id))
        .filter(notifications::Column::ReadAt.is_null())
        .count(&state.db)
        .await?;
    let mut select =
        notifications::Entity::find().filter(notifications::Column::UserId.eq(auth.user.id));
    if query.unread_only.unwrap_or(false) {
        select = select.filter(notifications::Column::ReadAt.is_null());
    }
    let paginator = select
        .order_by_desc(notifications::Column::Id)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let items = rows
        .into_iter()
        .map(|row| NotificationView {
            id: row.id,
            kind: row.kind,
            title: row.title,
            content: row.content,
            link: row.link,
            read: row.read_at.is_some(),
            created_at: format_datetime(row.created_at),
        })
        .collect();
    Ok(success(NotificationPage {
        items,
        total,
        unread,
        page,
        size,
    }))
}

pub async fn mark_read(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let row = notifications::Entity::find_by_id(id)
        .filter(notifications::Column::UserId.eq(auth.user.id))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("通知不存在".to_string()))?;
    if row.read_at.is_none() {
        let mut active = row.into_active_model();
        active.read_at = Set(Some(now()));
        active.update(&state.db).await?;
    }
    Ok(success(true))
}

pub async fn mark_all_read(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<bool>>> {
    notifications::Entity::update_many()
        .col_expr(notifications::Column::ReadAt, Expr::value(Some(now())))
        .filter(notifications::Column::UserId.eq(auth.user.id))
        .filter(notifications::Column::ReadAt.is_null())
        .exec(&state.db)
        .await?;
    Ok(success(true))
}
