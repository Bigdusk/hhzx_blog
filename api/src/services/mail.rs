use chrono::Duration;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, MultiPart, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, IntoActiveModel,
    QueryFilter, QueryOrder, QuerySelect, Set,
};

use crate::{
    entity::{email_outbox, email_tokens, subscribers, user},
    error::{AppError, AppResult},
    services::{
        analytics::{hash_token, new_token},
        mail_settings,
    },
    state::AppState,
    utils::now,
};

/// Serializes manual retries inside one process so two clicks cannot send the same row twice.
static OUTBOX_RETRY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) fn is_permanent_bounce(error: &str) -> bool {
    let lower = error.to_lowercase();
    lower.contains("permanent failure")
        || lower.contains("mailbox unavailable")
        || lower.contains("user unknown")
        || lower.contains("does not exist")
        || ["550 ", "551 ", "552 ", "553 ", "554 "]
            .iter()
            .any(|code| lower.contains(code))
}

pub(crate) fn next_retry_time(attempts: i32) -> chrono::NaiveDateTime {
    let exponent = attempts.saturating_sub(1).clamp(0, 7) as u32;
    let minutes = (5_i64 * 2_i64.pow(exponent)).min(1440);
    now() + Duration::minutes(minutes)
}

async fn suppress_bounced_subscriber(state: &AppState, email: &str) {
    let _ = subscribers::Entity::update_many()
        .col_expr(
            subscribers::Column::Status,
            sea_orm::sea_query::Expr::value("bounced"),
        )
        .filter(subscribers::Column::Email.eq(email))
        .filter(subscribers::Column::Status.eq("confirmed"))
        .exec(&state.db)
        .await;
}

async fn attempt_smtp(
    state: &AppState,
    to_email: &str,
    subject: &str,
    body_text: &str,
    body_html: Option<&str>,
) -> AppResult<(String, Option<String>)> {
    let runtime = mail_settings::load_runtime(&state.db, &state.config).await?;
    if runtime.mode() == "relay" {
        let smtp = runtime.relay.as_ref().ok_or_else(|| {
            AppError::Internal(anyhow::anyhow!("外发模式为中继，但未配置中继主机"))
        })?;
        let from = smtp
            .from
            .parse::<Mailbox>()
            .map_err(|error| AppError::Internal(anyhow::anyhow!("SMTP_FROM 格式错误: {error}")))?;
        let to = to_email
            .parse::<Mailbox>()
            .map_err(|error| AppError::BadRequest(format!("收件人邮箱格式错误: {error}")))?;
        let builder = Message::builder().from(from).to(to).subject(subject);
        let message = if let Some(html) = body_html {
            builder
                .multipart(MultiPart::alternative_plain_html(
                    body_text.to_string(),
                    html.to_string(),
                ))
                .map_err(|error| AppError::Internal(anyhow::anyhow!("构造邮件失败: {error}")))?
        } else {
            builder
                .header(ContentType::TEXT_PLAIN)
                .body(body_text.to_string())
                .map_err(|error| AppError::Internal(anyhow::anyhow!("构造邮件失败: {error}")))?
        };

        let mut transport_builder = if smtp.starttls {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp.host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp.host)
        }
        .map_err(|error| AppError::Internal(anyhow::anyhow!("连接 SMTP 配置失败: {error}")))?
        .port(smtp.port);
        if let (Some(username), Some(password)) = (&smtp.username, &smtp.password) {
            transport_builder =
                transport_builder.credentials(Credentials::new(username.clone(), password.clone()));
        }
        let transport = transport_builder.build();
        return match transport.send(message).await {
            Ok(_) => Ok(("sent".to_string(), None)),
            Err(error) => {
                tracing::error!(error = %error, to = to_email, "SMTP 发送失败，邮件已保留在发件箱记录中");
                let text = error.to_string();
                let status = if is_permanent_bounce(&text) {
                    "bounced"
                } else {
                    "failed"
                };
                Ok((status.to_string(), Some(text)))
            }
        };
    }
    if runtime.mode() == "direct" {
        let from = runtime.default_from.parse::<Mailbox>().map_err(|error| {
            AppError::Internal(anyhow::anyhow!("MAIL_DEFAULT_FROM 格式错误: {error}"))
        })?;
        let to = to_email
            .parse::<Mailbox>()
            .map_err(|error| AppError::BadRequest(format!("收件人邮箱格式错误: {error}")))?;
        let builder = Message::builder().from(from).to(to).subject(subject);
        let message = if let Some(html) = body_html {
            builder
                .multipart(MultiPart::alternative_plain_html(
                    body_text.to_string(),
                    html.to_string(),
                ))
                .map_err(|error| AppError::Internal(anyhow::anyhow!("构造邮件失败: {error}")))?
        } else {
            builder
                .header(ContentType::TEXT_PLAIN)
                .body(body_text.to_string())
                .map_err(|error| AppError::Internal(anyhow::anyhow!("构造邮件失败: {error}")))?
        };
        let envelope = message.envelope();
        let from_address = envelope
            .from()
            .map(|address| address.to_string())
            .unwrap_or_default();
        let recipients = envelope
            .to()
            .iter()
            .map(|address| address.to_string())
            .collect::<Vec<_>>();
        let raw = message.formatted();
        return match crate::services::outbound_mail::deliver_raw_external(
            state,
            &from_address,
            &recipients,
            raw.as_ref(),
        )
        .await
        {
            Ok(()) => Ok(("sent".to_string(), None)),
            Err(error) => {
                tracing::error!(error = %error, to = to_email, "Lettre MX 直投失败，邮件保留在发件箱");
                let status = if is_permanent_bounce(&error) {
                    "bounced"
                } else {
                    "failed"
                };
                Ok((status.to_string(), Some(error.chars().take(2000).collect())))
            }
        };
    }
    // Never print transactional bodies here: verification/reset messages contain one-time tokens.
    tracing::info!(
        to = to_email,
        subject = subject,
        "邮件未配置 SMTP，写入 outbox 模式（正文不回显到日志）"
    );
    Ok(("outbox".to_string(), None))
}

async fn deliver(
    state: &AppState,
    to_email: &str,
    subject: &str,
    body_text: &str,
    body_html: Option<&str>,
) -> AppResult<()> {
    let timestamp = now();
    let (status, error_message) =
        attempt_smtp(state, to_email, subject, body_text, body_html).await?;
    let runtime = mail_settings::load_runtime(&state.db, &state.config).await?;
    let attempted = runtime.delivery_available();
    let attempts = if attempted { 1 } else { 0 };
    let next_attempt_at = if status == "failed" {
        Some(next_retry_time(attempts))
    } else {
        None
    };
    let is_bounced = status == "bounced";
    email_outbox::ActiveModel {
        id: sea_orm::NotSet,
        to_email: Set(to_email.to_string()),
        subject: Set(subject.to_string()),
        body_text: Set(body_text.to_string()),
        body_html: Set(body_html.map(ToOwned::to_owned)),
        status: Set(status),
        error: Set(error_message),
        created_at: Set(Some(timestamp)),
        attempts: Set(attempts),
        max_attempts: Set(5),
        next_attempt_at: Set(next_attempt_at),
        last_attempt_at: Set(if attempted { Some(timestamp) } else { None }),
        bounced_at: Set(if is_bounced { Some(timestamp) } else { None }),
    }
    .insert(&state.db)
    .await?;
    if is_bounced {
        suppress_bounced_subscriber(state, to_email).await;
    }
    Ok(())
}

/// Retries an unsent outbox row in place, preserving its id and original creation time.
/// Callers must return BadRequest before invoking this when SMTP is not configured.
pub async fn retry_outbox_email(state: &AppState, id: i64) -> AppResult<email_outbox::Model> {
    let _guard = OUTBOX_RETRY_LOCK.lock().await;
    let row = email_outbox::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("邮件记录不存在".to_string()))?;
    if row.status == "sent" {
        return Err(AppError::BadRequest("该邮件已发送，无需重试".to_string()));
    }
    if row.status == "bounced" {
        return Err(AppError::BadRequest(
            "该邮件已被判定为永久退信，不再重试".to_string(),
        ));
    }
    let runtime = mail_settings::load_runtime(&state.db, &state.config).await?;
    if !runtime.delivery_available() {
        return Err(AppError::BadRequest(
            "尚未配置 SMTP，无法重试发送".to_string(),
        ));
    }
    let (status, error_message) = attempt_smtp(
        state,
        &row.to_email,
        &row.subject,
        &row.body_text,
        row.body_html.as_deref(),
    )
    .await?;
    let original_status = row.status.clone();
    let attempts = row.attempts.saturating_add(1);
    let max_attempts = row.max_attempts;
    let timestamp = now();
    let mut active = row.into_active_model();
    active.status = Set(status.clone());
    active.error = Set(error_message);
    active.attempts = Set(attempts);
    active.last_attempt_at = Set(Some(timestamp));
    active.next_attempt_at = Set(if status == "failed" && attempts < max_attempts {
        Some(next_retry_time(attempts))
    } else {
        None
    });
    active.bounced_at = Set(if status == "bounced" {
        Some(timestamp)
    } else {
        None
    });
    let updated = active.update(&state.db).await?;
    if status == "bounced" {
        suppress_bounced_subscriber(state, &updated.to_email).await;
    }
    if status == "sent" {
        tracing::info!(email_id = id, previous_status = %original_status, "发件箱邮件重试发送成功");
    }
    Ok(updated)
}

/// Worker entry point: retries due failed/outbox rows with exponential backoff.
pub async fn retry_due_emails(state: &AppState, limit: usize) -> AppResult<usize> {
    let runtime = mail_settings::load_runtime(&state.db, &state.config).await?;
    if !runtime.delivery_available() {
        return Ok(0);
    }
    let timestamp = now();
    let rows = email_outbox::Entity::find()
        .filter(email_outbox::Column::Status.is_in(["failed", "outbox"]))
        .filter(email_outbox::Column::Attempts.lt(8))
        .filter(
            Condition::any()
                .add(email_outbox::Column::NextAttemptAt.is_null())
                .add(email_outbox::Column::NextAttemptAt.lte(timestamp)),
        )
        .order_by_asc(email_outbox::Column::Id)
        .limit(limit as u64)
        .all(&state.db)
        .await?;
    let mut attempted = 0;
    for row in rows {
        if row.attempts >= row.max_attempts {
            continue;
        }
        if retry_outbox_email(state, row.id).await.is_ok() {
            attempted += 1;
        }
    }
    Ok(attempted)
}

pub async fn send_email(
    state: &AppState,
    to_email: &str,
    subject: &str,
    body_text: &str,
    body_html: Option<&str>,
) -> AppResult<()> {
    deliver(state, to_email, subject, body_text, body_html).await
}

/// Persist an e-mail without performing SMTP I/O. The dedicated mail worker delivers queued rows
/// later, so a slow SMTP server cannot block notification/content-sync jobs.
pub async fn queue_email(
    state: &AppState,
    to_email: &str,
    subject: &str,
    body_text: &str,
    body_html: Option<&str>,
) -> AppResult<()> {
    let timestamp = now();
    email_outbox::ActiveModel {
        id: sea_orm::NotSet,
        to_email: Set(to_email.to_string()),
        subject: Set(subject.to_string()),
        body_text: Set(body_text.to_string()),
        body_html: Set(body_html.map(ToOwned::to_owned)),
        status: Set("outbox".to_string()),
        error: Set(None),
        created_at: Set(Some(timestamp)),
        attempts: Set(0),
        max_attempts: Set(5),
        next_attempt_at: Set(Some(timestamp)),
        last_attempt_at: Set(None),
        bounced_at: Set(None),
    }
    .insert(&state.db)
    .await?;
    Ok(())
}

pub async fn issue_email_token<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    email: &str,
    purpose: &str,
    ttl_minutes: i64,
) -> AppResult<String> {
    // Invalidate earlier unused tokens for the same user and purpose.
    let previous = email_tokens::Entity::find()
        .filter(email_tokens::Column::UserId.eq(user_id))
        .filter(email_tokens::Column::Purpose.eq(purpose))
        .filter(email_tokens::Column::UsedAt.is_null())
        .all(db)
        .await?;
    for row in previous {
        let mut active = row.into_active_model();
        active.used_at = Set(Some(now()));
        active.update(db).await?;
    }

    let raw_token = new_token();
    email_tokens::ActiveModel {
        id: sea_orm::NotSet,
        user_id: Set(user_id),
        email: Set(email.to_string()),
        token_hash: Set(hash_token(&raw_token)),
        purpose: Set(purpose.to_string()),
        expires_at: Set(now() + Duration::minutes(ttl_minutes)),
        used_at: Set(None),
        created_at: Set(Some(now())),
    }
    .insert(db)
    .await?;
    Ok(raw_token)
}

pub async fn find_valid_email_token<C: ConnectionTrait>(
    db: &C,
    raw_token: &str,
    purpose: &str,
) -> AppResult<Option<email_tokens::Model>> {
    let hash = hash_token(raw_token);
    Ok(email_tokens::Entity::find()
        .filter(email_tokens::Column::TokenHash.eq(hash))
        .filter(email_tokens::Column::Purpose.eq(purpose))
        .filter(email_tokens::Column::UsedAt.is_null())
        .filter(email_tokens::Column::ExpiresAt.gt(now()))
        .one(db)
        .await?)
}

pub async fn mark_email_token_used<C: ConnectionTrait>(
    db: &C,
    row: email_tokens::Model,
) -> AppResult<()> {
    let mut active = row.into_active_model();
    active.used_at = Set(Some(now()));
    active.update(db).await?;
    Ok(())
}

/// Invalidate every unused token of one purpose for a user (for example reset links after an
/// e-mail address change).
pub async fn invalidate_email_tokens<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    purpose: &str,
) -> AppResult<()> {
    let rows = email_tokens::Entity::find()
        .filter(email_tokens::Column::UserId.eq(user_id))
        .filter(email_tokens::Column::Purpose.eq(purpose))
        .filter(email_tokens::Column::UsedAt.is_null())
        .all(db)
        .await?;
    for row in rows {
        let mut active = row.into_active_model();
        active.used_at = Set(Some(now()));
        active.update(db).await?;
    }
    Ok(())
}

pub async fn send_verification_email(state: &AppState, model: &user::Model) -> AppResult<()> {
    let Some(email) = model.email.as_deref() else {
        return Ok(());
    };
    let token = issue_email_token(&state.db, model.id, email, "verify", 24 * 60).await?;
    let link = format!("{}/verify-email?token={}", state.config.public_url, token);
    let text = format!(
        "你好，{}！\n\n请打开下面的链接验证你的邮箱（24 小时内有效）：\n{}\n\n如果这不是你本人的操作，请忽略此邮件。",
        model.nickname.as_deref().unwrap_or(&model.username),
        link
    );
    let html = format!(
        "<p>你好，{}！</p><p>请点击下面的链接验证邮箱（24 小时内有效）：</p><p><a href=\"{}\">验证邮箱</a></p><p>如果这不是你本人的操作，请忽略此邮件。</p>",
        html_escape(model.nickname.as_deref().unwrap_or(&model.username)),
        link
    );
    send_email(state, email, "请验证你的邮箱", &text, Some(&html)).await
}

pub async fn send_password_reset_email(state: &AppState, model: &user::Model) -> AppResult<()> {
    let Some(email) = model.email.as_deref() else {
        return Ok(());
    };
    let token = issue_email_token(&state.db, model.id, email, "reset", 30).await?;
    let link = format!("{}/reset-password?token={}", state.config.public_url, token);
    let text = format!(
        "你好，{}！\n\n我们收到了重置密码的请求，请打开下面的链接设置新密码（30 分钟内有效）：\n{}\n\n如果这不是你本人的操作，请忽略此邮件。",
        model.nickname.as_deref().unwrap_or(&model.username),
        link
    );
    let html = format!(
        "<p>你好，{}！</p><p>请点击下面的链接重置密码（30 分钟内有效）：</p><p><a href=\"{}\">重置密码</a></p><p>如果这不是你本人的操作，请忽略此邮件。</p>",
        html_escape(model.nickname.as_deref().unwrap_or(&model.username)),
        link
    );
    send_email(state, email, "重置你的密码", &text, Some(&html)).await
}

pub async fn notify_subscribers_new_article(
    state: &AppState,
    article: &crate::entity::article::Model,
) -> AppResult<()> {
    let confirmed = subscribers::Entity::find()
        .filter(subscribers::Column::Status.eq("confirmed"))
        .all(&state.db)
        .await?;
    if confirmed.is_empty() {
        return Ok(());
    }
    let slug = article
        .slug
        .as_deref()
        .unwrap_or(&article.id.to_string())
        .to_string();
    let link = format!("{}/article/{}", state.config.public_url, slug);
    let text = format!(
        "{}\n\n{}\n\n阅读全文：{}",
        article.title,
        crate::utils::text::markdown_excerpt(article.markdown.as_deref().unwrap_or_default(), 180),
        link
    );
    for subscriber in confirmed {
        let unsubscribe_link = format!(
            "{}/newsletter?email={}",
            state.config.public_url,
            url_encode(&subscriber.email)
        );
        let subscriber_text = format!("{text}\n\n退订：{unsubscribe_link}");
        let subscriber_html = format!(
            "<h2>{}</h2><p>{}</p><p><a href=\"{}\">阅读全文</a></p><hr><p style=\"color:#888;font-size:12px\">你收到这封邮件是因为订阅了本站更新。<a href=\"{}\">申请退订</a></p>",
            html_escape(&article.title),
            html_escape(&crate::utils::text::markdown_excerpt(
                article.markdown.as_deref().unwrap_or_default(),
                180
            )),
            link,
            html_escape(&unsubscribe_link)
        );
        let _ = queue_email(
            state,
            &subscriber.email,
            &format!("新文章：{}", article.title),
            &subscriber_text,
            Some(&subscriber_html),
        )
        .await;
    }
    Ok(())
}

/// Persists the subscriber fan-out job after the publish transaction commits.
/// A background worker executes it later, so SMTP latency never delays publishing and a restart does not lose it.
pub async fn schedule_subscriber_notification(
    state: &AppState,
    article: &crate::entity::article::Model,
) {
    if let Err(error) = crate::services::jobs::enqueue_subscriber_article(state, article).await {
        tracing::warn!(error = %error, article_id = article.id, "持久化订阅通知任务失败");
    }
}

pub fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn url_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::is_permanent_bounce;

    #[test]
    fn smtp_bounce_classification_distinguishes_permanent_from_transient_errors() {
        assert!(is_permanent_bounce(
            "Permanent failure: 550 5.1.1 User unknown"
        ));
        assert!(is_permanent_bounce("554 5.7.1 mailbox unavailable"));
        assert!(!is_permanent_bounce("connection refused"));
        assert!(!is_permanent_bounce("421 4.7.0 temporary rate limit"));
    }
}
