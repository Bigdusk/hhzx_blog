use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ColumnTrait, Condition, EntityTrait, Order, PaginatorTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::{audit_logs, email_outbox},
    error::AppResult,
    response::{ApiResponse, PageData, normalize_page, success},
    state::AppState,
    utils::format_datetime,
};

#[derive(Debug, Serialize)]
pub struct AuditLogView {
    pub id: i64,
    pub user_id: Option<i64>,
    pub username: Option<String>,
    pub action: String,
    pub resource_type: Option<String>,
    pub resource_id: Option<String>,
    pub detail: Option<String>,
    pub ip: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AuditQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<AuditQuery>,
) -> AppResult<Json<ApiResponse<PageData<AuditLogView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 20, 100);
    let mut select = audit_logs::Entity::find();
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if keyword.chars().count() > 60 {
            return Err(crate::error::AppError::BadRequest(
                "搜索关键字不能超过 60 个字符".to_string(),
            ));
        }
        let pattern = format!("%{keyword}%");
        select = select.filter(
            Condition::any()
                .add(audit_logs::Column::Action.like(&pattern))
                .add(audit_logs::Column::Username.like(&pattern))
                .add(audit_logs::Column::Detail.like(&pattern)),
        );
    }
    let paginator = select
        .order_by(audit_logs::Column::Id, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let items = rows
        .into_iter()
        .map(|row| AuditLogView {
            id: row.id,
            user_id: row.user_id,
            username: row.username,
            action: row.action,
            resource_type: row.resource_type,
            resource_id: row.resource_id,
            detail: row.detail,
            ip: row.ip,
            created_at: format_datetime(row.created_at),
        })
        .collect();
    Ok(success(PageData::new(items, total, page, size)))
}

#[derive(Debug, Serialize)]
pub struct EmailOutboxView {
    pub id: i64,
    pub to_email: String,
    pub subject: String,
    pub status: String,
    pub error: Option<String>,
    pub body_preview: String,
    pub created_at: Option<String>,
}

/// Transactional mails contain one-time links. Never echo their raw query values through the admin
/// API, even when the caller is allowed to inspect the outbox.
fn redact_sensitive_email_text(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    loop {
        let next_token = rest.find("token=").map(|index| (index, "token="));
        let next_unsubscribe = rest
            .find("unsubscribe=")
            .map(|index| (index, "unsubscribe="));
        let found = match (next_token, next_unsubscribe) {
            (Some(left), Some(right)) => Some(if left.0 <= right.0 { left } else { right }),
            (Some(one), None) | (None, Some(one)) => Some(one),
            (None, None) => None,
        };
        let Some((position, key)) = found else {
            output.push_str(rest);
            break;
        };
        let value_start = position + key.len();
        output.push_str(&rest[..value_start]);
        output.push_str("[REDACTED]");
        let tail = &rest[value_start..];
        let value_end = tail
            .find(|character: char| {
                character.is_whitespace() || matches!(character, '&' | '"' | '\'' | '<' | '>' | ')')
            })
            .unwrap_or(tail.len());
        rest = &tail[value_end..];
    }
    output
}

fn email_body_preview(body: &str) -> String {
    redact_sensitive_email_text(body)
        .chars()
        .take(240)
        .collect()
}

pub async fn email_outbox_list(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<AuditQuery>,
) -> AppResult<Json<ApiResponse<PageData<EmailOutboxView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 20, 100);
    let paginator = email_outbox::Entity::find()
        .order_by(email_outbox::Column::Id, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let items = rows
        .into_iter()
        .map(|row| EmailOutboxView {
            id: row.id,
            to_email: row.to_email,
            subject: row.subject,
            status: row.status,
            error: row.error,
            body_preview: email_body_preview(&row.body_text),
            created_at: format_datetime(row.created_at),
        })
        .collect();
    Ok(success(PageData::new(items, total, page, size)))
}

pub async fn retry_email(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<EmailOutboxView>>> {
    let row = crate::services::mail::retry_outbox_email(&state, id).await?;
    let view = EmailOutboxView {
        id: row.id,
        to_email: row.to_email,
        subject: row.subject,
        status: row.status,
        error: row.error,
        body_preview: email_body_preview(&row.body_text),
        created_at: format_datetime(row.created_at),
    };
    Ok(success(view))
}

#[cfg(test)]
mod tests {
    use super::{email_body_preview, redact_sensitive_email_text};

    #[test]
    fn outbox_preview_redacts_one_time_tokens_and_unsubscribe_values() {
        let body = "请打开 https://blog.test/reset-password?token=abcdef123456&lang=zh 完成重置。\n退订：https://blog.test/newsletter/unsubscribe?token=unsub987654";
        let redacted = redact_sensitive_email_text(body);
        assert!(!redacted.contains("abcdef123456"));
        assert!(!redacted.contains("unsub987654"));
        assert!(redacted.contains("token=[REDACTED]"));
        assert!(redacted.contains("&lang=zh"));
        let preview = email_body_preview(&"x".repeat(300));
        assert_eq!(preview.chars().count(), 240);
    }
}
