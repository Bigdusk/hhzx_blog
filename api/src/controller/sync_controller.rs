use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter,
    QueryOrder, Set,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::{article, sync_logs, sync_targets},
    error::{AppError, AppResult},
    response::{ApiResponse, PageData, normalize_page, success},
    services::content_sync::{
        SyncOutcome, TargetConfig, parse_config, secret_configured, test_target, validate_config,
    },
    state::AppState,
    utils::{format_datetime, now},
};

#[derive(Debug, Default, Deserialize)]
pub struct TargetPayload {
    pub name: Option<String>,
    pub platform: Option<String>,
    pub enabled: Option<bool>,
    pub app_id: Option<String>,
    pub app_secret: Option<String>,
    pub default_thumb_media_id: Option<String>,
    pub author: Option<String>,
    pub api_base: Option<String>,
    pub url: Option<String>,
    pub token: Option<String>,
    pub secret: Option<String>,
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub clear_secrets: bool,
}

#[derive(Debug, Serialize)]
pub struct SyncTargetView {
    pub id: i64,
    pub name: String,
    pub platform: String,
    pub enabled: bool,
    pub app_id: Option<String>,
    pub app_secret_configured: bool,
    pub default_thumb_media_id: Option<String>,
    pub author: Option<String>,
    pub api_base: Option<String>,
    pub url: Option<String>,
    pub token_configured: bool,
    pub secret_configured: bool,
    pub timeout_secs: u64,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

fn target_view(row: &sync_targets::Model) -> SyncTargetView {
    let config = parse_config(row);
    SyncTargetView {
        id: row.id,
        name: row.name.clone(),
        platform: row.platform.clone(),
        enabled: row.enabled,
        app_id: config.app_id,
        app_secret_configured: secret_configured(config.app_secret.as_deref()),
        default_thumb_media_id: config.default_thumb_media_id,
        author: config.author,
        api_base: config.api_base,
        url: config.url,
        token_configured: secret_configured(config.token.as_deref()),
        secret_configured: secret_configured(config.secret.as_deref()),
        timeout_secs: config.timeout_secs.unwrap_or(10),
        created_at: format_datetime(row.created_at),
        updated_at: format_datetime(row.updated_at),
    }
}

fn optional_trim(value: Option<String>) -> Option<String> {
    value
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
}

fn apply_payload(config: &mut TargetConfig, payload: TargetPayload) {
    if let Some(value) = payload.app_id {
        config.app_id = optional_trim(Some(value));
    }
    if let Some(value) = payload.default_thumb_media_id {
        config.default_thumb_media_id = optional_trim(Some(value));
    }
    if let Some(value) = payload.author {
        config.author = optional_trim(Some(value));
    }
    if let Some(value) = payload.api_base {
        config.api_base = optional_trim(Some(value));
    }
    if let Some(value) = payload.url {
        config.url = optional_trim(Some(value));
    }
    if let Some(value) = payload.timeout_secs {
        config.timeout_secs = Some(value.clamp(2, 30));
    }
    if payload.clear_secrets {
        config.app_secret = None;
        config.token = None;
        config.secret = None;
    } else {
        if let Some(value) = optional_trim(payload.app_secret) {
            config.app_secret = Some(value);
        }
        if let Some(value) = optional_trim(payload.token) {
            config.token = Some(value);
        }
        if let Some(value) = optional_trim(payload.secret) {
            config.secret = Some(value);
        }
    }
}

pub async fn list_targets(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<Vec<SyncTargetView>>>> {
    let rows = sync_targets::Entity::find()
        .order_by_asc(sync_targets::Column::Id)
        .all(&state.db)
        .await?;
    Ok(success(rows.iter().map(target_view).collect()))
}

fn valid_name(value: Option<String>) -> AppResult<String> {
    let name = value.unwrap_or_default().trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::BadRequest(
            "同步目标名称长度需为 1-100 个字符".to_string(),
        ));
    }
    Ok(name)
}

pub async fn create_target(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<TargetPayload>,
) -> AppResult<Json<ApiResponse<SyncTargetView>>> {
    let name = valid_name(payload.name.clone())?;
    let platform = payload
        .platform
        .clone()
        .unwrap_or_default()
        .trim()
        .to_string();
    if !matches!(platform.as_str(), "wechat_mp" | "webhook") {
        return Err(AppError::BadRequest(
            "平台仅支持 wechat_mp 或 webhook".to_string(),
        ));
    }
    let enabled = payload.enabled.unwrap_or(true);
    let mut config = TargetConfig::default();
    apply_payload(&mut config, payload);
    validate_config(&platform, &config).map_err(AppError::BadRequest)?;
    let timestamp = now();
    let config_json = serde_json::to_string(&config)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("保存同步配置失败: {error}")))?;
    let row = sync_targets::ActiveModel {
        id: sea_orm::NotSet,
        name: Set(name),
        platform: Set(platform),
        enabled: Set(enabled),
        config: Set(config_json),
        created_at: Set(Some(timestamp)),
        updated_at: Set(Some(timestamp)),
    }
    .insert(&state.db)
    .await?;
    Ok(success(target_view(&row)))
}

pub async fn update_target(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<TargetPayload>,
) -> AppResult<Json<ApiResponse<SyncTargetView>>> {
    let row = sync_targets::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("同步目标不存在".to_string()))?;
    let mut config = parse_config(&row);
    let name = match payload.name.clone() {
        Some(value) => valid_name(Some(value))?,
        None => row.name.clone(),
    };
    let platform = optional_trim(payload.platform.clone()).unwrap_or_else(|| row.platform.clone());
    if !matches!(platform.as_str(), "wechat_mp" | "webhook") {
        return Err(AppError::BadRequest(
            "平台仅支持 wechat_mp 或 webhook".to_string(),
        ));
    }
    let enabled = payload.enabled.unwrap_or(row.enabled);
    apply_payload(&mut config, payload);
    validate_config(&platform, &config).map_err(AppError::BadRequest)?;
    let config_json = serde_json::to_string(&config)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("保存同步配置失败: {error}")))?;
    let mut active = row.into_active_model();
    active.name = Set(name);
    active.platform = Set(platform);
    active.enabled = Set(enabled);
    active.config = Set(config_json);
    active.updated_at = Set(Some(now()));
    let updated = active.update(&state.db).await?;
    Ok(success(target_view(&updated)))
}

pub async fn delete_target(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let result = sync_targets::Entity::delete_by_id(id)
        .exec(&state.db)
        .await?;
    if result.rows_affected == 0 {
        return Err(AppError::NotFound("同步目标不存在".to_string()));
    }
    Ok(success(true))
}

#[derive(Debug, Serialize)]
pub struct SyncTestView {
    pub detail: String,
    pub http_status: Option<i32>,
    pub remote_id: Option<String>,
    pub remote_url: Option<String>,
}

pub async fn test_target_config(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<SyncTestView>>> {
    let target = sync_targets::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("同步目标不存在".to_string()))?;
    let outcome = test_target(&state, &target).await?;
    Ok(success(view_outcome(outcome)))
}

fn view_outcome(outcome: SyncOutcome) -> SyncTestView {
    SyncTestView {
        detail: outcome.detail,
        http_status: outcome.http_status,
        remote_id: outcome.remote_id,
        remote_url: outcome.remote_url,
    }
}

#[derive(Debug, Serialize)]
pub struct SyncLogView {
    pub id: i64,
    pub article_id: i64,
    pub target_id: i64,
    pub target_name: String,
    pub platform: String,
    pub article_version: String,
    pub status: String,
    pub attempts: i32,
    pub http_status: Option<i32>,
    pub remote_id: Option<String>,
    pub remote_url: Option<String>,
    pub detail: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

fn log_view(row: sync_logs::Model) -> SyncLogView {
    SyncLogView {
        id: row.id,
        article_id: row.article_id,
        target_id: row.target_id,
        target_name: row.target_name,
        platform: row.platform,
        article_version: row.article_version,
        status: row.status,
        attempts: row.attempts,
        http_status: row.http_status,
        remote_id: row.remote_id,
        remote_url: row.remote_url,
        detail: row.detail,
        created_at: format_datetime(row.created_at),
        updated_at: format_datetime(row.updated_at),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct SyncLogQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub status: Option<String>,
    pub target_id: Option<i64>,
    pub article_id: Option<i64>,
}

pub async fn list_logs(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<SyncLogQuery>,
) -> AppResult<Json<ApiResponse<PageData<SyncLogView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 20, 100);
    let mut select = sync_logs::Entity::find();
    if let Some(status) = optional_trim(query.status) {
        select = select.filter(sync_logs::Column::Status.eq(status));
    }
    if let Some(target_id) = query.target_id {
        select = select.filter(sync_logs::Column::TargetId.eq(target_id));
    }
    if let Some(article_id) = query.article_id {
        select = select.filter(sync_logs::Column::ArticleId.eq(article_id));
    }
    let paginator = select
        .order_by_desc(sync_logs::Column::Id)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    Ok(success(PageData::new(
        rows.into_iter().map(log_view).collect(),
        total,
        page,
        size,
    )))
}

pub async fn manual_sync(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(article_id): Path<i64>,
) -> AppResult<Json<ApiResponse<serde_json::Value>>> {
    let article = article::Entity::find_by_id(article_id)
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| {
            AppError::NotFound("文章不存在或尚未发布，只有已发布文章可以同步".to_string())
        })?;
    let queued =
        crate::services::content_sync::schedule_article_sync(&state, &article, true).await?;
    Ok(success(serde_json::json!({ "queued": queued })))
}

pub async fn retry_log(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<SyncLogView>>> {
    let old = sync_logs::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("同步记录不存在".to_string()))?;
    let target = sync_targets::Entity::find_by_id(old.target_id)
        .one(&state.db)
        .await?;
    let (name, platform) = target
        .map(|item| (item.name, item.platform))
        .unwrap_or((old.target_name.clone(), old.platform.clone()));
    let timestamp = now();
    let created = sync_logs::ActiveModel {
        id: sea_orm::NotSet,
        article_id: Set(old.article_id),
        target_id: Set(old.target_id),
        target_name: Set(name),
        platform: Set(platform),
        article_version: Set(format!("retry:{}", chrono::Utc::now().timestamp_millis())),
        status: Set("pending".to_string()),
        attempts: Set(0),
        http_status: Set(None),
        remote_id: Set(None),
        remote_url: Set(None),
        detail: Set(None),
        created_at: Set(Some(timestamp)),
        updated_at: Set(Some(timestamp)),
    }
    .insert(&state.db)
    .await?;
    crate::services::jobs::enqueue_content_sync(&state, created.id).await?;
    Ok(success(log_view(created)))
}
