//! User-facing mail delivery built on Lettre and DNS MX resolution.
//!
//! * Local recipients are delivered directly into `mail_messages` (same database, no external MTA).
//! * External recipients are sent through an authenticated SMTP relay when configured, or delivered
//!   directly to the recipient domain's MX on port 25 (Lettre + hickory-resolver).
//! * Every message is recorded in `mail_sent_messages` so the webmail UI has a real Sent folder and
//!   failed deliveries can be retried by the background worker.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use chrono::Duration as ChronoDuration;
use hickory_resolver::TokioResolver;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, MultiPart},
    transport::smtp::{
        authentication::Credentials,
        client::{Tls, TlsParameters},
    },
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter,
    QueryOrder, QuerySelect, Set,
};

use crate::{
    entity::{mail_messages, mail_sent_messages, mailboxes},
    error::{AppError, AppResult},
    services::{
        mail::{html_escape, is_permanent_bounce, next_retry_time},
        mailboxes as mailbox_service,
    },
    state::AppState,
    utils::{now, text::markdown_excerpt},
};

static SENT_DELIVERY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_OUTBOX: &str = "outbox";
pub const STATUS_SENT: &str = "sent";
pub const STATUS_FAILED: &str = "failed";
pub const STATUS_BOUNCED: &str = "bounced";

pub fn delivery_mode(state: &AppState) -> &'static str {
    if state.config.smtp.is_some() {
        "relay"
    } else if state.config.mail_direct_delivery {
        "direct"
    } else {
        "outbox"
    }
}

pub fn delivery_available(state: &AppState) -> bool {
    state.config.smtp.is_some() || state.config.mail_direct_delivery
}

pub fn delivery_mode_description(mode: &str) -> &'static str {
    match mode {
        "relay" => "已配置的 SMTP 中继（Lettre）",
        "direct" => "Lettre 直投收件域 MX",
        _ => "仅写入发件记录（未配置外发通道）",
    }
}

pub fn plain_text_to_html(text: &str) -> String {
    let escaped = html_escape(text)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "<br>\n");
    format!(
        "<div style=\"font-family:system-ui,-apple-system,'Segoe UI',sans-serif;font-size:15px;line-height:1.75;color:#222\">{escaped}</div>"
    )
}

fn normalize_recipient(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest("收件人地址不能为空".to_string()));
    }
    if trimmed.chars().count() > 320 {
        return Err(AppError::BadRequest("收件人地址过长".to_string()));
    }
    let mailbox: Mailbox = trimmed
        .parse()
        .map_err(|_| AppError::BadRequest(format!("邮箱地址格式不正确：{trimmed}")))?;
    let address = mailbox.email.to_string().to_ascii_lowercase();
    let (local, domain) = address
        .rsplit_once('@')
        .ok_or_else(|| AppError::BadRequest(format!("邮箱地址格式不正确：{trimmed}")))?;
    if local.is_empty() || domain.is_empty() || !domain.contains('.') {
        return Err(AppError::BadRequest(format!(
            "邮箱地址格式不正确：{trimmed}"
        )));
    }
    Ok(address)
}

pub fn validate_recipients(
    to: &[String],
    cc: &[String],
    bcc: &[String],
) -> AppResult<(Vec<String>, Vec<String>, Vec<String>)> {
    let normalize_list = |items: &[String]| -> AppResult<Vec<String>> {
        items
            .iter()
            .map(|item| item.trim())
            .filter(|item| !item.is_empty())
            .map(normalize_recipient)
            .collect()
    };
    let to = normalize_list(to)?;
    let cc = normalize_list(cc)?;
    let bcc = normalize_list(bcc)?;
    if to.is_empty() {
        return Err(AppError::BadRequest("至少需要填写一个收件人".to_string()));
    }
    let total = to.len() + cc.len() + bcc.len();
    if total > 50 {
        return Err(AppError::BadRequest("单封邮件最多 50 个收件人".to_string()));
    }
    let mut seen = std::collections::HashSet::new();
    let dedupe =
        |items: Vec<String>, seen: &mut std::collections::HashSet<String>| -> Vec<String> {
            items
                .into_iter()
                .filter(|address| seen.insert(address.clone()))
                .collect()
        };
    let to = dedupe(to, &mut seen);
    let cc = dedupe(cc, &mut seen);
    let bcc = dedupe(bcc, &mut seen);
    Ok((to, cc, bcc))
}

pub fn validate_subject(raw: &str) -> AppResult<String> {
    let subject = raw.trim();
    if subject.chars().count() > 200 {
        return Err(AppError::BadRequest(
            "邮件主题不能超过 200 个字符".to_string(),
        ));
    }
    if subject
        .chars()
        .any(|character| character == '\r' || character == '\n')
    {
        return Err(AppError::BadRequest("邮件主题不能包含换行".to_string()));
    }
    Ok(if subject.is_empty() {
        "（无主题）".to_string()
    } else {
        subject.to_string()
    })
}

pub fn validate_body(raw: &str) -> AppResult<String> {
    let body = raw.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest("邮件正文不能为空".to_string()));
    }
    if trimmed.chars().count() > 200_000 {
        return Err(AppError::BadRequest(
            "邮件正文不能超过 20 万字符".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn recipient_lists(
    row: &mail_sent_messages::Model,
) -> AppResult<(Vec<String>, Vec<String>, Vec<String>)> {
    let parse = |value: &str| -> AppResult<Vec<String>> {
        serde_json::from_str::<Vec<String>>(value)
            .map_err(|_| AppError::Internal(anyhow::anyhow!("发件记录收件人列表损坏")))
    };
    Ok((
        parse(&row.to_emails)?,
        parse(&row.cc_emails)?,
        parse(&row.bcc_emails)?,
    ))
}

struct MessageParts<'a> {
    from_name: Option<&'a str>,
    from_email: &'a str,
    to: &'a [String],
    cc: &'a [String],
    bcc: &'a [String],
    subject: &'a str,
    body_text: &'a str,
    body_html: &'a str,
    message_id: &'a str,
}

fn build_message(parts: &MessageParts<'_>) -> AppResult<Message> {
    let from_address = parts
        .from_email
        .parse()
        .map_err(|_| AppError::BadRequest("发件邮箱格式不正确".to_string()))?;
    let from = Mailbox::new(
        parts
            .from_name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned),
        from_address,
    );
    let mut builder = Message::builder()
        .from(from)
        .subject(parts.subject)
        .message_id(Some(parts.message_id.to_string()))
        .date_now();
    for address in parts.to {
        let mailbox: Mailbox = address
            .parse()
            .map_err(|_| AppError::BadRequest(format!("收件人格式不正确：{address}")))?;
        builder = builder.to(mailbox);
    }
    for address in parts.cc {
        let mailbox: Mailbox = address
            .parse()
            .map_err(|_| AppError::BadRequest(format!("抄送地址格式不正确：{address}")))?;
        builder = builder.cc(mailbox);
    }
    for address in parts.bcc {
        let mailbox: Mailbox = address
            .parse()
            .map_err(|_| AppError::BadRequest(format!("密送地址格式不正确：{address}")))?;
        builder = builder.bcc(mailbox);
    }
    builder
        .multipart(MultiPart::alternative_plain_html(
            parts.body_text.to_string(),
            parts.body_html.to_string(),
        ))
        .map_err(|error| AppError::Internal(anyhow::anyhow!("构造邮件失败: {error}")))
}

async fn is_local_domain<C: ConnectionTrait>(
    db: &C,
    domain: &str,
    mailbox_policy_domain: &str,
) -> AppResult<bool> {
    if domain.eq_ignore_ascii_case(mailbox_policy_domain) {
        return Ok(true);
    }
    Ok(mailboxes::Entity::find()
        .filter(mailboxes::Column::Domain.eq(domain.to_ascii_lowercase()))
        .one(db)
        .await?
        .is_some())
}

async fn deliver_local_copies(
    state: &AppState,
    row: &mail_sent_messages::Model,
    to: &[String],
    cc: &[String],
    bcc: &[String],
) -> AppResult<Vec<String>> {
    let all_recipients = to.iter().chain(cc).chain(bcc).cloned().collect::<Vec<_>>();
    let policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    let timestamp = now();
    let preview = markdown_excerpt(&row.body_text, 280);
    let mut external = Vec::new();
    let mut missing_local = Vec::new();
    for address in all_recipients {
        let Some((_, domain)) = address.rsplit_once('@') else {
            continue;
        };
        if let Some(target) = mailbox_service::find_active_by_address(&state.db, &address).await? {
            mail_messages::ActiveModel {
                id: sea_orm::NotSet,
                mailbox_id: Set(target.id),
                message_id: Set(row.message_id.clone()),
                sender: Set(row.from_email.clone()),
                from_name: Set(row.from_name.clone()),
                from_email: Set(row.from_email.clone()),
                to_email: Set(address.clone()),
                subject: Set(row.subject.clone()),
                preview: Set(preview.clone()),
                body_text: Set(row.body_text.clone()),
                body_html: Set(row.body_html.clone()),
                size_bytes: Set(
                    (row.body_text.len() + row.body_html.as_deref().unwrap_or("").len()) as i64,
                ),
                remote_addr: Set(Some("webmail:local".to_string())),
                read_at: Set(None),
                received_at: Set(Some(timestamp)),
            }
            .insert(&state.db)
            .await?;
        } else if is_local_domain(&state.db, domain, &policy.domain).await? {
            missing_local.push(address);
        } else {
            external.push(address);
        }
    }
    if !missing_local.is_empty() {
        return Err(AppError::BadRequest(format!(
            "本地收件箱不存在或已停用：{}",
            missing_local.join(", ")
        )));
    }
    Ok(external)
}

async fn build_transport(state: &AppState) -> Result<AsyncSmtpTransport<Tokio1Executor>, String> {
    let smtp = state
        .config
        .smtp
        .as_ref()
        .ok_or_else(|| "未配置 SMTP 中继".to_string())?;
    let mut builder = if smtp.starttls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp.host)
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp.host)
    }
    .map_err(|error| format!("SMTP 中继配置错误：{error}"))?
    .port(smtp.port)
    .timeout(Some(Duration::from_secs(20)));
    if let (Some(username), Some(password)) = (&smtp.username, &smtp.password) {
        builder = builder.credentials(Credentials::new(username.clone(), password.clone()));
    }
    Ok(builder.build())
}

async fn resolve_mx_hosts(state: &AppState, domain: &str) -> Result<Vec<String>, String> {
    if let Some(host) = state.config.mail_direct_mx_override.as_deref() {
        return Ok(vec![host.to_string()]);
    }
    let resolver = TokioResolver::builder_tokio()
        .map_err(|error| format!("DNS 解析器初始化失败：{error}"))?
        .build();
    match resolver.mx_lookup(domain).await {
        Ok(records) => {
            let mut weighted: Vec<(u16, String)> = records
                .iter()
                .map(|record| {
                    (
                        record.preference(),
                        record
                            .exchange()
                            .to_utf8()
                            .trim_end_matches('.')
                            .to_string(),
                    )
                })
                .filter(|(_, host)| !host.is_empty())
                .collect();
            weighted.sort_by_key(|(preference, _)| *preference);
            if weighted.is_empty() {
                Ok(vec![domain.to_string()])
            } else {
                Ok(weighted.into_iter().map(|(_, host)| host).collect())
            }
        }
        Err(_) => {
            // RFC 5321 implicit MX fallback: if no MX exists, try the domain itself.
            Ok(vec![domain.to_string()])
        }
    }
}

async fn send_direct_mx(
    state: &AppState,
    from: &str,
    recipients: &[String],
    raw: &[u8],
) -> Result<(), String> {
    let from_address = from
        .parse::<lettre::Address>()
        .map_err(|_| "发件地址无效".to_string())?;
    let mut mx_cache: HashMap<String, Vec<String>> = HashMap::new();
    let deadline = Instant::now() + Duration::from_secs(8);
    for recipient in recipients {
        let domain = recipient
            .rsplit_once('@')
            .map(|(_, domain)| domain.to_ascii_lowercase())
            .ok_or_else(|| format!("收件地址无效：{recipient}"))?;
        let hosts = if let Some(hosts) = mx_cache.get(&domain) {
            hosts.clone()
        } else {
            let hosts = resolve_mx_hosts(state, &domain).await?;
            mx_cache.insert(domain.clone(), hosts.clone());
            hosts
        };
        let recipient_address = recipient
            .parse::<lettre::Address>()
            .map_err(|_| format!("收件地址无效：{recipient}"))?;
        let envelope =
            lettre::address::Envelope::new(Some(from_address.clone()), vec![recipient_address])
                .map_err(|error| format!("构造投递信封失败：{error}"))?;
        let mut last_error = String::from("收件域没有可用的 MX 主机");
        let mut delivered = false;
        for host in hosts {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                last_error = "直投总时限（8 秒）已到".to_string();
                break;
            }
            let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host)
                .port(state.config.mail_direct_smtp_port)
                .timeout(Some(remaining.min(Duration::from_secs(4))));
            if let Ok(parameters) = TlsParameters::new(host.clone()) {
                builder = builder.tls(Tls::Opportunistic(parameters));
            }
            let transport = builder.build();
            match transport.send_raw(&envelope, raw).await {
                Ok(_) => {
                    delivered = true;
                    break;
                }
                Err(error) => {
                    last_error = format!("{host}：{error}");
                }
            }
        }
        if !delivered {
            return Err(format!("直投 {recipient} 失败（{last_error}）"));
        }
    }
    Ok(())
}

/// Deliver already-formatted RFC 5322 bytes to external recipients using the configured relay or
/// direct MX transport. Local recipients must be removed by the caller.
pub async fn deliver_raw_external(
    state: &AppState,
    from: &str,
    recipients: &[String],
    raw: &[u8],
) -> Result<(), String> {
    if recipients.is_empty() {
        return Ok(());
    }
    if state.config.smtp.is_some() {
        let transport = build_transport(state).await?;
        let from_address = from
            .parse::<lettre::Address>()
            .map_err(|_| "发件地址无效".to_string())?;
        let to_addresses = recipients
            .iter()
            .map(|address| {
                address
                    .parse::<lettre::Address>()
                    .map_err(|_| format!("收件地址无效：{address}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let envelope = lettre::address::Envelope::new(Some(from_address), to_addresses)
            .map_err(|error| format!("构造投递信封失败：{error}"))?;
        return transport
            .send_raw(&envelope, raw)
            .await
            .map(|_| ())
            .map_err(|error| format!("SMTP 中继投递失败：{error}"));
    }
    if state.config.mail_direct_delivery {
        return send_direct_mx(state, from, recipients, raw).await;
    }
    Err("OUTBOX_ONLY".to_string())
}

pub struct NewUserMail {
    pub from_name: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body_text: String,
}

/// Queue a user-composed message in the Sent folder and immediately attempt delivery.
pub async fn queue_and_send_user_mail(
    state: &AppState,
    mailbox: &mailboxes::Model,
    mail: NewUserMail,
) -> AppResult<mail_sent_messages::Model> {
    if mailbox.status != mailbox_service::STATUS_ACTIVE {
        return Err(AppError::Forbidden("当前邮箱已停用，无法发信".to_string()));
    }
    let body_html = plain_text_to_html(&mail.body_text);
    let message_id = format!(
        "<{}.{}@{}>",
        chrono::Utc::now().timestamp_millis(),
        nanoid::nanoid!(16),
        state.config.mail_hostname
    );
    let timestamp = now();
    let inserted = mail_sent_messages::ActiveModel {
        id: sea_orm::NotSet,
        mailbox_id: Set(mailbox.id),
        from_email: Set(mailbox.address.clone()),
        from_name: Set(mail.from_name),
        to_emails: Set(serde_json::to_string(&mail.to).unwrap_or_else(|_| "[]".to_string())),
        cc_emails: Set(serde_json::to_string(&mail.cc).unwrap_or_else(|_| "[]".to_string())),
        bcc_emails: Set(serde_json::to_string(&mail.bcc).unwrap_or_else(|_| "[]".to_string())),
        subject: Set(mail.subject),
        body_text: Set(mail.body_text),
        body_html: Set(Some(body_html)),
        message_id: Set(Some(message_id)),
        status: Set(STATUS_PENDING.to_string()),
        error: Set(None),
        attempts: Set(0),
        max_attempts: Set(5),
        next_attempt_at: Set(Some(timestamp)),
        last_attempt_at: Set(None),
        sent_at: Set(None),
        local_delivered: Set(false),
        created_at: Set(Some(timestamp)),
    }
    .insert(&state.db)
    .await?;
    deliver_sent_message(state, inserted.id).await
}

pub async fn deliver_sent_message(
    state: &AppState,
    id: i64,
) -> AppResult<mail_sent_messages::Model> {
    let _guard = SENT_DELIVERY_LOCK.lock().await;
    let row = mail_sent_messages::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("发件记录不存在".to_string()))?;
    if row.status == STATUS_SENT || row.status == STATUS_BOUNCED {
        return Ok(row);
    }
    let (to, cc, bcc) = recipient_lists(&row)?;
    let timestamp = now();
    let mut local_delivered = row.local_delivered;
    let mut external = Vec::new();
    let mut missing_local_error: Option<String> = None;
    if !local_delivered {
        match deliver_local_copies(state, &row, &to, &cc, &bcc).await {
            Ok(external_recipients) => {
                external = external_recipients;
                local_delivered = true;
            }
            Err(AppError::BadRequest(message)) => {
                // Local and external recipients are independent. Deliver external recipients if any,
                // but keep the missing local mailbox as a permanent bounce for the sender.
                let policy =
                    mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
                let all = to
                    .iter()
                    .chain(&cc)
                    .chain(&bcc)
                    .cloned()
                    .collect::<Vec<_>>();
                for address in all {
                    if let Some((_, domain)) = address.rsplit_once('@')
                        && !is_local_domain(&state.db, domain, &policy.domain).await?
                    {
                        external.push(address);
                    }
                }
                missing_local_error = Some(message);
                local_delivered = true;
            }
            Err(error) => return Err(error),
        }
    } else {
        let policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
        for address in to.iter().chain(&cc).chain(&bcc) {
            if let Some((_, domain)) = address.rsplit_once('@')
                && !is_local_domain(&state.db, domain, &policy.domain).await?
            {
                external.push(address.clone());
            }
        }
    }

    let mut active = row.clone().into_active_model();
    active.local_delivered = Set(local_delivered);
    active.last_attempt_at = Set(Some(timestamp));

    if let Some(message) = missing_local_error {
        active.status = Set(STATUS_BOUNCED.to_string());
        active.error = Set(Some(message.chars().take(2000).collect()));
        active.next_attempt_at = Set(None);
        active.attempts = Set(row.attempts.saturating_add(1));
        return Ok(active.update(&state.db).await?);
    }

    if external.is_empty() {
        active.status = Set(STATUS_SENT.to_string());
        active.error = Set(None);
        active.next_attempt_at = Set(None);
        active.attempts = Set(row.attempts.saturating_add(1));
        active.sent_at = Set(Some(timestamp));
        return Ok(active.update(&state.db).await?);
    }

    if !delivery_available(state) {
        active.status = Set(STATUS_OUTBOX.to_string());
        active.error = Set(None);
        active.next_attempt_at = Set(Some(timestamp));
        active.local_delivered = Set(local_delivered);
        return Ok(active.update(&state.db).await?);
    }

    let message = build_message(&MessageParts {
        from_name: row.from_name.as_deref(),
        from_email: &row.from_email,
        to: &to,
        cc: &cc,
        bcc: &bcc,
        subject: &row.subject,
        body_text: &row.body_text,
        body_html: row.body_html.as_deref().unwrap_or(""),
        message_id: row.message_id.as_deref().unwrap_or("<missing@localhost>"),
    })?;
    let raw = message.formatted();
    let delivery = deliver_raw_external(state, &row.from_email, &external, raw.as_ref()).await;
    let attempts = row.attempts.saturating_add(1);
    match delivery {
        Ok(()) => {
            active.status = Set(STATUS_SENT.to_string());
            active.error = Set(None);
            active.next_attempt_at = Set(None);
            active.attempts = Set(attempts);
            active.sent_at = Set(Some(timestamp));
        }
        Err(error) => {
            let permanent = is_permanent_bounce(&error);
            active.status = Set(if permanent {
                STATUS_BOUNCED.to_string()
            } else {
                STATUS_FAILED.to_string()
            });
            active.error = Set(Some(error.chars().take(2000).collect()));
            active.attempts = Set(attempts);
            active.next_attempt_at = Set(if !permanent && attempts < row.max_attempts {
                Some(next_retry_time(attempts))
            } else {
                None
            });
        }
    }
    Ok(active.update(&state.db).await?)
}

pub async fn retry_sent_now(state: &AppState, id: i64) -> AppResult<mail_sent_messages::Model> {
    let row = mail_sent_messages::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("发件记录不存在".to_string()))?;
    if row.status == STATUS_SENT {
        return Err(AppError::BadRequest("该邮件已发送".to_string()));
    }
    if row.status == STATUS_BOUNCED {
        return Err(AppError::BadRequest(
            "该邮件已永久退信，不能重试".to_string(),
        ));
    }
    if !delivery_available(state) {
        return Err(AppError::BadRequest(
            "尚未配置外发通道（SMTP 中继或 MX 直投）".to_string(),
        ));
    }
    let mut active = row.into_active_model();
    active.status = Set(STATUS_PENDING.to_string());
    active.next_attempt_at = Set(Some(now()));
    active.error = Set(None);
    active.max_attempts = Set(8);
    let updated = active.update(&state.db).await?;
    deliver_sent_message(state, updated.id).await
}

pub async fn retry_due_sent(state: &AppState, limit: usize) -> AppResult<usize> {
    if !delivery_available(state) {
        return Ok(0);
    }
    let timestamp = now();
    let rows = mail_sent_messages::Entity::find()
        .filter(mail_sent_messages::Column::Status.is_in([
            STATUS_PENDING,
            STATUS_FAILED,
            STATUS_OUTBOX,
        ]))
        .filter(mail_sent_messages::Column::Attempts.lt(8))
        .filter(
            sea_orm::Condition::any()
                .add(mail_sent_messages::Column::NextAttemptAt.is_null())
                .add(mail_sent_messages::Column::NextAttemptAt.lte(timestamp)),
        )
        .order_by_asc(mail_sent_messages::Column::Id)
        .limit(limit as u64)
        .all(&state.db)
        .await?;
    let mut attempted = 0;
    for row in rows {
        if row.attempts >= row.max_attempts {
            continue;
        }
        if deliver_sent_message(state, row.id).await.is_ok() {
            attempted += 1;
        }
    }
    Ok(attempted)
}

pub fn retry_delay_minutes(attempts: i32) -> i64 {
    let minutes = 5_i64.saturating_mul(2_i64.saturating_pow(attempts.clamp(0, 8) as u32));
    minutes.min(ChronoDuration::hours(24).num_minutes())
}

#[cfg(test)]
mod tests {
    use super::{validate_body, validate_recipients, validate_subject};

    #[test]
    fn recipient_validation_normalizes_dedupes_and_rejects_empty_to() {
        let (to, cc, bcc) = validate_recipients(
            &["Alice <Alice@Example.COM>".to_string()],
            &[
                "alice@example.com".to_string(),
                "bob@example.org".to_string(),
            ],
            &["carol@example.net".to_string()],
        )
        .unwrap();
        assert_eq!(to, vec!["alice@example.com"]);
        assert_eq!(cc, vec!["bob@example.org"]);
        assert_eq!(bcc, vec!["carol@example.net"]);
        assert!(validate_recipients(&[], &[], &[]).is_err());
        assert!(validate_recipients(&["not-an-email".to_string()], &[], &[]).is_err());
    }

    #[test]
    fn subject_and_body_limits_are_enforced() {
        assert_eq!(validate_subject("  ").unwrap(), "（无主题）");
        assert!(validate_subject("hello\r\nBcc: evil@example.com").is_err());
        assert!(validate_body(" \n ").is_err());
        assert_eq!(validate_body(" line1\r\nline2 ").unwrap(), "line1\nline2");
    }
}
