use std::time::Duration;

use sea_orm::{ActiveModelTrait, EntityTrait, Set};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    entity::{article, seo_push_logs, seo_push_settings},
    error::AppResult,
    state::AppState,
    utils::now,
};

/// Result of one channel submission attempt, also persisted in `seo_push_logs`.
#[derive(Debug, Clone, Serialize)]
pub struct ChannelResult {
    pub channel: String,
    pub url: String,
    pub status: String,
    pub http_status: Option<i32>,
    pub message: String,
}

fn public_host(public_url: &str) -> String {
    public_url
        .split("://")
        .nth(1)
        .unwrap_or(public_url)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string()
}

pub fn article_public_url(state: &AppState, article: &article::Model) -> String {
    let slug = article
        .slug
        .as_deref()
        .filter(|slug| !slug.trim().is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| article.id.to_string());
    format!(
        "{}/article/{}",
        state.config.public_url.trim_end_matches('/'),
        slug
    )
}

fn compact_message(value: &str) -> String {
    let compact = value.split_whitespace().collect::<Vec<_>>().join(" ");
    compact.chars().take(1000).collect()
}

/// Load the single runtime settings row. The first access lazily seeds it from the
/// environment/bootstrap config so existing deployments keep their env values once.
pub async fn load_settings(state: &AppState) -> AppResult<seo_push_settings::Model> {
    if let Some(row) = seo_push_settings::Entity::find_by_id(1)
        .one(&state.db)
        .await?
    {
        return Ok(row);
    }
    let defaults = &state.config.seo_push;
    let inserted = seo_push_settings::ActiveModel {
        id: Set(1),
        auto_submit: Set(defaults.auto_submit),
        indexnow_enabled: Set(defaults.indexnow_enabled),
        indexnow_key: Set(defaults.indexnow_key.clone()),
        indexnow_endpoint: Set(defaults.indexnow_endpoint.clone()),
        indexnow_key_location: Set(defaults.indexnow_key_location.clone()),
        baidu_token: Set(defaults.baidu_token.clone()),
        baidu_site: Set(defaults.baidu_site.clone()),
        baidu_endpoint: Set(defaults.baidu_endpoint.clone()),
        bing_api_key: Set(defaults.bing_api_key.clone()),
        bing_site_url: Set(defaults.bing_site_url.clone()),
        google_service_account_json: Set(defaults.google_service_account_json.clone()),
        google_site_url: Set(defaults.google_site_url.clone()),
        timeout_secs: Set(defaults.timeout_secs.min(30) as i32),
        updated_at: Set(Some(now())),
        updated_by: Set(None),
    }
    .insert(&state.db)
    .await;
    match inserted {
        Ok(row) => Ok(row),
        Err(_) => seo_push_settings::Entity::find_by_id(1)
            .one(&state.db)
            .await?
            .ok_or_else(|| {
                crate::error::AppError::Internal(anyhow::anyhow!("无法初始化 SEO 推送配置"))
            }),
    }
}

pub fn active_channels(settings: &seo_push_settings::Model) -> Vec<&'static str> {
    let mut channels = Vec::new();
    if settings.indexnow_enabled {
        channels.push("indexnow");
    }
    if settings
        .baidu_token
        .as_deref()
        .is_some_and(|token| !token.trim().is_empty())
    {
        channels.push("baidu");
    }
    channels
}

async fn push_indexnow(
    state: &AppState,
    settings: &seo_push_settings::Model,
    url: &str,
) -> ChannelResult {
    let timeout = Duration::from_secs(settings.timeout_secs.clamp(2, 30) as u64);
    let payload = json!({
        "host": public_host(&state.config.public_url),
        "key": settings.indexnow_key,
        "keyLocation": settings.indexnow_key_location,
        "urlList": [url],
    });
    match state
        .http
        .post(&settings.indexnow_endpoint)
        .timeout(timeout)
        .json(&payload)
        .send()
        .await
    {
        Ok(response) => {
            let code = response.status();
            let body = response.text().await.unwrap_or_default();
            let ok = code.as_u16() == 200 || code.as_u16() == 202;
            ChannelResult {
                channel: "indexnow".to_string(),
                url: url.to_string(),
                status: if ok { "success" } else { "failed" }.to_string(),
                http_status: Some(code.as_u16() as i32),
                message: if body.trim().is_empty() {
                    if ok {
                        "IndexNow 已接收".to_string()
                    } else {
                        format!("IndexNow HTTP {}", code.as_u16())
                    }
                } else {
                    compact_message(&body)
                },
            }
        }
        Err(error) => ChannelResult {
            channel: "indexnow".to_string(),
            url: url.to_string(),
            status: "failed".to_string(),
            http_status: None,
            message: compact_message(&format!("IndexNow 请求失败: {}", error.without_url())),
        },
    }
}

async fn push_baidu(
    state: &AppState,
    settings: &seo_push_settings::Model,
    url: &str,
) -> ChannelResult {
    let Some(token) = settings
        .baidu_token
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty())
    else {
        return ChannelResult {
            channel: "baidu".to_string(),
            url: url.to_string(),
            status: "failed".to_string(),
            http_status: None,
            message: "未配置百度推送 Token".to_string(),
        };
    };
    let separator = if settings.baidu_endpoint.contains('?') {
        '&'
    } else {
        '?'
    };
    // Baidu expects the `site` parameter raw (not URL-encoded), e.g. https://example.com.
    let endpoint = format!(
        "{}{separator}site={}&token={}",
        settings.baidu_endpoint, settings.baidu_site, token
    );
    let timeout = Duration::from_secs(settings.timeout_secs.clamp(2, 30) as u64);
    match state
        .http
        .post(&endpoint)
        .timeout(timeout)
        .header(reqwest::header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(format!("{url}\n"))
        .send()
        .await
    {
        Ok(response) => {
            let code = response.status();
            let body = response.text().await.unwrap_or_default();
            let parsed: Option<Value> = serde_json::from_str(&body).ok();
            let success = parsed
                .as_ref()
                .and_then(|value| value.get("success"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let ok = code.is_success() && success > 0;
            let message = if ok {
                let remain = parsed
                    .as_ref()
                    .and_then(|value| value.get("remain"))
                    .map(|value| format!("，今日剩余额度 {value}"))
                    .unwrap_or_default();
                format!("百度已接收 {success} 条{remain}")
            } else if let Some(parsed) = parsed.as_ref() {
                let error = parsed
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("百度推送被拒绝");
                let code_value = parsed
                    .get("error")
                    .and_then(Value::as_i64)
                    .map(|value| format!("（错误码 {value}）"))
                    .unwrap_or_default();
                format!("{error}{code_value}")
            } else if body.trim().is_empty() {
                format!("百度推送 HTTP {}", code.as_u16())
            } else {
                compact_message(&body)
            };
            ChannelResult {
                channel: "baidu".to_string(),
                url: url.to_string(),
                status: if ok { "success" } else { "failed" }.to_string(),
                http_status: Some(code.as_u16() as i32),
                message,
            }
        }
        Err(error) => ChannelResult {
            channel: "baidu".to_string(),
            url: url.to_string(),
            status: "failed".to_string(),
            http_status: None,
            message: compact_message(&format!("百度推送请求失败: {}", error.without_url())),
        },
    }
}

async fn write_log(state: &AppState, article: &article::Model, result: &ChannelResult) {
    let title: String = article.title.chars().take(200).collect();
    let message: String = result.message.chars().take(2000).collect();
    if let Err(error) = (seo_push_logs::ActiveModel {
        id: sea_orm::NotSet,
        article_id: Set(article.id),
        article_title: Set(title),
        channel: Set(result.channel.clone()),
        url: Set(result.url.clone()),
        status: Set(result.status.clone()),
        http_status: Set(result.http_status),
        message: Set(Some(message)),
        created_at: Set(Some(now())),
    })
    .insert(&state.db)
    .await
    {
        tracing::warn!(error = ?error, "failed to persist SEO push log");
    }
}

async fn submit_with_settings(
    state: &AppState,
    article: &article::Model,
    settings: &seo_push_settings::Model,
) -> AppResult<Vec<ChannelResult>> {
    let url = article_public_url(state, article);
    let mut results = Vec::new();
    if settings.indexnow_enabled {
        results.push(push_indexnow(state, settings, &url).await);
    }
    if settings
        .baidu_token
        .as_deref()
        .is_some_and(|token| !token.trim().is_empty())
    {
        results.push(push_baidu(state, settings, &url).await);
    }
    for result in &results {
        write_log(state, article, result).await;
    }
    Ok(results)
}

/// Submit one published article using the current database-backed runtime settings.
pub async fn submit_article(
    state: &AppState,
    article: &article::Model,
) -> AppResult<Vec<ChannelResult>> {
    if article.status != 1 || article.deleted_at.is_some() {
        return Ok(Vec::new());
    }
    let settings = load_settings(state).await?;
    submit_with_settings(state, article, &settings).await
}

/// Spawn an asynchronous submission so publishing never waits on third-party search engines.
/// Runtime settings are loaded inside the task, so admin changes take effect without restart.
pub fn schedule_article_push(state: &AppState, article: &article::Model, force: bool) {
    if article.status != 1 || article.deleted_at.is_some() {
        return;
    }
    let state = state.clone();
    let article = article.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let settings = match load_settings(&state).await {
            Ok(settings) => settings,
            Err(error) => {
                tracing::warn!(error = ?error, article_id = article.id, "failed to load runtime SEO push settings");
                return;
            }
        };
        if !force && (!settings.auto_submit || active_channels(&settings).is_empty()) {
            return;
        }
        match submit_with_settings(&state, &article, &settings).await {
            Ok(results) if !results.is_empty() => {
                let summary = results
                    .iter()
                    .map(|result| format!("{}={}", result.channel, result.status))
                    .collect::<Vec<_>>()
                    .join(", ");
                tracing::info!(article_id = article.id, %summary, "SEO push completed");
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = ?error, article_id = article.id, "SEO push task failed")
            }
        }
    });
}
