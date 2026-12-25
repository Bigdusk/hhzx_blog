use axum::{
    Json,
    extract::{Path, State},
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QuerySelect};
use serde::Serialize;

use crate::{
    entity::{article, user},
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
    utils::format_datetime,
};

#[derive(Debug, Serialize)]
pub struct AuthorProfile {
    pub id: i64,
    pub username: String,
    pub nickname: String,
    pub avatar: Option<String>,
    pub article_count: usize,
    pub total_views: i64,
    pub total_likes: i64,
    pub joined_at: Option<String>,
}

pub async fn profile(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<AuthorProfile>>> {
    let author = user::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("作者不存在".to_string()))?;
    let rows: Vec<(Option<i64>, Option<i64>)> = article::Entity::find()
        .filter(article::Column::UserId.eq(id))
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .select_only()
        .column(article::Column::Views)
        .column(article::Column::Likes)
        .into_tuple()
        .all(&state.db)
        .await?;
    let total_views: i64 = rows.iter().map(|(views, _)| views.unwrap_or(0)).sum();
    let total_likes: i64 = rows.iter().map(|(_, likes)| likes.unwrap_or(0)).sum();
    Ok(success(AuthorProfile {
        id: author.id,
        username: author.username.clone(),
        nickname: author
            .nickname
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(author.username),
        avatar: author.avatar,
        article_count: rows.len(),
        total_views,
        total_likes,
        joined_at: format_datetime(author.create_time),
    }))
}
