use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, Order, PaginatorTrait,
    QueryFilter, QueryOrder, Set,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::{article, seo_push_logs, seo_push_settings},
    error::{AppError, AppResult},
    response::{ApiResponse, PageData, normalize_page, success},
    services::seo_push::{active_channels, load_settings, schedule_article_push},
    state::AppState,
    utils::{format_datetime, now},
};

#[derive(Debug, Serialize)]
pub struct ChannelConfigView {
    pub enabled: bool,
    pub configured: bool,
    pub note: String,
}

#[derive(Debug, Serialize)]
pub struct SeoPushConfigView {
    pub public_url: String,
    pub auto_submit: bool,
    pub timeout_secs: u64,
    pub active_channels: Vec<String>,
    pub indexnow_enabled: bool,
    pub indexnow_endpoint: String,
    pub indexnow_key_location: String,
    pub indexnow_key: String,
    pub baidu_configured: bool,
    pub baidu_site: String,
    pub baidu_endpoint: String,
    pub bing_configured: bool,
    pub bing_site_url: String,
    pub google_configured: bool,
    pub google_site_url: String,
    pub updated_at: Option<String>,
    pub google: ChannelConfigView,
}

fn config_view(state: &AppState, settings: &seo_push_settings::Model) -> SeoPushConfigView {
    SeoPushConfigView {
        public_url: state.config.public_url.clone(),
        auto_submit: settings.auto_submit,
        timeout_secs: settings.timeout_secs.clamp(2, 30) as u64,
        active_channels: active_channels(settings).into_iter().map(ToOwned::to_owned).collect(),
        indexnow_enabled: settings.indexnow_enabled,
        indexnow_endpoint: settings.indexnow_endpoint.clone(),
        indexnow_key_location: settings.indexnow_key_location.clone(),
        indexnow_key: settings.indexnow_key.clone(),
        baidu_configured: settings.baidu_token.as_deref().is_some_and(|token| !token.trim().is_empty()),
        baidu_site: settings.baidu_site.clone(),
        baidu_endpoint: settings.baidu_endpoint.clone(),
        bing_configured: settings.bing_api_key.as_deref().is_some_and(|key| !key.trim().is_empty()),
        bing_site_url: settings
            .bing_site_url
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| state.config.public_url.trim_end_matches('/').to_string()),
        google_configured: settings
            .google_service_account_json
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty()),
        google_site_url: settings
            .google_site_url
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| format!("{}/", state.config.public_url.trim_end_matches('/'))),
        updated_at: format_datetime(settings.updated_at),
        google: ChannelConfigView {
            enabled: false,
            configured: false,
            note: "Google 不提供普通博客文章的 URL 提交 API（Indexing API 仅支持 JobPosting/BroadcastEvent）；Google 通过 sitemap、RSS 与站内外链接自动发现更新。".to_string(),
        },
    }
}

pub async fn config(
    State(state): State<AppState>,
) -> AppResult<Json<ApiResponse<SeoPushConfigView>>> {
    let settings = load_settings(&state).await?;
    Ok(success(config_view(&state, &settings)))
}

#[derive(Debug, Deserialize)]
pub struct SeoPushUpdatePayload {
    pub auto_submit: bool,
    pub indexnow_enabled: bool,
    pub indexnow_key: Option<String>,
    pub indexnow_endpoint: Option<String>,
    pub indexnow_key_location: Option<String>,
    pub baidu_token: Option<String>,
    #[serde(default)]
    pub clear_baidu_token: bool,
    pub baidu_site: Option<String>,
    pub baidu_endpoint: Option<String>,
    pub bing_api_key: Option<String>,
    #[serde(default)]
    pub clear_bing_api_key: bool,
    pub bing_site_url: Option<String>,
    pub google_service_account_json: Option<String>,
    #[serde(default)]
    pub clear_google_service_account: bool,
    pub google_site_url: Option<String>,
    pub timeout_secs: u64,
}

fn clean_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn validate_http_endpoint(label: &str, value: &str) -> AppResult<String> {
    let parsed = reqwest::Url::parse(value)
        .map_err(|_| AppError::BadRequest(format!("{label}不是合法的 URL")))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::BadRequest(format!(
            "{label}必须是 http:// 或 https:// 地址"
        )));
    }
    Ok(value.trim().to_string())
}

/// Update runtime SEO push settings. Changes are persisted in `seo_push_settings` and used by
/// the very next publish/manual-push task; no API restart is required.
pub async fn update(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<SeoPushUpdatePayload>,
) -> AppResult<Json<ApiResponse<SeoPushConfigView>>> {
    if !(2..=30).contains(&payload.timeout_secs) {
        return Err(AppError::BadRequest(
            "推送超时必须在 2 到 30 秒之间".to_string(),
        ));
    }
    let current = load_settings(&state).await?;
    let default_key = state.config.seo_push.indexnow_key.clone();
    let indexnow_key = match clean_optional(payload.indexnow_key.as_deref()) {
        Some(key) => key,
        None => default_key,
    };
    if !(8..=128).contains(&indexnow_key.len())
        || !indexnow_key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return Err(AppError::BadRequest(
            "IndexNow 密钥必须是 8-128 位字母、数字或短横线".to_string(),
        ));
    }
    let indexnow_endpoint = match clean_optional(payload.indexnow_endpoint.as_deref()) {
        Some(value) => validate_http_endpoint("IndexNow 提交地址", &value)?,
        None => "https://api.indexnow.org/indexnow".to_string(),
    };
    let public_base = state.config.public_url.trim_end_matches('/').to_string();
    let indexnow_key_location = match clean_optional(payload.indexnow_key_location.as_deref()) {
        Some(value) => validate_http_endpoint("IndexNow 验证文件地址", &value)?,
        None => format!("{public_base}/indexnow-key.txt"),
    };
    if !indexnow_key_location.starts_with(&format!("{public_base}/")) {
        return Err(AppError::BadRequest(format!(
            "IndexNow 验证文件地址必须位于当前站点域名下（{public_base}/...）"
        )));
    }
    let baidu_site = match clean_optional(payload.baidu_site.as_deref()) {
        Some(value) => validate_http_endpoint("百度站点地址", value.trim_end_matches('/'))?,
        None => state.config.seo_push.baidu_site.clone(),
    };
    let baidu_endpoint = match clean_optional(payload.baidu_endpoint.as_deref()) {
        Some(value) => validate_http_endpoint("百度推送地址", &value)?,
        None => "http://data.zz.baidu.com/urls".to_string(),
    };
    let baidu_token = if payload.clear_baidu_token {
        None
    } else if let Some(token) = clean_optional(payload.baidu_token.as_deref()) {
        if token.len() > 255
            || token
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(AppError::BadRequest(
                "百度推送 Token 格式不正确".to_string(),
            ));
        }
        Some(token)
    } else {
        current.baidu_token.clone()
    };
    let bing_api_key = if payload.clear_bing_api_key {
        None
    } else if let Some(key) = clean_optional(payload.bing_api_key.as_deref()) {
        if key.len() > 255 || key.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return Err(AppError::BadRequest(
                "Bing Webmaster API Key 格式不正确".to_string(),
            ));
        }
        Some(key)
    } else {
        current.bing_api_key.clone()
    };
    let bing_site_url = match clean_optional(payload.bing_site_url.as_deref()) {
        Some(value) => validate_http_endpoint("Bing 站点地址", value.trim_end_matches('/'))?,
        None => state.config.public_url.trim_end_matches('/').to_string(),
    };
    let google_service_account_json = if payload.clear_google_service_account {
        None
    } else if let Some(raw) = clean_optional(payload.google_service_account_json.as_deref()) {
        crate::services::index_check::validate_google_service_account(&raw)
            .map_err(AppError::BadRequest)?;
        Some(raw)
    } else {
        current.google_service_account_json.clone()
    };
    let google_site_url = match clean_optional(payload.google_site_url.as_deref()) {
        Some(value) if value.starts_with("sc-domain:") => {
            if value.len() <= "sc-domain:".len() + 2 || value.chars().any(char::is_whitespace) {
                return Err(AppError::BadRequest(
                    "Google Search Console 资源格式不正确".to_string(),
                ));
            }
            value
        }
        Some(value) => validate_http_endpoint("Google Search Console 站点地址", &value)?,
        None => format!("{}/", state.config.public_url.trim_end_matches('/')),
    };

    let mut active = current.into_active_model();
    active.auto_submit = Set(payload.auto_submit);
    active.indexnow_enabled = Set(payload.indexnow_enabled);
    active.indexnow_key = Set(indexnow_key);
    active.indexnow_endpoint = Set(indexnow_endpoint);
    active.indexnow_key_location = Set(indexnow_key_location);
    active.baidu_token = Set(baidu_token);
    active.baidu_site = Set(baidu_site);
    active.baidu_endpoint = Set(baidu_endpoint);
    active.bing_api_key = Set(bing_api_key);
    active.bing_site_url = Set(Some(bing_site_url));
    active.google_service_account_json = Set(google_service_account_json);
    active.google_site_url = Set(Some(google_site_url));
    active.timeout_secs = Set(payload.timeout_secs as i32);
    active.updated_at = Set(Some(now()));
    active.updated_by = Set(Some(auth.user.id));
    let updated = active.update(&state.db).await?;
    state.cache.invalidate("index_check:");
    Ok(success(config_view(&state, &updated)))
}

#[derive(Debug, Deserialize)]
pub struct PushLogQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub article_id: Option<i64>,
    pub channel: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SeoPushLogView {
    pub id: i64,
    pub article_id: i64,
    pub article_title: String,
    pub channel: String,
    pub url: String,
    pub status: String,
    pub http_status: Option<i32>,
    pub message: Option<String>,
    pub created_at: Option<String>,
}

pub async fn logs(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<PushLogQuery>,
) -> AppResult<Json<ApiResponse<PageData<SeoPushLogView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 20, 100);
    let mut select = seo_push_logs::Entity::find();
    if let Some(article_id) = query.article_id {
        select = select.filter(seo_push_logs::Column::ArticleId.eq(article_id));
    }
    if let Some(channel) = query
        .channel
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if channel.chars().count() > 30 {
            return Err(AppError::BadRequest("推送通道名称过长".to_string()));
        }
        select = select.filter(seo_push_logs::Column::Channel.eq(channel));
    }
    if let Some(status) = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if !matches!(status, "success" | "failed") {
            return Err(AppError::BadRequest("推送状态筛选不正确".to_string()));
        }
        select = select.filter(seo_push_logs::Column::Status.eq(status));
    }
    let paginator = select
        .order_by(seo_push_logs::Column::Id, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let items = rows
        .into_iter()
        .map(|row| SeoPushLogView {
            id: row.id,
            article_id: row.article_id,
            article_title: row.article_title,
            channel: row.channel,
            url: row.url,
            status: row.status,
            http_status: row.http_status,
            message: row.message,
            created_at: format_datetime(row.created_at),
        })
        .collect();
    Ok(success(PageData::new(items, total, page, size)))
}

#[derive(Debug, Serialize)]
pub struct ManualPushResult {
    pub queued: bool,
    pub channels: Vec<String>,
}

/// Re-submit a published article using the current runtime settings (manual push ignores auto_submit).
pub async fn push_article(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<ManualPushResult>>> {
    let article = article::Entity::find_by_id(id)
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在".to_string()))?;
    if article.status != 1 {
        return Err(AppError::BadRequest(
            "只有已发布文章可以推送到搜索引擎，请先发布文章".to_string(),
        ));
    }
    let settings = load_settings(&state).await?;
    let channels: Vec<String> = active_channels(&settings)
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    if channels.is_empty() {
        return Err(AppError::BadRequest(
            "没有启用任何推送通道，请先在 SEO 推送页面配置并保存通道".to_string(),
        ));
    }
    schedule_article_push(&state, &article, true);
    Ok(success(ManualPushResult {
        queued: true,
        channels,
    }))
}
