use std::time::Duration;

use chrono::Utc;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder,
    QuerySelect, Set,
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    entity::{article, article_index_checks, seo_push_logs, seo_push_settings},
    error::AppResult,
    services::seo_push::{article_public_url, load_settings},
    state::AppState,
    utils::{format_datetime, now},
};

#[derive(Debug, Clone, Serialize)]
pub struct CheckResult {
    pub engine: String,
    pub status: String,
    pub http_status: Option<i32>,
    pub detail: String,
}

fn compact(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(1000)
        .collect()
}

fn error_result(engine: &str, http_status: Option<i32>, detail: String) -> CheckResult {
    CheckResult {
        engine: engine.to_string(),
        status: "error".to_string(),
        http_status,
        detail: compact(&detail),
    }
}

fn timeout(settings: &seo_push_settings::Model) -> Duration {
    Duration::from_secs(settings.timeout_secs.clamp(2, 30) as u64)
}

async fn check_bing(
    state: &AppState,
    settings: &seo_push_settings::Model,
    url: &str,
) -> CheckResult {
    let Some(api_key) = settings
        .bing_api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    else {
        return CheckResult {
            engine: "bing".to_string(),
            status: "unconfigured".to_string(),
            http_status: None,
            detail: "未配置 Bing Webmaster API Key，无法自动查询 Bing 收录状态".to_string(),
        };
    };
    let site_url = settings
        .bing_site_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(state.config.public_url.trim_end_matches('/'));
    let endpoint = state.config.seo_push.bing_api_endpoint.as_str();
    let response = match state
        .http
        .get(endpoint)
        .query(&[("apikey", api_key), ("siteUrl", site_url), ("url", url)])
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(timeout(settings))
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => {
            return error_result(
                "bing",
                None,
                format!("Bing 请求失败: {}", error.without_url()),
            );
        }
    };
    let code = response.status();
    let body = response.text().await.unwrap_or_default();
    if !code.is_success() {
        return error_result(
            "bing",
            Some(code.as_u16() as i32),
            format!("Bing Webmaster API 返回错误: {body}"),
        );
    }
    let parsed: Value = match serde_json::from_str(&body) {
        Ok(value) => value,
        Err(_) => {
            return error_result(
                "bing",
                Some(code.as_u16() as i32),
                format!("Bing 返回非 JSON 响应: {body}"),
            );
        }
    };
    let root = parsed.get("d").unwrap_or(&parsed);
    if let Some(message) = root.get("Message").and_then(Value::as_str) {
        return error_result(
            "bing",
            Some(code.as_u16() as i32),
            format!("Bing API 错误: {message}"),
        );
    }
    let document_size = root
        .get("DocumentSize")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let _http_status = root
        .get("HttpStatus")
        .and_then(Value::as_i64)
        .map(|value| value as i32);
    let last_crawled = root
        .get("LastCrawledDate")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let discovered = root
        .get("DiscoveryDate")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let indexed = document_size > 0 || last_crawled.is_some();
    let detail = if indexed {
        format!(
            "Bing 已有索引/抓取记录（文档大小 {document_size} 字节{}）",
            last_crawled
                .map(|value| format!("，最近抓取 {value}"))
                .unwrap_or_default()
        )
    } else if discovered.is_some() {
        format!(
            "Bing 已发现该 URL（发现时间 {}），但尚未返回已索引的文档记录",
            discovered.unwrap_or_default()
        )
    } else {
        "Bing 未返回该 URL 的索引或抓取记录（可能尚未收录或尚未验证站点）".to_string()
    };
    CheckResult {
        engine: "bing".to_string(),
        status: if indexed { "indexed" } else { "not_indexed" }.to_string(),
        http_status: Some(code.as_u16() as i32),
        detail,
    }
}

#[derive(Serialize)]
struct GoogleClaims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

async fn google_access_token(
    state: &AppState,
    settings: &seo_push_settings::Model,
) -> Result<String, String> {
    if let Some(token) = state.cache.get::<String>("index_check:google_token") {
        return Ok(token);
    }
    let raw = settings
        .google_service_account_json
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "未配置 Google 服务账号 JSON".to_string())?;
    let parsed: Value =
        serde_json::from_str(raw).map_err(|_| "Google 服务账号 JSON 无法解析".to_string())?;
    let client_email = parsed
        .get("client_email")
        .and_then(Value::as_str)
        .ok_or("服务账号 JSON 缺少 client_email")?;
    let private_key = parsed
        .get("private_key")
        .and_then(Value::as_str)
        .ok_or("服务账号 JSON 缺少 private_key")?;
    let fallback_token_uri = parsed
        .get("token_uri")
        .and_then(Value::as_str)
        .filter(|value| value.starts_with("https://"))
        .unwrap_or("https://oauth2.googleapis.com/token");
    let token_uri = state
        .config
        .seo_push
        .google_token_endpoint
        .as_deref()
        .unwrap_or(fallback_token_uri);
    let now = Utc::now().timestamp();
    let claims = GoogleClaims {
        iss: client_email,
        scope: "https://www.googleapis.com/auth/webmasters.readonly",
        aud: token_uri,
        iat: now,
        exp: now + 3600,
    };
    let key = EncodingKey::from_rsa_pem(private_key.as_bytes())
        .map_err(|_| "Google 服务账号 private_key 不是有效的 RSA PEM 私钥".to_string())?;
    let assertion = encode(&Header::new(Algorithm::RS256), &claims, &key)
        .map_err(|error| format!("Google JWT 签名失败: {error}"))?;
    let body = format!(
        "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={assertion}"
    );
    let response = state
        .http
        .post(token_uri)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(body)
        .timeout(timeout(settings))
        .send()
        .await
        .map_err(|error| format!("Google OAuth 请求失败: {}", error.without_url()))?;
    let code = response.status();
    let text = response.text().await.unwrap_or_default();
    if !code.is_success() {
        return Err(compact(&format!(
            "Google OAuth 换取访问令牌失败 HTTP {}: {text}",
            code.as_u16()
        )));
    }
    let value: Value =
        serde_json::from_str(&text).map_err(|_| "Google OAuth 返回非 JSON".to_string())?;
    let token = value
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or("Google OAuth 响应缺少 access_token")?
        .to_string();
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(3600);
    state.cache.set(
        "index_check:google_token".to_string(),
        token.clone(),
        Duration::from_secs(expires_in.saturating_sub(60).max(60)),
    );
    Ok(token)
}

async fn check_google(
    state: &AppState,
    settings: &seo_push_settings::Model,
    url: &str,
) -> CheckResult {
    if settings
        .google_service_account_json
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_none()
    {
        return CheckResult {
            engine: "google".to_string(),
            status: "unconfigured".to_string(),
            http_status: None,
            detail: "未配置 Google Search Console 服务账号 JSON，无法自动查询 Google 收录状态"
                .to_string(),
        };
    }
    let site_url = settings
        .google_site_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("{}/", state.config.public_url.trim_end_matches('/')));
    let token = match google_access_token(state, settings).await {
        Ok(token) => token,
        Err(error) => return error_result("google", None, error),
    };
    let response = match state
        .http
        .post(&state.config.seo_push.google_inspection_endpoint)
        .bearer_auth(&token)
        .json(&json!({ "inspectionUrl": url, "siteUrl": site_url, "languageCode": "zh-CN" }))
        .timeout(timeout(settings))
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => {
            return error_result(
                "google",
                None,
                format!("Google URL Inspection 请求失败: {}", error.without_url()),
            );
        }
    };
    let code = response.status();
    if code.as_u16() == 401 {
        state.cache.invalidate("index_check:google_token");
    }
    let body = response.text().await.unwrap_or_default();
    if !code.is_success() {
        return error_result(
            "google",
            Some(code.as_u16() as i32),
            format!("Google URL Inspection 返回错误: {body}"),
        );
    }
    let parsed: Value = match serde_json::from_str(&body) {
        Ok(value) => value,
        Err(_) => {
            return error_result(
                "google",
                Some(code.as_u16() as i32),
                "Google URL Inspection 返回非 JSON".to_string(),
            );
        }
    };
    let Some(result) = parsed
        .get("inspectionResult")
        .and_then(|value| value.get("indexStatusResult"))
    else {
        return error_result(
            "google",
            Some(code.as_u16() as i32),
            format!("Google 响应缺少 indexStatusResult: {body}"),
        );
    };
    let verdict = result
        .get("verdict")
        .and_then(Value::as_str)
        .unwrap_or("VERDICT_UNSPECIFIED");
    let coverage = result
        .get("coverageState")
        .and_then(Value::as_str)
        .unwrap_or("");
    let robots = result
        .get("robotsTxtState")
        .and_then(Value::as_str)
        .unwrap_or("");
    let indexing = result
        .get("indexingState")
        .and_then(Value::as_str)
        .unwrap_or("");
    let last_crawl = result
        .get("lastCrawlTime")
        .and_then(Value::as_str)
        .unwrap_or("");
    let coverage_lower = coverage.to_lowercase();
    let looks_indexed = coverage_lower.contains("submitted and indexed")
        || coverage_lower.contains("已提交并编入索引")
        || coverage_lower.contains("indexed, not submitted")
        || coverage_lower.contains("已编入索引");
    let status = match verdict {
        "PASS" => "indexed",
        "FAIL" => "not_indexed",
        _ if looks_indexed => "indexed",
        _ => "unknown",
    };
    let mut detail =
        format!("verdict={verdict}; coverage={coverage}; robots={robots}; indexing={indexing}");
    if !last_crawl.is_empty() {
        detail.push_str(&format!("; lastCrawl={last_crawl}"));
    }
    CheckResult {
        engine: "google".to_string(),
        status: status.to_string(),
        http_status: Some(code.as_u16() as i32),
        detail: compact(&detail),
    }
}

async fn check_baidu(state: &AppState, article_id: i64) -> CheckResult {
    let last_push = seo_push_logs::Entity::find()
        .filter(seo_push_logs::Column::ArticleId.eq(article_id))
        .filter(seo_push_logs::Column::Channel.eq("baidu"))
        .order_by_desc(seo_push_logs::Column::Id)
        .one(&state.db)
        .await
        .ok()
        .flatten();
    let push_note = match last_push {
        Some(row) => format!(
            "最近一次百度推送：{}（{}）",
            if row.status == "success" {
                "已接收"
            } else {
                "失败"
            },
            format_datetime(row.created_at).unwrap_or_default()
        ),
        None => "尚无百度推送记录".to_string(),
    };
    CheckResult {
        engine: "baidu".to_string(),
        status: "unsupported".to_string(),
        http_status: None,
        detail: format!(
            "百度未提供公开的 URL 收录状态查询 API，{push_note}。请到百度搜索资源平台「索引量 / 抓取诊断」或手动搜索 site: 域名 核实。"
        ),
    }
}

async fn store_result(state: &AppState, article_id: i64, result: &CheckResult) -> AppResult<()> {
    let existing = article_index_checks::Entity::find()
        .filter(article_index_checks::Column::ArticleId.eq(article_id))
        .filter(article_index_checks::Column::Engine.eq(result.engine.clone()))
        .one(&state.db)
        .await?;
    if let Some(row) = existing {
        let mut active = row.into_active_model();
        active.status = Set(result.status.clone());
        active.http_status = Set(result.http_status);
        active.detail = Set(Some(result.detail.clone()));
        active.checked_at = Set(Some(now()));
        active.update(&state.db).await?;
    } else {
        article_index_checks::ActiveModel {
            id: sea_orm::NotSet,
            article_id: Set(article_id),
            engine: Set(result.engine.clone()),
            status: Set(result.status.clone()),
            http_status: Set(result.http_status),
            detail: Set(Some(result.detail.clone())),
            checked_at: Set(Some(now())),
        }
        .insert(&state.db)
        .await?;
    }
    Ok(())
}

/// Query Google Search Console + Bing Webmaster Tools + Baidu guidance concurrently and store the
/// latest status for each engine. External failures are captured as `error` results rather than
/// failing the whole request.
pub async fn check_article(
    state: &AppState,
    article: &article::Model,
) -> AppResult<Vec<CheckResult>> {
    let settings = load_settings(state).await?;
    let url = article_public_url(state, article);
    let (google, bing, baidu) = tokio::join!(
        check_google(state, &settings, &url),
        check_bing(state, &settings, &url),
        check_baidu(state, article.id),
    );
    let results = vec![google, bing, baidu];
    for result in &results {
        store_result(state, article.id, result).await?;
    }
    Ok(results)
}

/// Re-checks published articles whose last snapshot is older than `stale_hours`.
/// Rows that were never checked are always eligible. Returns the number of inspected articles.
pub async fn batch_check_published(
    state: &AppState,
    stale_hours: i64,
    limit: usize,
) -> AppResult<usize> {
    let settings = load_settings(state).await?;
    let google_ready = settings
        .google_service_account_json
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    let bing_ready = settings
        .bing_api_key
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    if !google_ready && !bing_ready {
        return Ok(0);
    }
    let cutoff = now() - chrono::Duration::hours(stale_hours.max(0));
    let recent_ids: Vec<i64> = article_index_checks::Entity::find()
        .filter(article_index_checks::Column::CheckedAt.gte(cutoff))
        .select_only()
        .column(article_index_checks::Column::ArticleId)
        .group_by(article_index_checks::Column::ArticleId)
        .into_tuple::<i64>()
        .all(&state.db)
        .await?;
    let mut query = article::Entity::find()
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .order_by_asc(article::Column::PublishTime)
        .order_by_asc(article::Column::Id)
        .limit(limit.clamp(1, 100) as u64);
    if !recent_ids.is_empty() {
        query = query.filter(article::Column::Id.is_not_in(recent_ids));
    }
    let rows = query.all(&state.db).await?;
    let mut checked = 0;
    for row in rows {
        if check_article(state, &row).await.is_ok() {
            checked += 1;
        }
    }
    Ok(checked)
}

/// Validate a service-account JSON payload before persisting it in runtime settings.
pub fn validate_google_service_account(raw: &str) -> Result<(), String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|_| "Google 服务账号不是合法的 JSON".to_string())?;
    if parsed.get("type").and_then(Value::as_str) != Some("service_account") {
        return Err("Google 服务账号 JSON 的 type 必须为 service_account".to_string());
    }
    if parsed.get("client_email").and_then(Value::as_str).is_none() {
        return Err("Google 服务账号 JSON 缺少 client_email".to_string());
    }
    let private_key = parsed
        .get("private_key")
        .and_then(Value::as_str)
        .ok_or_else(|| "Google 服务账号 JSON 缺少 private_key".to_string())?;
    EncodingKey::from_rsa_pem(private_key.as_bytes())
        .map_err(|_| "Google 服务账号 private_key 不是有效的 RSA PEM 私钥".to_string())?;
    Ok(())
}
