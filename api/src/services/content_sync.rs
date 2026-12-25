use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    controller::{seo_controller::render_markdown_safe, settings_controller::read_settings},
    entity::{article, article_tags, category, sync_logs, sync_targets, tags, user},
    error::{AppError, AppResult},
    services::jobs,
    state::AppState,
    utils::{format_datetime, now, text::markdown_excerpt},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TargetConfig {
    #[serde(default)]
    pub app_id: Option<String>,
    #[serde(default)]
    pub app_secret: Option<String>,
    #[serde(default)]
    pub default_thumb_media_id: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub api_base: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub secret: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct SyncOutcome {
    pub http_status: Option<i32>,
    pub remote_id: Option<String>,
    pub remote_url: Option<String>,
    pub detail: String,
}

#[derive(Debug)]
pub struct SyncError {
    pub http_status: Option<i32>,
    pub message: String,
}

impl SyncError {
    fn new(status: Option<i32>, message: impl Into<String>) -> Self {
        Self {
            http_status: status,
            message: message.into().chars().take(2000).collect(),
        }
    }
}

pub fn parse_config(target: &sync_targets::Model) -> TargetConfig {
    serde_json::from_str(&target.config).unwrap_or_default()
}

pub fn validate_config(platform: &str, config: &TargetConfig) -> Result<(), String> {
    match platform {
        "wechat_mp" => {
            if config.app_id.as_deref().unwrap_or("").trim().is_empty() {
                return Err("微信公众号需要填写 AppID".to_string());
            }
            if config.app_secret.as_deref().unwrap_or("").trim().is_empty() {
                return Err("微信公众号需要填写 AppSecret".to_string());
            }
            if let Some(base) = config.api_base.as_deref().filter(|v| !v.trim().is_empty()) {
                validate_http_url(base)?;
            }
        }
        "webhook" => {
            let url = config.url.as_deref().unwrap_or("").trim();
            if url.is_empty() {
                return Err("Webhook 需要填写接收地址".to_string());
            }
            validate_http_url(url)?;
        }
        _ => return Err("不支持的同步平台".to_string()),
    }
    Ok(())
}

fn validate_http_url(value: &str) -> Result<(), String> {
    if value.starts_with("http://") || value.starts_with("https://") {
        Ok(())
    } else {
        Err("地址必须以 http:// 或 https:// 开头".to_string())
    }
}

pub fn secret_configured(value: Option<&str>) -> bool {
    value.is_some_and(|item| !item.trim().is_empty())
}

fn parse_wechat_response(status: u16, value: &Value, action: &str) -> Result<Value, SyncError> {
    let errcode = value.get("errcode").and_then(Value::as_i64).unwrap_or(0);
    if errcode != 0 {
        let message = value
            .get("errmsg")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(SyncError::new(
            Some(status as i32),
            format!("微信公众号{action}失败（errcode {errcode}）：{message}"),
        ));
    }
    if !(200..300).contains(&status) {
        return Err(SyncError::new(
            Some(status as i32),
            format!("微信公众号{action}失败：HTTP {status}"),
        ));
    }
    Ok(value.clone())
}

async fn wechat_access_token(state: &AppState, config: &TargetConfig) -> Result<String, SyncError> {
    let app_id = config.app_id.as_deref().unwrap_or("").trim();
    let app_secret = config.app_secret.as_deref().unwrap_or("").trim();
    let base = config
        .api_base
        .as_deref()
        .unwrap_or("https://api.weixin.qq.com")
        .trim_end_matches('/');
    // A cached token is only valid for the exact credential + endpoint tuple that issued it.
    // Including a fingerprint of both prevents a token from being reused after a secret change or
    // sent to a different `api_base`.
    let cache_key = format!(
        "sync:wechat_token:{}",
        crate::services::analytics::hash_token(&format!("{app_id}\n{base}\n{app_secret}"))
    );
    if let Some(token) = state.cache.get::<String>(&cache_key) {
        return Ok(token);
    }
    let response = state
        .http
        .get(format!("{base}/cgi-bin/token"))
        .query(&[
            ("grant_type", "client_credential"),
            ("appid", app_id),
            ("secret", app_secret),
        ])
        .send()
        .await
        .map_err(|error| {
            SyncError::new(
                None,
                format!("请求微信 access_token 失败：{}", error.without_url()),
            )
        })?;
    let status = response.status().as_u16();
    let value: Value = response.json().await.map_err(|error| {
        SyncError::new(
            Some(status as i32),
            format!("微信返回非 JSON：{}", error.without_url()),
        )
    })?;
    let parsed = parse_wechat_response(status, &value, "获取 access_token")?;
    let token = parsed
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| SyncError::new(Some(status as i32), "微信响应缺少 access_token"))?
        .to_string();
    let expires_in = parsed
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(7200);
    state.cache.set(
        cache_key,
        token.clone(),
        Duration::from_secs(expires_in.saturating_sub(300).max(60)),
    );
    Ok(token)
}

fn forbidden_cover_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || octets[0] == 0
                // Carrier-grade NAT (100.64.0.0/10) and benchmarking networks (198.18.0.0/15).
                || (octets[0] == 100 && (64..=127).contains(&octets[1]))
                || (octets[0] == 198 && (18..=19).contains(&octets[1]))
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return forbidden_cover_ip(IpAddr::V4(mapped));
            }
            let segments = v6.segments();
            let first = segments[0];
            let global_unicast = (first & 0xe000) == 0x2000;
            // Restrict to globally routable unicast. This also excludes loopback, ULA, link-local,
            // multicast, NAT64 (64:ff9b::/96, which can embed private IPv4 addresses) and other
            // special-purpose prefixes. 6to4 (2002::/16) can embed an arbitrary IPv4 address, so it
            // is rejected along with Teredo/ORCHID/documentation blocks.
            !global_unicast
                || first == 0x2002
                || (first == 0x2001
                    && (segments[1] == 0x0000
                        || segments[1] == 0x0002
                        || segments[1] == 0x0db8
                        || (segments[1] & 0xfff0) == 0x0010))
        }
    }
}

fn host_override_name(host: &str) -> String {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

/// Download a public remote cover with a pinned DNS result, no redirects and a streaming 10 MiB cap.
/// Local `/uploads/` covers never reach this function.
async fn download_public_cover(
    state: &AppState,
    cover: &str,
) -> Result<(Vec<u8>, String), SyncError> {
    const MAX_COVER_BYTES: usize = 10 * 1024 * 1024;
    let url =
        reqwest::Url::parse(cover).map_err(|_| SyncError::new(None, "文章封面 URL 格式不正确"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(SyncError::new(None, "文章封面只支持 http(s) 地址"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(SyncError::new(None, "文章封面 URL 不能包含登录凭据"));
    }
    let raw_host = url
        .host_str()
        .ok_or_else(|| SyncError::new(None, "文章封面 URL 缺少主机名"))?;
    let host = host_override_name(raw_host);
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
    {
        return Err(SyncError::new(
            None,
            "文章封面地址指向本机或内网主机，已拒绝下载",
        ));
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| SyncError::new(None, "文章封面 URL 缺少端口"))?;
    let resolved: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|_| SyncError::new(None, "文章封面域名解析失败"))?
        .collect();
    if resolved.is_empty()
        || resolved
            .iter()
            .any(|address| forbidden_cover_ip(address.ip()))
    {
        return Err(SyncError::new(
            None,
            "文章封面解析到本机、内网或保留地址，已拒绝下载",
        ));
    }
    let timeout_secs = state.config.seo_push.timeout_secs.clamp(2, 30);
    let timeout = Duration::from_secs(timeout_secs);
    let client = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(timeout_secs.min(5)))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("HhzxBlog-CoverFetch/", env!("CARGO_PKG_VERSION")))
        // Pin the already validated addresses so a second DNS answer cannot redirect the request
        // into loopback or a private network (DNS rebinding).
        .resolve_to_addrs(&host, &resolved)
        .build()
        .map_err(|error| {
            SyncError::new(
                None,
                format!("初始化封面下载客户端失败：{}", error.without_url()),
            )
        })?;
    let mut response = client.get(url).send().await.map_err(|error| {
        SyncError::new(None, format!("下载文章封面失败：{}", error.without_url()))
    })?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(SyncError::new(
            Some(status as i32),
            format!("下载封面失败：HTTP {status}（不允许重定向或非成功响应）"),
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_COVER_BYTES as u64)
    {
        return Err(SyncError::new(Some(status as i32), "封面超过 10MB 限制"));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let filename = match content_type.as_str() {
        "image/png" => "cover.png",
        "image/gif" => "cover.gif",
        "image/webp" => "cover.webp",
        "image/jpeg" | "image/jpg" => "cover.jpg",
        _ => {
            return Err(SyncError::new(
                Some(status as i32),
                "封面响应不是受支持的 JPEG、PNG、GIF 或 WebP 图片",
            ));
        }
    };
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        SyncError::new(
            Some(status as i32),
            format!("读取封面响应失败：{}", error.without_url()),
        )
    })? {
        if bytes.len().saturating_add(chunk.len()) > MAX_COVER_BYTES {
            return Err(SyncError::new(Some(status as i32), "封面超过 10MB 限制"));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err(SyncError::new(Some(status as i32), "封面响应为空"));
    }
    Ok((bytes, filename.to_string()))
}

async fn load_cover_bytes(
    state: &AppState,
    cover: &str,
) -> Result<(Vec<u8>, String, String), SyncError> {
    if let Some(name) = cover.strip_prefix("/uploads/") {
        if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
            return Err(SyncError::new(None, "文章封面路径不合法"));
        }
        let path = state.config.upload_dir.join(name);
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|error| SyncError::new(None, format!("读取封面文件失败：{error}")))?;
        let mime = match path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
        {
            "png" => "image/png",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => "image/jpeg",
        };
        return Ok((bytes, name.to_string(), mime.to_string()));
    }
    if cover.starts_with("http://") || cover.starts_with("https://") {
        let (bytes, filename) = download_public_cover(state, cover).await?;
        let mime = match filename.rsplit_once('.').map(|(_, extension)| extension) {
            Some("png") => "image/png",
            Some("gif") => "image/gif",
            Some("webp") => "image/webp",
            _ => "image/jpeg",
        };
        return Ok((bytes, filename, mime.to_string()));
    }
    Err(SyncError::new(
        None,
        "文章封面必须是 /uploads/ 本地文件或公网 http(s) 地址",
    ))
}

async fn wechat_upload_cover(
    state: &AppState,
    config: &TargetConfig,
    token: &str,
    cover: Option<&str>,
) -> Result<String, SyncError> {
    let cover = cover.unwrap_or("").trim();
    if cover.is_empty() {
        if let Some(default_thumb) = config
            .default_thumb_media_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return Ok(default_thumb.to_string());
        }
        return Err(SyncError::new(
            None,
            "文章缺少封面，且同步目标未配置默认 thumb_media_id",
        ));
    }
    let (bytes, filename, mime) = load_cover_bytes(state, cover).await?;
    let base = config
        .api_base
        .as_deref()
        .unwrap_or("https://api.weixin.qq.com")
        .trim_end_matches('/');
    let part = reqwest::multipart::Part::bytes(bytes)
        .file_name(filename)
        .mime_str(&mime)
        .map_err(|error| SyncError::new(None, format!("封面 MIME 类型无效：{error}")))?;
    let form = reqwest::multipart::Form::new().part("media", part);
    let response = state
        .http
        .post(format!("{base}/cgi-bin/material/add_material"))
        .query(&[("access_token", token), ("type", "image")])
        .multipart(form)
        .send()
        .await
        .map_err(|error| {
            SyncError::new(
                None,
                format!("上传微信永久封面素材失败：{}", error.without_url()),
            )
        })?;
    let status = response.status().as_u16();
    let value: Value = response.json().await.map_err(|error| {
        SyncError::new(
            Some(status as i32),
            format!("微信素材接口返回非 JSON：{}", error.without_url()),
        )
    })?;
    let parsed = parse_wechat_response(status, &value, "上传封面素材")?;
    parsed
        .get("media_id")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| SyncError::new(Some(status as i32), "微信素材响应缺少 media_id"))
}

async fn article_author_name(state: &AppState, article_row: &article::Model) -> String {
    if let Some(user_id) = article_row.user_id
        && let Ok(Some(author)) = user::Entity::find_by_id(user_id).one(&state.db).await
    {
        return author
            .nickname
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(author.username);
    }
    String::new()
}

async fn wechat_deliver(
    state: &AppState,
    article_row: &article::Model,
    target: &sync_targets::Model,
    config: &TargetConfig,
) -> Result<SyncOutcome, SyncError> {
    let token = wechat_access_token(state, config).await?;
    let base = config
        .api_base
        .as_deref()
        .unwrap_or("https://api.weixin.qq.com")
        .trim_end_matches('/');
    let thumb_media_id =
        wechat_upload_cover(state, config, &token, article_row.cover.as_deref()).await?;
    let public_base = state.config.public_url.trim_end_matches('/');
    let mut html = render_markdown_safe(article_row.markdown.as_deref().unwrap_or(""));
    // 公众号草稿只接受可公网访问的图片地址；把站内相对上传地址改写为绝对地址。
    html = html.replace("src=\"/uploads/", &format!("src=\"{public_base}/uploads/"));
    html = html.replace("src='/uploads/", &format!("src='{public_base}/uploads/"));
    let slug = article_row
        .slug
        .clone()
        .unwrap_or_else(|| article_row.id.to_string());
    let public_url = format!("{public_base}/article/{slug}");
    let author = match config
        .author
        .clone()
        .filter(|value| !value.trim().is_empty())
    {
        Some(value) => value,
        None => article_author_name(state, article_row).await,
    };
    let digest = article_row
        .seo_description
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| markdown_excerpt(article_row.markdown.as_deref().unwrap_or(""), 120));
    let article_payload = json!({
        "title": article_row.title.clone(),
        "author": author,
        "digest": digest,
        "content": html,
        "content_source_url": public_url,
        "thumb_media_id": thumb_media_id,
        "need_open_comment": 0,
        "only_fans_can_comment": 0
    });
    // 若同一目标之前已成功创建过草稿，优先更新该草稿，避免每次保存产生重复草稿。
    let previous = sync_logs::Entity::find()
        .filter(sync_logs::Column::ArticleId.eq(article_row.id))
        .filter(sync_logs::Column::TargetId.eq(target.id))
        .filter(sync_logs::Column::Status.eq("success"))
        .order_by_desc(sync_logs::Column::Id)
        .one(&state.db)
        .await
        .ok()
        .flatten()
        .and_then(|log| log.remote_id);
    let (endpoint, request_body, action) =
        if let Some(media_id) = previous.clone().filter(|id| !id.is_empty()) {
            (
                format!("{base}/cgi-bin/draft/update"),
                json!({ "media_id": media_id, "index": 0, "articles": article_payload }),
                "更新草稿",
            )
        } else {
            (
                format!("{base}/cgi-bin/draft/add"),
                json!({ "articles": [article_payload] }),
                "创建草稿",
            )
        };
    let response = state
        .http
        .post(&endpoint)
        .query(&[("access_token", token.as_str())])
        .json(&request_body)
        .send()
        .await
        .map_err(|error| {
            SyncError::new(
                None,
                format!("微信公众号{action}失败：{}", error.without_url()),
            )
        })?;
    let status = response.status().as_u16();
    let value: Value = response.json().await.map_err(|error| {
        SyncError::new(
            Some(status as i32),
            format!("微信草稿接口返回非 JSON：{}", error.without_url()),
        )
    })?;
    let parsed = parse_wechat_response(status, &value, action)?;
    let remote_id = previous
        .filter(|_| endpoint.ends_with("/draft/update"))
        .or_else(|| {
            parsed
                .get("media_id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .ok_or_else(|| SyncError::new(Some(status as i32), "微信公众号草稿响应缺少 media_id"))?;
    Ok(SyncOutcome {
        http_status: Some(status as i32),
        remote_id: Some(remote_id),
        remote_url: None,
        detail: format!("已同步到公众号草稿箱（{action}成功），请登录公众号后台检查并手动发表"),
    })
}

fn hmac_sha256_hex(secret: &[u8], data: &[u8]) -> String {
    let mut key = [0u8; 64];
    if secret.len() > 64 {
        let hashed = Sha256::digest(secret);
        key[..32].copy_from_slice(&hashed);
    } else {
        key[..secret.len()].copy_from_slice(secret);
    }
    let mut inner_pad = [0x36u8; 64];
    let mut outer_pad = [0x5cu8; 64];
    for index in 0..64 {
        inner_pad[index] ^= key[index];
        outer_pad[index] ^= key[index];
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(data);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner_hash);
    outer
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn webhook_post(
    state: &AppState,
    config: &TargetConfig,
    event: &str,
    payload: &Value,
) -> Result<SyncOutcome, SyncError> {
    let url = config.url.as_deref().unwrap_or("").trim();
    let body = serde_json::to_vec(payload)
        .map_err(|error| SyncError::new(None, format!("序列化 Webhook 负载失败：{error}")))?;
    let timeout = Duration::from_secs(config.timeout_secs.unwrap_or(10).clamp(2, 30));
    let mut request = state
        .http
        .post(url)
        .timeout(timeout)
        .header(reqwest::header::USER_AGENT, "HhzxBlog-ContentSync/0.3")
        .header("x-hhzx-event", event)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.clone());
    if let Some(token) = config
        .token
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        request = request.bearer_auth(token);
    }
    if let Some(secret) = config
        .secret
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        request = request.header(
            "x-hhzx-signature",
            format!("sha256={}", hmac_sha256_hex(secret.as_bytes(), &body)),
        );
    }
    let response = request.send().await.map_err(|error| {
        SyncError::new(None, format!("Webhook 请求失败：{}", error.without_url()))
    })?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(SyncError::new(
            Some(status as i32),
            format!(
                "Webhook 返回 HTTP {status}：{}",
                text.chars().take(500).collect::<String>()
            ),
        ));
    }
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let remote_id = parsed.get("id").map(|value| {
        value
            .as_str()
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| value.to_string())
    });
    let remote_url = parsed
        .get("url")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    Ok(SyncOutcome {
        http_status: Some(status as i32),
        remote_id,
        remote_url,
        detail: format!("Webhook 已接收（HTTP {status}）"),
    })
}

async fn article_webhook_payload(
    state: &AppState,
    article_row: &article::Model,
    event: &str,
) -> AppResult<Value> {
    let settings = read_settings(&state.db).await?;
    let public_base = state.config.public_url.trim_end_matches('/');
    let slug = article_row
        .slug
        .clone()
        .unwrap_or_else(|| article_row.id.to_string());
    let link_rows = article_tags::Entity::find()
        .filter(article_tags::Column::ArticleId.eq(article_row.id))
        .all(&state.db)
        .await?;
    let tag_ids: Vec<i64> = link_rows.into_iter().map(|row| row.tag_id).collect();
    let tag_names: Vec<String> = if tag_ids.is_empty() {
        Vec::new()
    } else {
        tags::Entity::find()
            .filter(tags::Column::Id.is_in(tag_ids))
            .all(&state.db)
            .await?
            .into_iter()
            .map(|row| row.tag_name)
            .collect()
    };
    let category_name = if let Some(category_id) = article_row.category_id {
        category::Entity::find_by_id(category_id)
            .one(&state.db)
            .await?
            .map(|row| row.category_name)
    } else {
        None
    };
    let author = article_author_name(state, article_row).await;
    let mut html = render_markdown_safe(article_row.markdown.as_deref().unwrap_or(""));
    html = html.replace("src=\"/uploads/", &format!("src=\"{public_base}/uploads/"));
    Ok(json!({
        "event": event,
        "site": { "name": settings.site_name, "url": format!("{public_base}/") },
        "article": {
            "id": article_row.id,
            "title": article_row.title.clone(),
            "slug": slug,
            "url": format!("{public_base}/article/{slug}"),
            "summary": article_row.seo_description.clone().unwrap_or_else(|| markdown_excerpt(article_row.markdown.as_deref().unwrap_or(""), 200)),
            "markdown": article_row.markdown.clone().unwrap_or_default(),
            "html": html,
            "cover": article_row.cover.clone(),
            "category": category_name,
            "tags": tag_names,
            "author": author,
            "publish_time": format_datetime(article_row.publish_time),
            "update_time": format_datetime(article_row.update_time),
        }
    }))
}

async fn deliver_to_target(
    state: &AppState,
    article_row: &article::Model,
    target: &sync_targets::Model,
) -> Result<SyncOutcome, SyncError> {
    let config = parse_config(target);
    match target.platform.as_str() {
        "wechat_mp" => wechat_deliver(state, article_row, target, &config).await,
        "webhook" => {
            let payload = article_webhook_payload(state, article_row, "article.published")
                .await
                .map_err(|error| SyncError::new(None, error.to_string()))?;
            webhook_post(state, &config, "article.published", &payload).await
        }
        other => Err(SyncError::new(None, format!("不支持的同步平台：{other}"))),
    }
}

async fn update_log_failure(
    state: &AppState,
    log: &sync_logs::Model,
    error: &SyncError,
) -> AppResult<()> {
    let mut active = log.clone().into_active_model();
    active.status = Set("failed".to_string());
    active.http_status = Set(error.http_status);
    active.detail = Set(Some(error.message.clone()));
    active.updated_at = Set(Some(now()));
    active.update(&state.db).await?;
    Ok(())
}

/// Executes one persisted sync log; failed deliveries return Err so the durable job worker retries.
pub async fn process_sync_log(state: &AppState, log_id: i64) -> AppResult<()> {
    let Some(log) = sync_logs::Entity::find_by_id(log_id).one(&state.db).await? else {
        return Ok(());
    };
    if log.status == "success" || log.status == "skipped" {
        return Ok(());
    }
    let attempts = log.attempts.saturating_add(1);
    let mut active = log.clone().into_active_model();
    active.attempts = Set(attempts);
    active.status = Set("processing".to_string());
    active.updated_at = Set(Some(now()));
    let log = active.update(&state.db).await?;
    let Some(article_row) = article::Entity::find_by_id(log.article_id)
        .one(&state.db)
        .await?
    else {
        let mut skipped = log.clone().into_active_model();
        skipped.status = Set("skipped".to_string());
        skipped.detail = Set(Some("文章已不存在".to_string()));
        skipped.updated_at = Set(Some(now()));
        skipped.update(&state.db).await?;
        return Ok(());
    };
    if article_row.status != 1 || article_row.deleted_at.is_some() {
        let mut skipped = log.clone().into_active_model();
        skipped.status = Set("skipped".to_string());
        skipped.detail = Set(Some("文章未发布或已放入回收站，跳过同步".to_string()));
        skipped.updated_at = Set(Some(now()));
        skipped.update(&state.db).await?;
        return Ok(());
    }
    let Some(target) = sync_targets::Entity::find_by_id(log.target_id)
        .one(&state.db)
        .await?
    else {
        let mut skipped = log.clone().into_active_model();
        skipped.status = Set("skipped".to_string());
        skipped.detail = Set(Some("同步目标已删除".to_string()));
        skipped.updated_at = Set(Some(now()));
        skipped.update(&state.db).await?;
        return Ok(());
    };
    if !target.enabled {
        let mut skipped = log.clone().into_active_model();
        skipped.status = Set("skipped".to_string());
        skipped.detail = Set(Some("同步目标已停用".to_string()));
        skipped.updated_at = Set(Some(now()));
        skipped.update(&state.db).await?;
        return Ok(());
    }
    match deliver_to_target(state, &article_row, &target).await {
        Ok(outcome) => {
            let mut success = log.into_active_model();
            success.status = Set("success".to_string());
            success.http_status = Set(outcome.http_status);
            success.remote_id = Set(outcome.remote_id);
            success.remote_url = Set(outcome.remote_url);
            success.detail = Set(Some(outcome.detail));
            success.updated_at = Set(Some(now()));
            success.update(&state.db).await?;
            Ok(())
        }
        Err(error) => {
            update_log_failure(state, &log, &error).await?;
            Err(AppError::Internal(anyhow::anyhow!(error.message)))
        }
    }
}

/// Creates sync logs and durable jobs for every enabled target. `force` creates a manual snapshot
/// even when the article version was already synchronized.
pub async fn schedule_article_sync(
    state: &AppState,
    article_row: &article::Model,
    force: bool,
) -> AppResult<usize> {
    if article_row.status != 1 || article_row.deleted_at.is_some() {
        return Ok(0);
    }
    let targets = sync_targets::Entity::find()
        .filter(sync_targets::Column::Enabled.eq(true))
        .order_by_asc(sync_targets::Column::Id)
        .all(&state.db)
        .await?;
    if targets.is_empty() {
        return Ok(0);
    }
    let version = if force {
        format!("manual:{}", chrono::Utc::now().timestamp_millis())
    } else {
        let stamp = article_row
            .update_time
            .or(article_row.publish_time)
            .map(|value| value.and_utc().timestamp_millis())
            .unwrap_or_default();
        format!("auto:{stamp}")
    };
    let mut created = 0;
    for target in targets {
        if !force {
            let exists = sync_logs::Entity::find()
                .filter(sync_logs::Column::ArticleId.eq(article_row.id))
                .filter(sync_logs::Column::TargetId.eq(target.id))
                .filter(sync_logs::Column::ArticleVersion.eq(&version))
                .one(&state.db)
                .await?;
            if exists.is_some() {
                continue;
            }
        }
        let timestamp = now();
        let log = sync_logs::ActiveModel {
            id: sea_orm::NotSet,
            article_id: Set(article_row.id),
            target_id: Set(target.id),
            target_name: Set(target.name.clone()),
            platform: Set(target.platform.clone()),
            article_version: Set(version.clone()),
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
        jobs::enqueue_content_sync(state, log.id).await?;
        created += 1;
    }
    Ok(created)
}

pub async fn test_target(state: &AppState, target: &sync_targets::Model) -> AppResult<SyncOutcome> {
    let config = parse_config(target);
    validate_config(&target.platform, &config).map_err(AppError::BadRequest)?;
    let result = match target.platform.as_str() {
        "wechat_mp" => match wechat_access_token(state, &config).await {
            Ok(_) => Ok(SyncOutcome {
                http_status: Some(200),
                remote_id: None,
                remote_url: None,
                detail: "access_token 获取成功，公众号凭据可用".to_string(),
            }),
            Err(error) => Err(error),
        },
        "webhook" => {
            let payload = json!({
                "event": "sync.test",
                "message": "Hhzx Blog content sync target test",
                "site": state.config.public_url,
            });
            webhook_post(state, &config, "sync.test", &payload).await
        }
        other => Err(SyncError::new(None, format!("不支持的同步平台：{other}"))),
    };
    result.map_err(|error| AppError::BadRequest(error.message))
}

#[cfg(test)]
mod tests {
    use super::{forbidden_cover_ip, hmac_sha256_hex, host_override_name};
    use std::net::IpAddr;

    #[test]
    fn hmac_sha256_matches_known_vector() {
        // RFC 4231 test case 2
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn cover_download_blocks_private_and_special_network_ranges() {
        for address in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
            "2001:db8::1",
        ] {
            assert!(
                forbidden_cover_ip(address.parse::<IpAddr>().unwrap()),
                "expected blocked address: {address}"
            );
        }
        for address in [
            "8.8.8.8",
            "1.1.1.1",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
        ] {
            assert!(
                !forbidden_cover_ip(address.parse::<IpAddr>().unwrap()),
                "expected public address allowed: {address}"
            );
        }
        assert_eq!(host_override_name("[::1]"), "::1");
        assert_eq!(host_override_name("Example.COM."), "example.com");
    }
}
