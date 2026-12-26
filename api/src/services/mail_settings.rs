//! Admin-editable runtime configuration for outbound delivery, attachment limits, diagnostics and
//! DNS guidance.
//!
//! Values are persisted in `k_v` and take effect immediately (no process restart). Environment
//! variables remain only bootstrap defaults for fresh installations. Relay passwords are
//! write-only through the admin API and are never returned in views or logs.

use std::collections::HashMap;

use lettre::message::Mailbox;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter, Set,
};
use serde::{Deserialize, Serialize};

use crate::{
    config::{Config, SmtpConfig},
    entity::k_v,
    error::{AppError, AppResult},
    state::AppState,
    utils::text::validate_mail_domain,
};

pub const DEFAULT_OUTBOUND_MAX_ATTACHMENTS: u32 = 10;
pub const DEFAULT_OUTBOUND_MAX_TOTAL_MB: u32 = 8;
pub const DEFAULT_INBOUND_MAX_ATTACHMENTS: u32 = 20;
pub const DEFAULT_INBOUND_MAX_SINGLE_MB: u32 = 10;
pub const DEFAULT_INBOUND_MAX_TOTAL_MB: u32 = 16;
pub const DEFAULT_DIAGNOSTIC_PROBE_DOMAIN: &str = "qq.com";

const KEY_PUBLIC_IP: &str = "mail_public_ip";
const KEY_DIAGNOSTIC_PROBE_DOMAIN: &str = "mail_diagnostic_probe_domain";
const KEY_MODE: &str = "mail_outbound_mode";
const KEY_HOSTNAME: &str = "mail_hostname";
const KEY_DEFAULT_FROM: &str = "mail_default_from";
const KEY_DIRECT_PORT: &str = "mail_direct_port";
const KEY_DIRECT_MX_OVERRIDE: &str = "mail_direct_mx_override";
const KEY_RELAY_HOST: &str = "mail_relay_host";
const KEY_RELAY_PORT: &str = "mail_relay_port";
const KEY_RELAY_USERNAME: &str = "mail_relay_username";
const KEY_RELAY_PASSWORD: &str = "mail_relay_password";
const KEY_RELAY_STARTTLS: &str = "mail_relay_starttls";
const KEY_OUTBOUND_MAX_ATTACHMENTS: &str = "mail_outbound_max_attachments";
const KEY_OUTBOUND_MAX_TOTAL_MB: &str = "mail_outbound_max_total_mb";
const KEY_INBOUND_MAX_ATTACHMENTS: &str = "mail_inbound_max_attachments";
const KEY_INBOUND_MAX_SINGLE_MB: &str = "mail_inbound_max_single_mb";
const KEY_INBOUND_MAX_TOTAL_MB: &str = "mail_inbound_max_total_mb";

const ALL_KEYS: [&str; 17] = [
    KEY_PUBLIC_IP,
    KEY_DIAGNOSTIC_PROBE_DOMAIN,
    KEY_MODE,
    KEY_HOSTNAME,
    KEY_DEFAULT_FROM,
    KEY_DIRECT_PORT,
    KEY_DIRECT_MX_OVERRIDE,
    KEY_RELAY_HOST,
    KEY_RELAY_PORT,
    KEY_RELAY_USERNAME,
    KEY_RELAY_PASSWORD,
    KEY_RELAY_STARTTLS,
    KEY_OUTBOUND_MAX_ATTACHMENTS,
    KEY_OUTBOUND_MAX_TOTAL_MB,
    KEY_INBOUND_MAX_ATTACHMENTS,
    KEY_INBOUND_MAX_SINGLE_MB,
    KEY_INBOUND_MAX_TOTAL_MB,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailLimits {
    pub outbound_max_attachments: usize,
    pub outbound_max_total_bytes: usize,
    pub inbound_max_attachments: usize,
    pub inbound_max_single_bytes: usize,
    pub inbound_max_total_bytes: usize,
}

impl Default for MailLimits {
    fn default() -> Self {
        Self {
            outbound_max_attachments: DEFAULT_OUTBOUND_MAX_ATTACHMENTS as usize,
            outbound_max_total_bytes: DEFAULT_OUTBOUND_MAX_TOTAL_MB as usize * 1024 * 1024,
            inbound_max_attachments: DEFAULT_INBOUND_MAX_ATTACHMENTS as usize,
            inbound_max_single_bytes: DEFAULT_INBOUND_MAX_SINGLE_MB as usize * 1024 * 1024,
            inbound_max_total_bytes: DEFAULT_INBOUND_MAX_TOTAL_MB as usize * 1024 * 1024,
        }
    }
}

#[derive(Clone)]
pub struct MailRuntimeConfig {
    /// `relay` | `direct` | `outbox` (already resolved against available configuration).
    pub mode: String,
    pub hostname: String,
    pub default_from: String,
    pub direct_port: u16,
    pub direct_mx_override: Option<String>,
    pub relay: Option<SmtpConfig>,
    pub limits: MailLimits,
    pub public_ip: Option<String>,
    /// Empty means the public MX:25 sample is disabled.
    pub diagnostic_probe_domain: Option<String>,
}

impl MailRuntimeConfig {
    pub fn mode(&self) -> &'static str {
        match self.mode.as_str() {
            "relay" => "relay",
            "direct" => "direct",
            _ => "outbox",
        }
    }

    pub fn delivery_available(&self) -> bool {
        self.mode() != "outbox"
    }

    pub fn view(&self) -> MailRuntimeView {
        MailRuntimeView {
            mode: self.mode().to_string(),
            hostname: self.hostname.clone(),
            default_from: self.default_from.clone(),
            direct_port: self.direct_port,
            direct_mx_override: self.direct_mx_override.clone(),
            relay_host: self
                .relay
                .as_ref()
                .map(|relay| relay.host.clone())
                .unwrap_or_default(),
            relay_port: self.relay.as_ref().map(|relay| relay.port).unwrap_or(587),
            relay_username: self.relay.as_ref().and_then(|relay| relay.username.clone()),
            relay_password_configured: self.relay.as_ref().is_some_and(|relay| {
                relay
                    .password
                    .as_deref()
                    .is_some_and(|value| !value.is_empty())
            }),
            relay_starttls: self
                .relay
                .as_ref()
                .map(|relay| relay.starttls)
                .unwrap_or(true),
            public_ip: self.public_ip.clone(),
            diagnostic_probe_domain: self.diagnostic_probe_domain.clone(),
            limits: MailLimitsView {
                outbound_max_attachments: self.limits.outbound_max_attachments as u32,
                outbound_max_total_mb: (self.limits.outbound_max_total_bytes / (1024 * 1024))
                    as u32,
                inbound_max_attachments: self.limits.inbound_max_attachments as u32,
                inbound_max_single_mb: (self.limits.inbound_max_single_bytes / (1024 * 1024))
                    as u32,
                inbound_max_total_mb: (self.limits.inbound_max_total_bytes / (1024 * 1024)) as u32,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MailLimitsView {
    pub outbound_max_attachments: u32,
    pub outbound_max_total_mb: u32,
    pub inbound_max_attachments: u32,
    pub inbound_max_single_mb: u32,
    pub inbound_max_total_mb: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct MailRuntimeView {
    pub mode: String,
    pub hostname: String,
    pub default_from: String,
    pub direct_port: u16,
    pub direct_mx_override: Option<String>,
    pub relay_host: String,
    pub relay_port: u16,
    pub relay_username: Option<String>,
    pub relay_password_configured: bool,
    pub relay_starttls: bool,
    pub public_ip: Option<String>,
    pub diagnostic_probe_domain: Option<String>,
    pub limits: MailLimitsView,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UpdateMailRuntimePayload {
    pub mode: String,
    pub hostname: String,
    pub default_from: String,
    #[serde(default)]
    pub direct_port: u16,
    #[serde(default)]
    pub direct_mx_override: Option<String>,
    #[serde(default)]
    pub relay_host: Option<String>,
    #[serde(default)]
    pub relay_port: u16,
    #[serde(default)]
    pub relay_username: Option<String>,
    #[serde(default)]
    pub relay_password: Option<String>,
    #[serde(default)]
    pub clear_relay_password: bool,
    #[serde(default = "default_true")]
    pub relay_starttls: bool,
    #[serde(default)]
    pub public_ip: Option<String>,
    #[serde(default)]
    pub diagnostic_probe_domain: Option<String>,
    pub limits: MailLimitsView,
}

fn default_true() -> bool {
    true
}

fn db_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn nonempty(value: Option<&String>) -> Option<String> {
    value
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
}

fn parse_u16(value: Option<&String>, fallback: u16) -> u16 {
    value
        .and_then(|item| item.trim().parse::<u16>().ok())
        .filter(|port| *port > 0)
        .unwrap_or(fallback)
}

fn parse_bounded_u32(value: Option<&String>, min: u32, max: u32, fallback: u32) -> u32 {
    value
        .and_then(|item| item.trim().parse::<u32>().ok())
        .filter(|number| (min..=max).contains(number))
        .unwrap_or(fallback)
}

fn validate_public_ip(raw: Option<&str>) -> AppResult<Option<String>> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    value
        .parse::<std::net::IpAddr>()
        .map(|address| Some(address.to_string()))
        .map_err(|_| {
            AppError::BadRequest("服务器公网 IP 必须是合法的 IPv4 或 IPv6 地址".to_string())
        })
}

fn validate_relay_host(raw: Option<&str>, required: bool) -> AppResult<String> {
    let value = raw.unwrap_or("").trim().to_ascii_lowercase();
    if value.is_empty() {
        if required {
            return Err(AppError::BadRequest("SMTP 中继主机不能为空".to_string()));
        }
        return Ok(String::new());
    }
    if value.len() > 253
        || value.contains("://")
        || value.contains('/')
        || value.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || character == '@'
                || character == '?'
        })
    {
        return Err(AppError::BadRequest(
            "SMTP 中继主机格式不正确，只填写主机名或 IP，不要包含协议和路径".to_string(),
        ));
    }
    Ok(value)
}

fn validate_direct_mx_override(raw: Option<&str>) -> AppResult<Option<String>> {
    let value = validate_relay_host(raw, false)?;
    Ok((!value.is_empty()).then_some(value))
}

pub async fn load_runtime<C: ConnectionTrait>(
    db: &C,
    config: &Config,
) -> AppResult<MailRuntimeConfig> {
    let rows = k_v::Entity::find()
        .filter(k_v::Column::Key.is_in(ALL_KEYS))
        .all(db)
        .await?;
    let mut values = HashMap::new();
    for row in rows {
        if let (Some(key), Some(value)) = (row.key, row.value) {
            values.insert(key, value);
        }
    }

    let env_mode = if config.smtp.is_some() {
        "relay"
    } else if config.mail_direct_delivery {
        "direct"
    } else {
        "outbox"
    };
    let requested_mode = values
        .get(KEY_MODE)
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| matches!(value.as_str(), "relay" | "direct" | "outbox"))
        .unwrap_or_else(|| env_mode.to_string());

    let hostname_raw = values
        .get(KEY_HOSTNAME)
        .cloned()
        .unwrap_or_else(|| config.mail_hostname.clone());
    let hostname =
        validate_mail_domain(&hostname_raw).unwrap_or_else(|_| config.mail_hostname.clone());
    let default_from = values
        .get(KEY_DEFAULT_FROM)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            config
                .smtp
                .as_ref()
                .map(|smtp| smtp.from.clone())
                .unwrap_or_else(|| config.mail_default_from.clone())
        });
    let direct_port = parse_u16(values.get(KEY_DIRECT_PORT), config.mail_direct_smtp_port);
    let direct_mx_override = match values.get(KEY_DIRECT_MX_OVERRIDE) {
        Some(value) => nonempty(Some(value)),
        None => config.mail_direct_mx_override.clone(),
    };

    let relay_host_raw = match values.get(KEY_RELAY_HOST) {
        Some(value) => nonempty(Some(value)),
        None => config.smtp.as_ref().map(|smtp| smtp.host.clone()),
    };
    let relay_port = parse_u16(
        values.get(KEY_RELAY_PORT),
        config.smtp.as_ref().map(|smtp| smtp.port).unwrap_or(587),
    );
    let relay_username = match values.get(KEY_RELAY_USERNAME) {
        Some(value) => nonempty(Some(value)),
        None => config.smtp.as_ref().and_then(|smtp| smtp.username.clone()),
    };
    let relay_password = match values.get(KEY_RELAY_PASSWORD) {
        Some(value) => nonempty(Some(value)),
        None => config.smtp.as_ref().and_then(|smtp| smtp.password.clone()),
    };
    let relay_starttls = values
        .get(KEY_RELAY_STARTTLS)
        .and_then(|value| db_bool(value))
        .or_else(|| config.smtp.as_ref().map(|smtp| smtp.starttls))
        .unwrap_or(true);
    let relay = relay_host_raw.map(|host| SmtpConfig {
        host,
        port: relay_port,
        username: relay_username,
        password: relay_password,
        from: default_from.clone(),
        starttls: relay_starttls,
    });
    let resolved_mode = match requested_mode.as_str() {
        "relay" if relay.is_some() => "relay",
        "direct" if direct_port > 0 => "direct",
        _ => "outbox",
    };

    let defaults = MailLimits::default();
    let limits = MailLimits {
        outbound_max_attachments: parse_bounded_u32(
            values.get(KEY_OUTBOUND_MAX_ATTACHMENTS),
            1,
            50,
            defaults.outbound_max_attachments as u32,
        ) as usize,
        outbound_max_total_bytes: parse_bounded_u32(
            values.get(KEY_OUTBOUND_MAX_TOTAL_MB),
            1,
            12,
            DEFAULT_OUTBOUND_MAX_TOTAL_MB,
        ) as usize
            * 1024
            * 1024,
        inbound_max_attachments: parse_bounded_u32(
            values.get(KEY_INBOUND_MAX_ATTACHMENTS),
            1,
            100,
            defaults.inbound_max_attachments as u32,
        ) as usize,
        inbound_max_single_bytes: parse_bounded_u32(
            values.get(KEY_INBOUND_MAX_SINGLE_MB),
            1,
            50,
            DEFAULT_INBOUND_MAX_SINGLE_MB,
        ) as usize
            * 1024
            * 1024,
        inbound_max_total_bytes: parse_bounded_u32(
            values.get(KEY_INBOUND_MAX_TOTAL_MB),
            1,
            100,
            DEFAULT_INBOUND_MAX_TOTAL_MB,
        ) as usize
            * 1024
            * 1024,
    };
    let public_ip = match values.get(KEY_PUBLIC_IP) {
        Some(value) => validate_public_ip(Some(value)).unwrap_or(None),
        None => config.mail_public_ip.clone(),
    };
    let diagnostic_probe_domain = match values.get(KEY_DIAGNOSTIC_PROBE_DOMAIN) {
        Some(value) => validate_mail_domain(value)
            .ok()
            .or_else(|| (!value.trim().is_empty()).then_some(value.trim().to_ascii_lowercase())),
        None => Some(DEFAULT_DIAGNOSTIC_PROBE_DOMAIN.to_string()),
    };
    Ok(MailRuntimeConfig {
        mode: resolved_mode.to_string(),
        hostname,
        default_from,
        direct_port,
        direct_mx_override,
        relay,
        limits,
        public_ip,
        diagnostic_probe_domain,
    })
}

async fn upsert_kv<C: ConnectionTrait>(db: &C, key: &str, value: &str) -> AppResult<()> {
    if let Some(row) = k_v::Entity::find()
        .filter(k_v::Column::Key.eq(key))
        .one(db)
        .await?
    {
        let mut active = row.into_active_model();
        active.value = Set(Some(value.to_string()));
        active.update(db).await?;
    } else {
        k_v::ActiveModel {
            id: sea_orm::NotSet,
            key: Set(Some(key.to_string())),
            value: Set(Some(value.to_string())),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

pub async fn save_runtime(
    state: &AppState,
    payload: UpdateMailRuntimePayload,
) -> AppResult<MailRuntimeConfig> {
    let mode = payload.mode.trim().to_ascii_lowercase();
    if !matches!(mode.as_str(), "relay" | "direct" | "outbox") {
        return Err(AppError::BadRequest(
            "外发模式只能是 direct、relay 或 outbox".to_string(),
        ));
    }
    let hostname = validate_mail_domain(&payload.hostname).map_err(|_| {
        AppError::BadRequest("发信主机名必须是完整域名，例如 mail.hhzx.top".to_string())
    })?;
    let default_from = payload.default_from.trim();
    if default_from.is_empty()
        || default_from
            .parse::<Mailbox>()
            .map_err(|_| {
                AppError::BadRequest(
                    "系统发件人格式不正确，例如 Hhzx Blog <no-reply@hhzx.top>".to_string(),
                )
            })?
            .email
            .to_string()
            .is_empty()
    {
        return Err(AppError::BadRequest(
            "系统发件人不能为空，示例：Hhzx Blog <no-reply@hhzx.top>".to_string(),
        ));
    }
    if payload.direct_port == 0 {
        return Err(AppError::BadRequest(
            "MX 直投端口必须在 1 到 65535 之间".to_string(),
        ));
    }
    let direct_mx_override = validate_direct_mx_override(payload.direct_mx_override.as_deref())?;
    let relay_host = validate_relay_host(payload.relay_host.as_deref(), mode == "relay")?;
    if mode == "relay" && payload.relay_port == 0 {
        return Err(AppError::BadRequest(
            "SMTP 中继端口必须在 1 到 65535 之间".to_string(),
        ));
    }
    let public_ip = validate_public_ip(payload.public_ip.as_deref())?;
    let probe_domain = match payload
        .diagnostic_probe_domain
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        Some(value) => Some(validate_mail_domain(value).map_err(|_| {
            AppError::BadRequest("外网探测域名格式不正确；留空可关闭抽样探测".to_string())
        })?),
        None => None,
    };
    let limits = &payload.limits;
    if !(1..=50).contains(&limits.outbound_max_attachments) {
        return Err(AppError::BadRequest(
            "发信附件数量上限必须在 1 到 50 之间".to_string(),
        ));
    }
    if !(1..=12).contains(&limits.outbound_max_total_mb) {
        return Err(AppError::BadRequest(
            "发信附件合计上限必须在 1 到 12 MB 之间（受请求体上限约束）".to_string(),
        ));
    }
    if !(1..=100).contains(&limits.inbound_max_attachments) {
        return Err(AppError::BadRequest(
            "收信附件数量上限必须在 1 到 100 之间".to_string(),
        ));
    }
    if !(1..=50).contains(&limits.inbound_max_single_mb) {
        return Err(AppError::BadRequest(
            "收信单个附件上限必须在 1 到 50 MB 之间".to_string(),
        ));
    }
    if !(1..=100).contains(&limits.inbound_max_total_mb) {
        return Err(AppError::BadRequest(
            "收信附件合计上限必须在 1 到 100 MB 之间".to_string(),
        ));
    }
    if limits.inbound_max_single_mb > limits.inbound_max_total_mb {
        return Err(AppError::BadRequest(
            "收信单个附件上限不能大于收信附件合计上限".to_string(),
        ));
    }

    let username = payload
        .relay_username
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let mut writes = vec![
        (KEY_MODE, mode.clone()),
        (KEY_HOSTNAME, hostname),
        (KEY_DEFAULT_FROM, default_from.to_string()),
        (KEY_DIRECT_PORT, payload.direct_port.to_string()),
        (
            KEY_DIRECT_MX_OVERRIDE,
            direct_mx_override.clone().unwrap_or_default(),
        ),
        (KEY_RELAY_HOST, relay_host),
        (KEY_RELAY_PORT, payload.relay_port.to_string()),
        (KEY_RELAY_USERNAME, username.clone().unwrap_or_default()),
        (KEY_RELAY_STARTTLS, payload.relay_starttls.to_string()),
        (KEY_PUBLIC_IP, public_ip.clone().unwrap_or_default()),
        (
            KEY_DIAGNOSTIC_PROBE_DOMAIN,
            probe_domain.clone().unwrap_or_default(),
        ),
        (
            KEY_OUTBOUND_MAX_ATTACHMENTS,
            limits.outbound_max_attachments.to_string(),
        ),
        (
            KEY_OUTBOUND_MAX_TOTAL_MB,
            limits.outbound_max_total_mb.to_string(),
        ),
        (
            KEY_INBOUND_MAX_ATTACHMENTS,
            limits.inbound_max_attachments.to_string(),
        ),
        (
            KEY_INBOUND_MAX_SINGLE_MB,
            limits.inbound_max_single_mb.to_string(),
        ),
        (
            KEY_INBOUND_MAX_TOTAL_MB,
            limits.inbound_max_total_mb.to_string(),
        ),
    ];
    if payload.clear_relay_password {
        writes.push((KEY_RELAY_PASSWORD, String::new()));
    } else if let Some(password) = payload
        .relay_password
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        writes.push((KEY_RELAY_PASSWORD, password.to_string()));
    }
    for (key, value) in writes {
        upsert_kv(&state.db, key, &value).await?;
    }
    load_runtime(&state.db, &state.config).await
}

#[cfg(test)]
mod tests {
    use super::{MailLimits, validate_direct_mx_override, validate_public_ip, validate_relay_host};

    #[test]
    fn runtime_validation_accepts_ipv4_ipv6_and_rejects_urls() {
        assert_eq!(
            validate_public_ip(Some("191.124.153.54"))
                .unwrap()
                .as_deref(),
            Some("191.124.153.54")
        );
        assert_eq!(
            validate_public_ip(Some("2001:0db8::1")).unwrap().as_deref(),
            Some("2001:db8::1")
        );
        assert_eq!(validate_public_ip(Some("  ")).unwrap(), None);
        assert!(validate_public_ip(Some("https://example.com")).is_err());
        assert_eq!(
            validate_relay_host(Some("SMTP.Example.COM."), false).unwrap(),
            "smtp.example.com."
        );
        assert!(validate_relay_host(Some("https://smtp.example.com"), false).is_err());
        assert!(validate_relay_host(None, true).is_err());
        assert_eq!(
            validate_direct_mx_override(Some("127.0.0.1"))
                .unwrap()
                .as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(validate_direct_mx_override(Some("")).unwrap(), None);
    }

    #[test]
    fn default_limits_are_configurable_values_not_forced_constants() {
        let limits = MailLimits::default();
        assert_eq!(limits.outbound_max_attachments, 10);
        assert_eq!(limits.outbound_max_total_bytes, 8 * 1024 * 1024);
        assert_eq!(limits.inbound_max_attachments, 20);
        assert_eq!(limits.inbound_max_single_bytes, 10 * 1024 * 1024);
        assert_eq!(limits.inbound_max_total_bytes, 16 * 1024 * 1024);
    }
}
