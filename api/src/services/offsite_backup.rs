use std::time::Duration;

use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Serialize;

use crate::{
    controller::{backup_controller::build_backup, settings_controller::upsert_setting},
    entity::k_v,
    error::{AppError, AppResult},
    state::AppState,
};

const LAST_BACKUP_KEY: &str = "offsite_backup_last_at";

#[derive(Debug, Serialize)]
pub struct OffsiteResult {
    pub url: String,
    pub bytes: usize,
    pub exported_at: String,
}

fn remote_url(base: &str, filename: &str) -> String {
    if base.contains("{filename}") {
        base.replace("{filename}", filename)
    } else {
        format!("{}/{}", base.trim_end_matches('/'), filename)
    }
}

fn redacted_url_for_log(value: &str) -> String {
    match reqwest::Url::parse(value) {
        Ok(mut parsed) => {
            parsed.set_query(None);
            parsed.set_fragment(None);
            parsed.to_string()
        }
        Err(_) => "<invalid backup URL>".to_string(),
    }
}

/// Exports the same versioned JSON as the admin backup endpoint and uploads it with HTTP PUT.
/// Works with WebDAV, object-storage gateways, presigned URLs (use `{filename}` when needed) and S3 bridges.
pub async fn run_backup(state: &AppState) -> AppResult<OffsiteResult> {
    let base = state.config.backup_remote_url.as_deref().ok_or_else(|| {
        AppError::BadRequest("未配置 BACKUP_REMOTE_URL，无法执行异地备份".to_string())
    })?;
    let payload = build_backup(state).await?;
    let exported_at = payload
        .exported_at
        .clone()
        .unwrap_or_else(|| crate::utils::now().format("%Y-%m-%dT%H:%M:%SZ").to_string());
    let compact: String = exported_at
        .chars()
        .filter(|value| value.is_ascii_alphanumeric())
        .collect();
    let filename = format!("hhzx-blog-backup-{compact}.json");
    let url = remote_url(base, &filename);
    let body = serde_json::to_vec(&payload)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("序列化备份失败: {error}")))?;
    let bytes = body.len();
    let mut request = state
        .http
        .put(&url)
        .timeout(Duration::from_secs(60))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body);
    if let Some(token) = state.config.backup_remote_token.as_deref() {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.map_err(|error| {
        AppError::Internal(anyhow::anyhow!("上传异地备份失败: {}", error.without_url()))
    })?;
    if !response.status().is_success() {
        return Err(AppError::Internal(anyhow::anyhow!(
            "远程备份服务返回 HTTP {}",
            response.status().as_u16()
        )));
    }
    upsert_setting(&state.db, LAST_BACKUP_KEY, &exported_at).await?;
    tracing::info!(url = %redacted_url_for_log(&url), bytes, "异地自动备份上传成功");
    Ok(OffsiteResult {
        url,
        bytes,
        exported_at,
    })
}

/// Called by the background maintenance loop; only uploads when the configured interval has elapsed.
pub async fn run_if_due(state: &AppState) -> AppResult<Option<OffsiteResult>> {
    if state.config.backup_remote_url.is_none() || state.config.backup_interval_hours == 0 {
        return Ok(None);
    }
    let last = k_v::Entity::find()
        .filter(k_v::Column::Key.eq(LAST_BACKUP_KEY))
        .one(&state.db)
        .await?
        .and_then(|row| row.value)
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(&value).ok());
    if let Some(last) = last {
        let seconds = chrono::Utc::now()
            .signed_duration_since(last.with_timezone(&chrono::Utc))
            .num_seconds();
        if seconds >= 0
            && (seconds as u64) < state.config.backup_interval_hours.saturating_mul(3600)
        {
            return Ok(None);
        }
    }
    run_backup(state).await.map(Some)
}
