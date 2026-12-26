use std::path::Path;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter, Set,
};
use serde::{Deserialize, Serialize};

use crate::{
    config::{InboundSmtpConfig, MailboxConfig},
    entity::k_v,
    error::{AppError, AppResult},
    services::mailboxes as mailbox_service,
};

pub const TLS_MODE_OPPORTUNISTIC: &str = "opportunistic";
pub const TLS_MODE_MANDATORY: &str = "mandatory";
pub const TLS_MODE_DISABLED: &str = "disabled";

const KEY_ENABLED: &str = "inbound_enabled";
const KEY_HOSTNAME: &str = "inbound_hostname";
const KEY_MAX_MESSAGE_MB: &str = "inbound_max_message_mb";
const KEY_MAX_RECIPIENTS: &str = "inbound_max_recipients";
const KEY_TIMEOUT_SECS: &str = "inbound_timeout_secs";
const KEY_TLS_MODE: &str = "inbound_tls_mode";
const KEY_TLS_CERT: &str = "inbound_tls_cert_pem";
const KEY_TLS_KEY: &str = "inbound_tls_key_pem";

const ALL_KEYS: [&str; 8] = [
    KEY_ENABLED,
    KEY_HOSTNAME,
    KEY_MAX_MESSAGE_MB,
    KEY_MAX_RECIPIENTS,
    KEY_TIMEOUT_SECS,
    KEY_TLS_MODE,
    KEY_TLS_CERT,
    KEY_TLS_KEY,
];

/// Runtime snapshot for the Rust inbound SMTP service. Postfix is configured from the same
/// database settings through the shared runtime JSON file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboundRuntimeConfig {
    pub hostname: String,
    pub max_message_bytes: usize,
    pub max_recipients: usize,
    pub timeout_secs: u64,
}

/// Full runtime-editable inbound settings, including optional TLS material that is never returned
/// by the admin API in plaintext.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboundSettings {
    pub enabled: bool,
    pub hostname: String,
    pub max_message_mb: u32,
    pub max_recipients: u32,
    pub timeout_secs: u64,
    pub tls_mode: String,
    pub tls_cert_pem: Option<String>,
    pub tls_key_pem: Option<String>,
}

impl InboundSettings {
    pub fn runtime(&self) -> InboundRuntimeConfig {
        InboundRuntimeConfig {
            hostname: self.hostname.clone(),
            max_message_bytes: self.max_message_mb as usize * 1024 * 1024,
            max_recipients: self.max_recipients as usize,
            timeout_secs: self.timeout_secs,
        }
    }

    pub fn view(&self) -> InboundSettingsView {
        InboundSettingsView {
            enabled: self.enabled,
            hostname: self.hostname.clone(),
            max_message_mb: self.max_message_mb,
            max_recipients: self.max_recipients,
            timeout_secs: self.timeout_secs,
            tls_mode: self.tls_mode.clone(),
            tls_cert_configured: self.tls_cert_pem.is_some(),
            tls_key_configured: self.tls_key_pem.is_some(),
            public_ip: None,
            dns_guide: Vec::new(),
        }
    }
}

/// One concrete DNS/PTR row rendered in the admin onboarding checklist.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DnsRecordGuide {
    pub record_type: String,
    /// Host record relative to the mailbox domain (`@`, `mail`, `_dmarc`) or the IP for PTR.
    pub host: String,
    /// Record value exactly as it should be pasted into the DNS/PTR console.
    pub value: String,
    pub note: String,
}

fn dns_host_for(hostname: &str, domain: &str) -> String {
    let hostname = hostname.trim_end_matches('.').to_ascii_lowercase();
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    if hostname == domain {
        "@".to_string()
    } else if let Some(prefix) = hostname.strip_suffix(&format!(".{domain}")) {
        if prefix.is_empty() {
            "@".to_string()
        } else {
            prefix.to_string()
        }
    } else {
        hostname
    }
}

/// Build paste-ready DNS guidance from the effective mailbox domain, MX hostname and public IP.
/// DKIM is intentionally not listed because this version does not sign outbound mail with DKIM.
pub fn build_dns_guide(
    domain: &str,
    hostname: &str,
    public_ip: Option<&str>,
) -> Vec<DnsRecordGuide> {
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    let hostname = hostname.trim_end_matches('.').to_ascii_lowercase();
    let host_record = dns_host_for(&hostname, &domain);
    let (address_type, spf_mechanism, ip_display) = match public_ip {
        Some(ip) if ip.contains(':') => ("AAAA", format!("ip6:{ip}"), ip.to_string()),
        Some(ip) => ("A", format!("ip4:{ip}"), ip.to_string()),
        None => (
            "A",
            "ip4:<服务器公网IP>".to_string(),
            "<服务器公网IP>".to_string(),
        ),
    };
    let address_note = if public_ip.is_some() {
        "把 MX 主机名解析到本邮局服务器。"
    } else {
        "尚未设置 MAIL_PUBLIC_IP；后端环境变量写入服务器公网 IP 后这里会自动显示具体值。"
    };
    vec![
        DnsRecordGuide {
            record_type: "MX".to_string(),
            host: "@".to_string(),
            value: hostname.clone(),
            note: format!("优先级 10；把 @.{domain} 的外部邮件交给本邮局主机。"),
        },
        DnsRecordGuide {
            record_type: address_type.to_string(),
            host: host_record,
            value: ip_display.clone(),
            note: address_note.to_string(),
        },
        DnsRecordGuide {
            record_type: "TXT".to_string(),
            host: "@".to_string(),
            value: format!("v=spf1 {spf_mechanism} ~all"),
            note: "SPF：授权本服务器发信；若改用 SMTP 中继，请按中继商要求改为 include:中继域名。"
                .to_string(),
        },
        DnsRecordGuide {
            record_type: "TXT".to_string(),
            host: "_dmarc".to_string(),
            value: format!("v=DMARC1; p=none; rua=mailto:admin@{domain}"),
            note: "DMARC：先以 p=none 观察报告，确认全部合法发信源后再收紧策略。".to_string(),
        },
        DnsRecordGuide {
            record_type: "PTR".to_string(),
            host: ip_display,
            value: hostname,
            note: "反向解析：通常不能直接在域名 DNS 面板添加，请在 IP 服务商控制台申请将 IP 解析到 MX 主机名。"
                .to_string(),
        },
    ]
}

pub fn attach_dns_guide(
    mut view: InboundSettingsView,
    domain: &str,
    public_ip: Option<&str>,
) -> InboundSettingsView {
    view.public_ip = public_ip.map(ToOwned::to_owned);
    view.dns_guide = build_dns_guide(domain, &view.hostname, public_ip);
    view
}

/// Admin-facing representation. Certificate and private key bodies are write-only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InboundSettingsView {
    pub enabled: bool,
    pub hostname: String,
    pub max_message_mb: u32,
    pub max_recipients: u32,
    pub timeout_secs: u64,
    pub tls_mode: String,
    pub tls_cert_configured: bool,
    pub tls_key_configured: bool,
    #[serde(default)]
    pub public_ip: Option<String>,
    #[serde(default)]
    pub dns_guide: Vec<DnsRecordGuide>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InboundSettingsUpdate {
    pub enabled: bool,
    pub hostname: String,
    pub max_message_mb: u32,
    pub max_recipients: u32,
    pub timeout_secs: u64,
    pub tls_mode: String,
    #[serde(default)]
    pub tls_cert_pem: Option<String>,
    #[serde(default)]
    pub tls_key_pem: Option<String>,
    #[serde(default)]
    pub clear_tls: bool,
}

fn validate_hostname(value: &str) -> AppResult<String> {
    let hostname = value.trim().trim_end_matches('.').to_ascii_lowercase();
    if hostname.is_empty()
        || hostname.len() > 253
        || !hostname.contains('.')
        || hostname.parse::<std::net::IpAddr>().is_ok()
    {
        return Err(AppError::BadRequest(
            "收信主机名必须是完整域名，例如 mail.example.com".to_string(),
        ));
    }
    for label in hostname.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        {
            return Err(AppError::BadRequest(
                "收信主机名格式不正确，每一段只能包含字母、数字和短横线".to_string(),
            ));
        }
    }
    Ok(hostname)
}

fn validate_pem(value: &str, private_key: bool) -> AppResult<String> {
    let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.len() > 60_000 {
        return Err(AppError::BadRequest(format!(
            "{}过长，最多 60 KB",
            if private_key {
                "TLS 私钥"
            } else {
                "TLS 证书"
            }
        )));
    }
    let valid = if private_key {
        trimmed.contains("-----BEGIN ")
            && trimmed.contains("PRIVATE KEY-----")
            && trimmed.contains("-----END ")
            && trimmed.contains("PRIVATE KEY-----")
    } else {
        trimmed.contains("-----BEGIN CERTIFICATE-----")
            && trimmed.contains("-----END CERTIFICATE-----")
    };
    if !valid {
        return Err(AppError::BadRequest(format!(
            "{}必须是有效的 PEM 文本",
            if private_key {
                "TLS 私钥"
            } else {
                "TLS 证书"
            }
        )));
    }
    Ok(format!("{trimmed}\n"))
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// Merge defaults, database overrides and the admin's update into a validated settings object.
pub fn validate_update(
    existing: InboundSettings,
    update: InboundSettingsUpdate,
) -> AppResult<InboundSettings> {
    let hostname = validate_hostname(&update.hostname)?;
    if !(1..=50).contains(&update.max_message_mb) {
        return Err(AppError::BadRequest(
            "单封邮件最大体积必须在 1 到 50 MB 之间".to_string(),
        ));
    }
    if !(1..=100).contains(&update.max_recipients) {
        return Err(AppError::BadRequest(
            "单封邮件最多收件人必须在 1 到 100 之间".to_string(),
        ));
    }
    if !(10..=300).contains(&update.timeout_secs) {
        return Err(AppError::BadRequest(
            "SMTP 会话超时必须在 10 到 300 秒之间".to_string(),
        ));
    }
    let tls_mode = update.tls_mode.trim().to_ascii_lowercase();
    if !matches!(
        tls_mode.as_str(),
        TLS_MODE_OPPORTUNISTIC | TLS_MODE_MANDATORY | TLS_MODE_DISABLED
    ) {
        return Err(AppError::BadRequest(
            "TLS 模式只能是 opportunistic、mandatory 或 disabled".to_string(),
        ));
    }

    let new_cert = update
        .tls_cert_pem
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| validate_pem(value, false))
        .transpose()?;
    let new_key = update
        .tls_key_pem
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| validate_pem(value, true))
        .transpose()?;
    if update.clear_tls && (new_cert.is_some() || new_key.is_some()) {
        return Err(AppError::BadRequest(
            "清除 TLS 证书时不能同时提交新的证书或私钥".to_string(),
        ));
    }
    let (tls_cert_pem, tls_key_pem) = if update.clear_tls {
        (None, None)
    } else {
        (
            new_cert.or(existing.tls_cert_pem),
            new_key.or(existing.tls_key_pem),
        )
    };
    if tls_cert_pem.is_some() != tls_key_pem.is_some() {
        return Err(AppError::BadRequest(
            "TLS 证书和私钥必须同时配置；只更新其中一项时请保留另一项已保存的值".to_string(),
        ));
    }

    Ok(InboundSettings {
        enabled: update.enabled,
        hostname,
        max_message_mb: update.max_message_mb,
        max_recipients: update.max_recipients,
        timeout_secs: update.timeout_secs,
        tls_mode,
        tls_cert_pem,
        tls_key_pem,
    })
}

/// Load effective settings: built-in/env defaults first, then database overrides written by the
/// admin console. Missing hostname follows the current managed mailbox domain so changing the
/// domain in 邮箱管理 also updates the default MTA hostname without editing environment files.
pub async fn load<C: ConnectionTrait>(
    db: &C,
    defaults: &InboundSmtpConfig,
    mailbox_defaults: &MailboxConfig,
) -> AppResult<InboundSettings> {
    let policy = mailbox_service::resolve_policy(db, mailbox_defaults).await?;
    let mut settings = InboundSettings {
        enabled: defaults.enabled,
        hostname: policy.domain,
        max_message_mb: (defaults.max_message_bytes / (1024 * 1024)).clamp(1, 50) as u32,
        max_recipients: defaults.max_recipients.clamp(1, 100) as u32,
        timeout_secs: defaults.timeout_secs.clamp(10, 300),
        tls_mode: TLS_MODE_OPPORTUNISTIC.to_string(),
        tls_cert_pem: None,
        tls_key_pem: None,
    };
    let rows = k_v::Entity::find()
        .filter(k_v::Column::Key.is_in(ALL_KEYS))
        .all(db)
        .await?;
    for row in rows {
        let Some(value) = row.value else {
            continue;
        };
        match row.key.as_deref() {
            Some(KEY_ENABLED) => {
                if let Some(enabled) = parse_bool(&value) {
                    settings.enabled = enabled;
                }
            }
            Some(KEY_HOSTNAME) => {
                if let Ok(hostname) = validate_hostname(&value) {
                    settings.hostname = hostname;
                }
            }
            Some(KEY_MAX_MESSAGE_MB) => {
                if let Ok(mb) = value.trim().parse::<u32>()
                    && (1..=50).contains(&mb)
                {
                    settings.max_message_mb = mb;
                }
            }
            Some(KEY_MAX_RECIPIENTS) => {
                if let Ok(limit) = value.trim().parse::<u32>()
                    && (1..=100).contains(&limit)
                {
                    settings.max_recipients = limit;
                }
            }
            Some(KEY_TIMEOUT_SECS) => {
                if let Ok(seconds) = value.trim().parse::<u64>()
                    && (10..=300).contains(&seconds)
                {
                    settings.timeout_secs = seconds;
                }
            }
            Some(KEY_TLS_MODE) => {
                let mode = value.trim().to_ascii_lowercase();
                if matches!(
                    mode.as_str(),
                    TLS_MODE_OPPORTUNISTIC | TLS_MODE_MANDATORY | TLS_MODE_DISABLED
                ) {
                    settings.tls_mode = mode;
                }
            }
            Some(KEY_TLS_CERT) => {
                let trimmed = value.trim();
                if !trimmed.is_empty() && validate_pem(trimmed, false).is_ok() {
                    settings.tls_cert_pem = Some(trimmed.to_string());
                }
            }
            Some(KEY_TLS_KEY) => {
                let trimmed = value.trim();
                if !trimmed.is_empty() && validate_pem(trimmed, true).is_ok() {
                    settings.tls_key_pem = Some(trimmed.to_string());
                }
            }
            _ => {}
        }
    }
    if settings.tls_cert_pem.is_some() != settings.tls_key_pem.is_some() {
        settings.tls_cert_pem = None;
        settings.tls_key_pem = None;
    }
    Ok(settings)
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

pub async fn save<C: ConnectionTrait>(db: &C, settings: &InboundSettings) -> AppResult<()> {
    for (key, value) in [
        (KEY_ENABLED, settings.enabled.to_string()),
        (KEY_HOSTNAME, settings.hostname.clone()),
        (KEY_MAX_MESSAGE_MB, settings.max_message_mb.to_string()),
        (KEY_MAX_RECIPIENTS, settings.max_recipients.to_string()),
        (KEY_TIMEOUT_SECS, settings.timeout_secs.to_string()),
        (KEY_TLS_MODE, settings.tls_mode.clone()),
        (
            KEY_TLS_CERT,
            settings.tls_cert_pem.clone().unwrap_or_default(),
        ),
        (
            KEY_TLS_KEY,
            settings.tls_key_pem.clone().unwrap_or_default(),
        ),
    ] {
        upsert_kv(db, key, &value).await?;
    }
    Ok(())
}

#[derive(Serialize)]
struct RuntimeFile<'a> {
    version: u32,
    updated_at: String,
    enabled: bool,
    hostname: &'a str,
    max_message_mb: u32,
    max_recipients: u32,
    timeout_secs: u64,
    tls_mode: &'a str,
    tls_cert_pem: Option<&'a str>,
    tls_key_pem: Option<&'a str>,
    relay_port: u16,
}

/// Atomically publish the complete runtime settings (including optional TLS material) for the
/// bundled Postfix watcher. The file is private to the API container user and the MTA container.
pub async fn write_runtime_file(
    path: &Path,
    settings: &InboundSettings,
    relay_port: u16,
) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        tokio::fs::create_dir_all(parent).await?;
    }
    let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let runtime = RuntimeFile {
        version: 1,
        updated_at: timestamp,
        enabled: settings.enabled,
        hostname: &settings.hostname,
        max_message_mb: settings.max_message_mb,
        max_recipients: settings.max_recipients,
        timeout_secs: settings.timeout_secs,
        tls_mode: &settings.tls_mode,
        tls_cert_pem: settings.tls_cert_pem.as_deref(),
        tls_key_pem: settings.tls_key_pem.as_deref(),
        relay_port,
    };
    let data = serde_json::to_vec_pretty(&runtime)?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("runtime.json");
    let temp_path = path.with_file_name(format!(".{file_name}.tmp"));
    tokio::fs::write(&temp_path, &data).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(&temp_path, std::fs::Permissions::from_mode(0o600)).await?;
    }
    #[cfg(windows)]
    {
        if tokio::fs::rename(&temp_path, path).await.is_err() {
            let _ = tokio::fs::remove_file(path).await;
            tokio::fs::rename(&temp_path, path).await?;
        }
    }
    #[cfg(not(windows))]
    {
        tokio::fs::rename(&temp_path, path).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        InboundSettings, InboundSettingsUpdate, TLS_MODE_MANDATORY, build_dns_guide, validate_pem,
        validate_update,
    };

    fn sample_settings() -> InboundSettings {
        InboundSettings {
            enabled: true,
            hostname: "mail.example.com".to_string(),
            max_message_mb: 10,
            max_recipients: 25,
            timeout_secs: 60,
            tls_mode: "opportunistic".to_string(),
            tls_cert_pem: Some(
                "-----BEGIN CERTIFICATE-----\nold\n-----END CERTIFICATE-----\n".to_string(),
            ),
            tls_key_pem: Some(
                "-----BEGIN PRIVATE KEY-----\nold\n-----END PRIVATE KEY-----\n".to_string(),
            ),
        }
    }

    #[test]
    fn tls_material_must_be_valid_pem_and_updated_as_a_pair() {
        assert!(
            validate_pem(
                "-----BEGIN CERTIFICATE-----\nabc\n-----END CERTIFICATE-----",
                false
            )
            .is_ok()
        );
        assert!(
            validate_pem(
                "-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----",
                true
            )
            .is_ok()
        );
        assert!(validate_pem("not a cert", false).is_err());
        assert!(validate_pem("-----BEGIN CERTIFICATE-----\nabc", false).is_err());
    }

    #[test]
    fn update_keeps_saved_tls_when_fields_are_blank_and_can_clear_or_replace() {
        let existing = sample_settings();
        let base = |clear_tls: bool| InboundSettingsUpdate {
            enabled: true,
            hostname: "Mail.Example.COM".to_string(),
            max_message_mb: 20,
            max_recipients: 30,
            timeout_secs: 90,
            tls_mode: TLS_MODE_MANDATORY.to_string(),
            tls_cert_pem: None,
            tls_key_pem: None,
            clear_tls,
        };
        let kept = validate_update(existing.clone(), base(false)).unwrap();
        assert_eq!(kept.hostname, "mail.example.com");
        assert_eq!(kept.tls_mode, "mandatory");
        assert!(kept.tls_cert_pem.is_some());
        assert!(kept.tls_key_pem.is_some());

        let cleared = validate_update(existing.clone(), base(true)).unwrap();
        assert!(cleared.tls_cert_pem.is_none());
        assert!(cleared.tls_key_pem.is_none());

        let mut update = base(false);
        update.tls_cert_pem =
            Some("-----BEGIN CERTIFICATE-----\nnew\n-----END CERTIFICATE-----".to_string());
        let replaced = validate_update(existing.clone(), update.clone()).unwrap();
        assert!(replaced.tls_cert_pem.as_deref().unwrap().contains("new"));
        assert!(replaced.tls_key_pem.as_deref().unwrap().contains("old"));

        update.tls_key_pem =
            Some("-----BEGIN PRIVATE KEY-----\nnew\n-----END PRIVATE KEY-----".to_string());
        update.clear_tls = true;
        assert!(validate_update(existing, update).is_err());
    }

    #[test]
    fn dns_guide_contains_paste_ready_type_host_and_value() {
        let records = build_dns_guide("hhzx.top", "mail.hhzx.top", Some("191.124.153.54"));
        let find = |record_type: &str, host: &str| {
            records
                .iter()
                .find(|item| item.record_type == record_type && item.host == host)
                .unwrap_or_else(|| panic!("missing {record_type} {host}"))
        };
        assert_eq!(find("MX", "@").value, "mail.hhzx.top");
        assert!(find("MX", "@").note.contains("优先级 10"));
        assert_eq!(find("A", "mail").value, "191.124.153.54");
        assert_eq!(find("TXT", "@").value, "v=spf1 ip4:191.124.153.54 ~all");
        assert_eq!(
            find("TXT", "_dmarc").value,
            "v=DMARC1; p=none; rua=mailto:admin@hhzx.top"
        );
        assert_eq!(find("PTR", "191.124.153.54").value, "mail.hhzx.top");
        assert!(!records.iter().any(|item| item.record_type == "DKIM"));

        let ipv6 = build_dns_guide("example.com", "mx.example.com", Some("2001:db8::10"));
        assert!(ipv6.iter().any(|item| item.record_type == "AAAA"
            && item.host == "mx"
            && item.value == "2001:db8::10"));
        assert!(
            ipv6.iter()
                .any(|item| item.record_type == "TXT"
                    && item.value == "v=spf1 ip6:2001:db8::10 ~all")
        );
    }
}
