use axum::{
    Extension, Json,
    extract::{Path, State},
};
use chrono::{DateTime, NaiveDateTime};
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, Order, QueryOrder, Set};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::timeline,
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
    utils::{
        format_datetime, now,
        text::{optional_text, required_text},
    },
};

#[derive(Debug, Clone, Serialize)]
pub struct TimelineView {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub content: Option<String>,
    pub time: Option<String>,
}

impl From<timeline::Model> for TimelineView {
    fn from(model: timeline::Model) -> Self {
        Self {
            id: model.id,
            kind: model.r#type,
            title: model.title,
            content: model.content,
            time: format_datetime(model.time),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct TimelinePayload {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub content: Option<String>,
    pub time: Option<String>,
}

fn parse_time(value: Option<&str>) -> AppResult<Option<NaiveDateTime>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Ok(Some(parsed.naive_utc()));
    }
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(value, format) {
            return Ok(Some(parsed));
        }
    }
    Err(AppError::BadRequest("时间格式不正确".to_string()))
}

fn validate_payload(
    payload: TimelinePayload,
) -> AppResult<(String, String, Option<String>, NaiveDateTime)> {
    let kind = payload.kind.trim().to_string();
    if !["info", "success", "warning", "error"].contains(&kind.as_str()) {
        return Err(AppError::BadRequest("时间线类型不正确".to_string()));
    }
    let title = required_text("时间线标题", &payload.title, 1, 80)?;
    let content = optional_text("时间线内容", payload.content.as_deref(), 300)?;
    let time = parse_time(payload.time.as_deref())?.unwrap_or_else(now);
    Ok((kind, title, content, time))
}

pub async fn list(
    State(state): State<AppState>,
) -> AppResult<Json<ApiResponse<Vec<TimelineView>>>> {
    if let Some(cached) = state.cache.get::<Vec<TimelineView>>("timeline") {
        return Ok(success(cached));
    }
    let rows = timeline::Entity::find()
        .order_by(timeline::Column::Time, Order::Desc)
        .order_by(timeline::Column::Id, Order::Desc)
        .all(&state.db)
        .await?;
    let views: Vec<TimelineView> = rows.into_iter().map(TimelineView::from).collect();
    state.cache.set(
        "timeline".to_string(),
        views.clone(),
        std::time::Duration::from_secs(60),
    );
    Ok(success(views))
}

pub async fn create(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<TimelinePayload>,
) -> AppResult<Json<ApiResponse<TimelineView>>> {
    let (kind, title, content, time) = validate_payload(payload)?;
    let created = timeline::ActiveModel {
        id: sea_orm::NotSet,
        r#type: Set(kind),
        title: Set(title),
        content: Set(content),
        time: Set(Some(time)),
    }
    .insert(&state.db)
    .await?;
    state.cache.invalidate("timeline");
    Ok(success(TimelineView::from(created)))
}

pub async fn update(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<TimelinePayload>,
) -> AppResult<Json<ApiResponse<TimelineView>>> {
    let existing = timeline::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("时间线条目不存在".to_string()))?;
    let (kind, title, content, time) = validate_payload(payload)?;
    let mut active = existing.into_active_model();
    active.r#type = Set(kind);
    active.title = Set(title);
    active.content = Set(content);
    active.time = Set(Some(time));
    let updated = active.update(&state.db).await?;
    state.cache.invalidate("timeline");
    Ok(success(TimelineView::from(updated)))
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let result = timeline::Entity::delete_by_id(id).exec(&state.db).await?;
    if result.rows_affected == 0 {
        return Err(AppError::NotFound("时间线条目不存在".to_string()));
    }
    state.cache.invalidate("timeline");
    Ok(success(true))
}
