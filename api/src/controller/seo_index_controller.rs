use std::collections::HashMap;

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ColumnTrait, Condition, EntityTrait, Order, PaginatorTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::{article, article_index_checks},
    error::{AppError, AppResult},
    response::{ApiResponse, PageData, normalize_page, success},
    services::{
        index_check::{CheckResult, check_article},
        seo_push::article_public_url,
    },
    state::AppState,
    utils::format_datetime,
};

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatusView {
    pub status: String,
    pub detail: Option<String>,
    pub http_status: Option<i32>,
    pub checked_at: Option<String>,
}

impl Default for EngineStatusView {
    fn default() -> Self {
        Self {
            status: "unchecked".to_string(),
            detail: None,
            http_status: None,
            checked_at: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ArticleIndexView {
    pub id: i64,
    pub title: String,
    pub slug: String,
    pub url: String,
    pub publish_time: Option<String>,
    pub update_time: Option<String>,
    pub google: EngineStatusView,
    pub bing: EngineStatusView,
    pub baidu: EngineStatusView,
    pub last_checked_at: Option<String>,
}

fn view_from_rows(
    model: article::Model,
    rows: &[article_index_checks::Model],
    url: String,
) -> ArticleIndexView {
    let mut google = EngineStatusView::default();
    let mut bing = EngineStatusView::default();
    let mut baidu = EngineStatusView::default();
    let mut last_checked = None;
    for row in rows.iter().filter(|row| row.article_id == model.id) {
        if last_checked.is_none() || row.checked_at > last_checked {
            last_checked = row.checked_at;
        }
        let view = EngineStatusView {
            status: row.status.clone(),
            detail: row.detail.clone(),
            http_status: row.http_status,
            checked_at: format_datetime(row.checked_at),
        };
        match row.engine.as_str() {
            "google" => google = view,
            "bing" => bing = view,
            "baidu" => baidu = view,
            _ => {}
        }
    }
    ArticleIndexView {
        id: model.id,
        slug: model.slug.unwrap_or_else(|| model.id.to_string()),
        title: model.title,
        url,
        publish_time: format_datetime(model.publish_time),
        update_time: format_datetime(model.update_time),
        google,
        bing,
        baidu,
        last_checked_at: format_datetime(last_checked),
    }
}

#[derive(Debug, Deserialize)]
pub struct IndexListQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<IndexListQuery>,
) -> AppResult<Json<ApiResponse<PageData<ArticleIndexView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 10, 50);
    let mut select = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null());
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
        let pattern = format!("%{}%", escape_like(keyword));
        select = select.filter(
            Condition::any()
                .add(article::Column::Title.like(&pattern))
                .add(article::Column::Slug.like(&pattern)),
        );
    }
    let paginator = select
        .order_by(article::Column::PublishTime, Order::Desc)
        .order_by(article::Column::Id, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let models = paginator.fetch_page(page - 1).await?;
    let ids: Vec<i64> = models.iter().map(|item| item.id).collect();
    let checks = if ids.is_empty() {
        Vec::new()
    } else {
        article_index_checks::Entity::find()
            .filter(article_index_checks::Column::ArticleId.is_in(ids))
            .all(&state.db)
            .await?
    };
    let base = state.config.public_url.trim_end_matches('/');
    let items = models
        .into_iter()
        .map(|model| {
            let slug = model.slug.clone().unwrap_or_else(|| model.id.to_string());
            let url = format!("{base}/article/{slug}");
            view_from_rows(model, &checks, url)
        })
        .collect();
    Ok(success(PageData::new(items, total, page, size)))
}

/// Run a live index-status inspection for one published article.
pub async fn check(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<ArticleIndexView>>> {
    let model = article::Entity::find_by_id(id)
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| {
            AppError::NotFound("文章不存在或尚未发布，只有已发布文章可以检测收录".to_string())
        })?;
    let results = check_article(&state, &model).await?;
    let rows: Vec<article_index_checks::Model> = article_index_checks::Entity::find()
        .filter(article_index_checks::Column::ArticleId.eq(id))
        .all(&state.db)
        .await?;
    let url = article_public_url(&state, &model);
    let view = view_from_rows(model, &rows, url);
    let _ = results;
    Ok(success(view))
}

pub async fn check_batch(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    body: Option<Json<serde_json::Value>>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    let limit = body
        .as_ref()
        .and_then(|Json(value)| value.get("limit"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(state.config.index_check_batch_size)
        .clamp(1, 100) as usize;
    let stale_hours = body
        .as_ref()
        .and_then(|Json(value)| value.get("stale_hours"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let checked =
        crate::services::index_check::batch_check_published(&state, stale_hours, limit).await?;
    Ok(success(
        serde_json::json!({ "checked": checked, "limit": limit }),
    ))
}

/// Convenience for controllers/tests: latest check results grouped by engine.
#[allow(dead_code)]
pub fn result_map(results: Vec<CheckResult>) -> HashMap<String, CheckResult> {
    results
        .into_iter()
        .map(|result| (result.engine.clone(), result))
        .collect()
}
