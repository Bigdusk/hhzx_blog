use std::{env, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

/// Runtime configuration loaded from environment variables / `.env`.
#[derive(Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
    pub starttls: bool,
}

/// Defaults for automatically managed mailbox addresses. The admin can override the domain and
/// auto-assignment toggle at runtime; these values are used when no database setting exists yet.
#[derive(Clone, Debug)]
pub struct MailboxConfig {
    pub domain: String,
    pub auto_assign: bool,
}

/// Built-in inbound ESMTP listener. Point the domain's MX record at this host and publish the
/// configured port so external mail servers can deliver messages to managed mailboxes.
#[derive(Clone, Debug)]
pub struct InboundSmtpConfig {
    pub enabled: bool,
    pub bind: String,
    pub port: u16,
    pub hostname: String,
    pub max_message_bytes: usize,
    pub max_recipients: usize,
    pub timeout_secs: u64,
}

/// Automatic search-engine submission settings.
///
/// IndexNow covers Bing, Yandex, Seznam, Naver and other participating engines.
/// Baidu's active-push API is enabled when a token is configured. Google does not provide a
/// general URL submission API for blog posts; it discovers updates through sitemap/RSS and links.
#[derive(Clone)]
pub struct SeoPushConfig {
    pub auto_submit: bool,
    pub timeout_secs: u64,
    pub indexnow_enabled: bool,
    pub indexnow_key: String,
    pub indexnow_endpoint: String,
    pub indexnow_key_location: String,
    pub baidu_token: Option<String>,
    pub baidu_site: String,
    pub baidu_endpoint: String,
    pub bing_api_key: Option<String>,
    pub bing_site_url: Option<String>,
    pub google_service_account_json: Option<String>,
    pub google_site_url: Option<String>,
    pub bing_api_endpoint: String,
    pub google_token_endpoint: Option<String>,
    pub google_inspection_endpoint: String,
}

impl SeoPushConfig {
    /// Safe defaults for tests and offline environments (no outbound requests).
    pub fn disabled(public_url: &str) -> Self {
        let public_url = public_url.trim_end_matches('/');
        Self {
            auto_submit: false,
            timeout_secs: 5,
            indexnow_enabled: false,
            indexnow_key: "disabled-test-key".to_string(),
            indexnow_endpoint: "http://127.0.0.1:9/indexnow".to_string(),
            indexnow_key_location: format!("{public_url}/indexnow-key.txt"),
            baidu_token: None,
            baidu_site: public_origin(public_url),
            baidu_endpoint: "http://127.0.0.1:9/baidu".to_string(),
            bing_api_key: None,
            bing_site_url: None,
            google_service_account_json: None,
            google_site_url: None,
            bing_api_endpoint: "http://127.0.0.1:9/bing".to_string(),
            google_token_endpoint: Some("http://127.0.0.1:9/google-token".to_string()),
            google_inspection_endpoint: "http://127.0.0.1:9/google-inspect".to_string(),
        }
    }

    pub fn active_channels(&self) -> Vec<&'static str> {
        let mut channels = Vec::new();
        if self.indexnow_enabled {
            channels.push("indexnow");
        }
        if self.baidu_token.is_some() {
            channels.push("baidu");
        }
        channels
    }
}

#[derive(Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub jwt_secret: String,
    pub jwt_ttl_hours: i64,
    pub allowed_origins: Vec<String>,
    pub upload_dir: PathBuf,
    pub max_upload_bytes: usize,
    pub tls_cert_path: Option<PathBuf>,
    pub tls_key_path: Option<PathBuf>,
    pub trust_proxy: bool,
    pub public_url: String,
    pub smtp: Option<SmtpConfig>,
    pub comment_captcha_required: bool,
    pub seo_push: SeoPushConfig,
    /// Built SPA index.html used to add a progressive client takeover to server-rendered pages.
    pub spa_index_file: Option<PathBuf>,
    pub index_check_interval_hours: u64,
    pub index_check_batch_size: u64,
    pub metrics_token: Option<String>,
    pub backup_remote_url: Option<String>,
    pub backup_remote_token: Option<String>,
    pub backup_interval_hours: u64,
    pub media_public_url: Option<String>,
    pub mailbox: MailboxConfig,
    pub inbound_smtp: InboundSmtpConfig,
    /// When true (and SMTP_HOST relay is not configured), outbound mail is delivered directly to
    /// each recipient domain's MX using Lettre. Cloud hosts that block outbound TCP/25 should keep
    /// this false and configure an authenticated SMTP relay instead.
    pub mail_direct_delivery: bool,
    /// Destination port for direct MX delivery. 25 in production; tests may point it at a mock MX.
    pub mail_direct_smtp_port: u16,
    /// Optional fixed host for direct delivery (testing or a controlled smart-host route).
    pub mail_direct_mx_override: Option<String>,
    /// Hostname used in EHLO/Message-ID and default sender addresses for the built-in mail system.
    pub mail_hostname: String,
    /// Default From header for system mail when no SMTP relay sender address is configured.
    pub mail_default_from: String,
    /// Public IPv4/IPv6 address of this mail server, used only to render concrete DNS guidance.
    /// Set `MAIL_PUBLIC_IP` in production; never used for routing decisions.
    pub mail_public_ip: Option<String>,
    /// Shared file where the API publishes admin-editable MTA settings for the bundled Postfix
    /// watcher. `None` disables file publishing (useful for tests and standalone API runs).
    pub mta_runtime_file: Option<PathBuf>,
    /// Optional one-time installation secret. When set, `/setup/install` requires it so a public
    /// fresh deployment cannot be claimed by the first visitor.
    pub setup_token: Option<String>,
}

fn public_origin(public_url: &str) -> String {
    let trimmed = public_url.trim_end_matches('/');
    match trimmed.find("://") {
        Some(scheme_end) => {
            let after_scheme = &trimmed[scheme_end + 3..];
            let authority_end = after_scheme.find('/').unwrap_or(after_scheme.len());
            format!(
                "{}{}",
                &trimmed[..scheme_end + 3],
                &after_scheme[..authority_end]
            )
        }
        None => trimmed.to_string(),
    }
}

fn smtp_sender_domain(from: &str) -> Option<String> {
    let after_at = from.rsplit_once('@')?.1;
    let candidate = after_at
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
        .collect::<String>();
    crate::utils::text::validate_mail_domain(&candidate).ok()
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let _ = dotenvy::dotenv();

        let host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = env::var("PORT")
            .unwrap_or_else(|_| "8888".to_string())
            .parse::<u16>()
            .context("PORT 必须是合法端口号")?;

        let database_url = env::var("DATABASE_URL")
            .context("缺少 DATABASE_URL，请参考 api/.env.example 创建 api/.env")?;

        let jwt_secret = env::var("JWT_SECRET").context("缺少 JWT_SECRET")?;
        let weak_placeholder = jwt_secret == "secret"
            || jwt_secret.to_ascii_lowercase().contains("replace-with")
            || jwt_secret.to_ascii_lowercase().contains("change-me");
        if jwt_secret.len() < 32 || weak_placeholder {
            bail!("JWT_SECRET 至少需要 32 个字符，且不能使用示例占位值或默认值 secret");
        }

        let jwt_ttl_hours = env::var("JWT_TTL_HOURS")
            .unwrap_or_else(|_| "72".to_string())
            .parse::<i64>()
            .context("JWT_TTL_HOURS 必须是整数")?;
        if !(1..=720).contains(&jwt_ttl_hours) {
            bail!("JWT_TTL_HOURS 必须在 1 到 720 之间");
        }

        let allowed_origins = env::var("ALLOWED_ORIGINS")
            .unwrap_or_else(|_| {
                "http://localhost:5173,http://127.0.0.1:5173,http://localhost:8080".to_string()
            })
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .collect();

        let upload_dir =
            PathBuf::from(env::var("UPLOAD_DIR").unwrap_or_else(|_| "./uploads".to_string()));
        let max_upload_mb = env::var("MAX_UPLOAD_MB")
            .unwrap_or_else(|_| "5".to_string())
            .parse::<usize>()
            .context("MAX_UPLOAD_MB 必须是整数")?;
        if !(1..=20).contains(&max_upload_mb) {
            bail!("MAX_UPLOAD_MB 必须在 1 到 20 之间");
        }

        let tls_cert_path = env::var("TLS_CERT_PATH")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from);
        let tls_key_path = env::var("TLS_KEY_PATH")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from);
        if tls_cert_path.is_some() != tls_key_path.is_some() {
            bail!("TLS_CERT_PATH 与 TLS_KEY_PATH 必须同时配置");
        }

        let trust_proxy = env::var("TRUST_PROXY")
            .unwrap_or_else(|_| "false".to_string())
            .parse::<bool>()
            .context("TRUST_PROXY 必须是 true 或 false")?;
        let public_url = env::var("PUBLIC_URL")
            .unwrap_or_else(|_| "http://localhost:8080".to_string())
            .trim_end_matches('/')
            .to_string();
        let comment_captcha_required = env::var("COMMENT_CAPTCHA")
            .unwrap_or_else(|_| "true".to_string())
            .parse::<bool>()
            .context("COMMENT_CAPTCHA 必须是 true 或 false")?;
        let spa_index_file = env::var("SPA_INDEX_FILE")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let index_check_interval_hours = env::var("INDEX_CHECK_INTERVAL_HOURS")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(24);
        let index_check_batch_size = env::var("INDEX_CHECK_BATCH_SIZE")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(20)
            .clamp(1, 100);
        let metrics_token = env::var("METRICS_TOKEN")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let backup_remote_url = env::var("BACKUP_REMOTE_URL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let backup_remote_token = env::var("BACKUP_REMOTE_TOKEN")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let backup_interval_hours = env::var("BACKUP_INTERVAL_HOURS")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(24);
        let media_public_url = env::var("MEDIA_PUBLIC_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty());
        let mta_runtime_file = env::var("MTA_RUNTIME_FILE")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let setup_token = env::var("SETUP_TOKEN")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let smtp = match env::var("SMTP_HOST")
            .ok()
            .filter(|value| !value.trim().is_empty())
        {
            Some(host) => Some(SmtpConfig {
                host,
                port: env::var("SMTP_PORT")
                    .unwrap_or_else(|_| "587".to_string())
                    .parse::<u16>()
                    .context("SMTP_PORT 必须是合法端口号")?,
                username: env::var("SMTP_USERNAME")
                    .ok()
                    .filter(|value| !value.is_empty()),
                password: env::var("SMTP_PASSWORD")
                    .ok()
                    .filter(|value| !value.is_empty()),
                from: env::var("SMTP_FROM")
                    .unwrap_or_else(|_| "Hhzx Blog <no-reply@localhost>".to_string()),
                starttls: env::var("SMTP_STARTTLS")
                    .unwrap_or_else(|_| "true".to_string())
                    .parse::<bool>()
                    .context("SMTP_STARTTLS 必须是 true 或 false")?,
            }),
            None => None,
        };

        let env_bool = |name: &str, default: bool| -> Result<bool> {
            match env::var(name) {
                Ok(value) => value
                    .trim()
                    .parse::<bool>()
                    .with_context(|| format!("{name} 必须是 true 或 false")),
                Err(_) => Ok(default),
            }
        };
        let mailbox_domain_raw = env::var("MAILBOX_DOMAIN")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                smtp.as_ref()
                    .and_then(|config| smtp_sender_domain(&config.from))
            })
            .unwrap_or_else(|| "hhzx.local".to_string());
        let mailbox_domain = crate::utils::text::validate_mail_domain(&mailbox_domain_raw)
            .map_err(|error| anyhow::anyhow!("MAILBOX_DOMAIN 配置错误：{error}"))?;
        let mailbox = MailboxConfig {
            domain: mailbox_domain,
            auto_assign: env_bool("MAILBOX_AUTO_ASSIGN", true)?,
        };
        let inbound_enabled = env_bool("INBOUND_SMTP_ENABLED", true)?;
        let inbound_bind = env::var("INBOUND_SMTP_BIND")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "127.0.0.1".to_string());
        if inbound_bind.parse::<std::net::IpAddr>().is_err() {
            bail!("INBOUND_SMTP_BIND 必须是合法的监听 IP 地址，例如 127.0.0.1 或 0.0.0.0");
        }
        let inbound_port = env::var("INBOUND_SMTP_PORT")
            .unwrap_or_else(|_| "2525".to_string())
            .parse::<u16>()
            .context("INBOUND_SMTP_PORT 必须是合法端口号")?;
        if inbound_port == 0 {
            bail!("INBOUND_SMTP_PORT 必须在 1 到 65535 之间");
        }
        let inbound_hostname = env::var("INBOUND_SMTP_HOSTNAME")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| mailbox.domain.clone());
        let inbound_hostname: String = inbound_hostname
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
            .take(253)
            .collect();
        let inbound_hostname = if inbound_hostname.is_empty() {
            "localhost".to_string()
        } else {
            inbound_hostname
        };
        let inbound_max_mb = env::var("INBOUND_SMTP_MAX_MESSAGE_MB")
            .unwrap_or_else(|_| "10".to_string())
            .parse::<usize>()
            .context("INBOUND_SMTP_MAX_MESSAGE_MB 必须是整数")?;
        if !(1..=50).contains(&inbound_max_mb) {
            bail!("INBOUND_SMTP_MAX_MESSAGE_MB 必须在 1 到 50 之间");
        }
        let inbound_max_recipients = env::var("INBOUND_SMTP_MAX_RECIPIENTS")
            .unwrap_or_else(|_| "25".to_string())
            .parse::<usize>()
            .context("INBOUND_SMTP_MAX_RECIPIENTS 必须是整数")?;
        if !(1..=100).contains(&inbound_max_recipients) {
            bail!("INBOUND_SMTP_MAX_RECIPIENTS 必须在 1 到 100 之间");
        }
        let inbound_timeout_secs = env::var("INBOUND_SMTP_TIMEOUT_SECS")
            .unwrap_or_else(|_| "60".to_string())
            .parse::<u64>()
            .context("INBOUND_SMTP_TIMEOUT_SECS 必须是整数")?;
        if !(10..=300).contains(&inbound_timeout_secs) {
            bail!("INBOUND_SMTP_TIMEOUT_SECS 必须在 10 到 300 之间");
        }
        let inbound_smtp = InboundSmtpConfig {
            enabled: inbound_enabled,
            bind: inbound_bind,
            port: inbound_port,
            hostname: inbound_hostname,
            max_message_bytes: inbound_max_mb * 1024 * 1024,
            max_recipients: inbound_max_recipients,
            timeout_secs: inbound_timeout_secs,
        };
        let mail_direct_delivery = env_bool("MAIL_DIRECT_DELIVERY", false)?;
        let mail_direct_smtp_port = env::var("MAIL_DIRECT_SMTP_PORT")
            .unwrap_or_else(|_| "25".to_string())
            .parse::<u16>()
            .context("MAIL_DIRECT_SMTP_PORT 必须是合法端口号")?;
        if mail_direct_smtp_port == 0 {
            bail!("MAIL_DIRECT_SMTP_PORT 必须在 1 到 65535 之间");
        }
        let mail_direct_mx_override = env::var("MAIL_DIRECT_MX_OVERRIDE")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let mail_hostname = env::var("MAIL_HOSTNAME")
            .ok()
            .map(|value| value.trim().trim_end_matches('.').to_ascii_lowercase())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| inbound_smtp.hostname.clone());
        let mail_default_from = env::var("MAIL_DEFAULT_FROM")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| format!("Hhzx Blog <no-reply@{}>", mailbox.domain));
        let mail_public_ip = env::var("MAIL_PUBLIC_IP")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(|value| {
                value
                    .parse::<std::net::IpAddr>()
                    .map(|address| address.to_string())
                    .map_err(|_| anyhow::anyhow!("MAIL_PUBLIC_IP 必须是合法的 IPv4 或 IPv6 地址"))
            })
            .transpose()?;
        let auto_submit = env_bool("SEO_AUTO_SUBMIT", true)?;
        let indexnow_enabled = env_bool("INDEXNOW_ENABLED", true)?;
        let indexnow_key = match env::var("INDEXNOW_KEY")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        {
            Some(key) => {
                if !(8..=128).contains(&key.len())
                    || !key
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
                {
                    bail!("INDEXNOW_KEY 必须是 8-128 位字母、数字或短横线");
                }
                key
            }
            None => {
                // Stable per installation without requiring an extra mandatory env variable.
                let digest =
                    Sha256::digest(format!("hhzx-indexnow:{jwt_secret}:{public_url}").as_bytes());
                let hex = digest
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>();
                hex[..32].to_string()
            }
        };
        let indexnow_endpoint = env::var("INDEXNOW_ENDPOINT")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "https://api.indexnow.org/indexnow".to_string());
        if !indexnow_endpoint.starts_with("http://") && !indexnow_endpoint.starts_with("https://") {
            bail!("INDEXNOW_ENDPOINT 必须是 http(s) 地址");
        }
        let indexnow_key_location = env::var("INDEXNOW_KEY_LOCATION")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| format!("{public_url}/indexnow-key.txt"));
        let baidu_token = env::var("BAIDU_PUSH_TOKEN")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let baidu_site = env::var("BAIDU_PUSH_SITE")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| public_origin(&public_url));
        let baidu_endpoint = env::var("BAIDU_PUSH_ENDPOINT")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "http://data.zz.baidu.com/urls".to_string());
        if baidu_token.is_some()
            && !baidu_endpoint.starts_with("http://")
            && !baidu_endpoint.starts_with("https://")
        {
            bail!("BAIDU_PUSH_ENDPOINT 必须是 http(s) 地址");
        }
        let timeout_secs = env::var("SEO_PUSH_TIMEOUT_SECS")
            .unwrap_or_else(|_| "8".to_string())
            .parse::<u64>()
            .context("SEO_PUSH_TIMEOUT_SECS 必须是整数")?;
        if !(2..=30).contains(&timeout_secs) {
            bail!("SEO_PUSH_TIMEOUT_SECS 必须在 2 到 30 之间");
        }
        let seo_push =
            SeoPushConfig {
                auto_submit,
                timeout_secs,
                indexnow_enabled,
                indexnow_key,
                indexnow_endpoint,
                indexnow_key_location,
                baidu_token,
                baidu_site,
                baidu_endpoint,
                bing_api_key: env::var("BING_WEBMASTER_API_KEY")
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty()),
                bing_site_url: env::var("BING_SITE_URL")
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty()),
                google_service_account_json: {
                    let inline = env::var("GOOGLE_SERVICE_ACCOUNT_JSON")
                        .ok()
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty());
                    if inline.is_some() {
                        inline
                    } else if let Some(path) = env::var("GOOGLE_SERVICE_ACCOUNT_FILE")
                        .ok()
                        .map(|value| value.trim().to_string())
                        .filter(|value| !value.is_empty())
                    {
                        Some(std::fs::read_to_string(&path).with_context(|| {
                            format!("无法读取 GOOGLE_SERVICE_ACCOUNT_FILE: {path}")
                        })?)
                    } else {
                        None
                    }
                },
                google_site_url: env::var("GOOGLE_SITE_URL")
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty()),
                bing_api_endpoint: env::var("BING_WEBMASTER_API_ENDPOINT")
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| {
                        "https://ssl.bing.com/webmaster/api.svc/json/GetUrlInfo".to_string()
                    }),
                google_token_endpoint: env::var("GOOGLE_OAUTH_TOKEN_ENDPOINT")
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty()),
                google_inspection_endpoint: env::var("GOOGLE_INSPECTION_ENDPOINT")
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| {
                        "https://searchconsole.googleapis.com/v1/urlInspection/index:inspect"
                            .to_string()
                    }),
            };

        Ok(Self {
            host,
            port,
            database_url,
            jwt_secret,
            jwt_ttl_hours,
            allowed_origins,
            upload_dir,
            max_upload_bytes: max_upload_mb * 1024 * 1024,
            tls_cert_path,
            tls_key_path,
            trust_proxy,
            public_url,
            smtp,
            comment_captcha_required,
            seo_push,
            spa_index_file,
            index_check_interval_hours,
            index_check_batch_size,
            metrics_token,
            backup_remote_url,
            backup_remote_token,
            backup_interval_hours,
            media_public_url,
            mailbox,
            inbound_smtp,
            mail_direct_delivery,
            mail_direct_smtp_port,
            mail_direct_mx_override,
            mail_hostname,
            mail_default_from,
            mail_public_ip,
            mta_runtime_file,
            setup_token,
        })
    }

    pub fn bind_addr(&self) -> Result<SocketAddr> {
        format!("{}:{}", self.host, self.port)
            .parse()
            .with_context(|| format!("无法解析监听地址 {}:{}", self.host, self.port))
    }
}
