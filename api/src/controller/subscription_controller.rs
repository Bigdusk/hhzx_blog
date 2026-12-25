use std::time::Duration;

use axum::{
    Extension, Json,
    extract::{Query, State},
};
use chrono::Duration as ChronoDuration;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, Order, PaginatorTrait,
    QueryFilter, QueryOrder, Set,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::subscribers,
    error::{AppError, AppResult},
    extract::ClientIp,
    response::{ApiResponse, PageData, normalize_page, success},
    services::{
        analytics::{StatField, bump_daily_stat, hash_token, new_token},
        mail::send_email,
    },
    state::AppState,
    utils::{
        format_datetime, now,
        text::{optional_text, validate_email},
    },
};

#[derive(Debug, Deserialize)]
pub struct SubscribeRequest {
    pub email: String,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TokenRequest {
    pub token: String,
}

#[derive(Debug, Deserialize)]
pub struct UnsubscribeRequest {
    pub email: String,
}

#[derive(Debug, Serialize)]
pub struct SubscribeResult {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct SubscriberQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct SubscriberView {
    pub id: i64,
    pub email: String,
    pub name: Option<String>,
    pub status: String,
    pub created_at: Option<String>,
    pub confirmed_at: Option<String>,
}

async fn send_confirmation(
    state: &AppState,
    email: &str,
    confirm_raw: &str,
    unsubscribe_raw: &str,
) -> AppResult<()> {
    let link = format!(
        "{}/newsletter/confirm?token={}&unsubscribe={}",
        state.config.public_url, confirm_raw, unsubscribe_raw
    );
    let text = format!(
        "请点击下面的链接确认订阅本站更新（24 小时内有效）：\n{link}\n\n如果不是你本人的操作，请忽略此邮件。"
    );
    let html = format!(
        "<p>请点击下面的链接确认订阅本站更新（24 小时内有效）：</p><p><a href=\"{link}\">确认订阅</a></p><p>如果不是你本人的操作，请忽略此邮件。</p>"
    );
    send_email(state, email, "确认订阅 Hhzx Blog 更新", &text, Some(&html)).await
}

pub async fn subscribe(
    State(state): State<AppState>,
    client: ClientIp,
    Json(payload): Json<SubscribeRequest>,
) -> AppResult<Json<ApiResponse<SubscribeResult>>> {
    if !crate::services::features::effective(&state)
        .await?
        .subscriptions_enabled
    {
        return Err(AppError::Forbidden("邮件订阅功能已关闭".to_string()));
    }
    if !state.limiter.check(
        &format!("subscribe:{}", client.0),
        8,
        Duration::from_secs(600),
    ) {
        return Err(AppError::TooManyRequests(
            "订阅请求过于频繁，请稍后再试".to_string(),
        ));
    }
    let email = validate_email(&payload.email)?;
    let name = optional_text("称呼", payload.name.as_deref(), 40)?;
    let raw_confirm = new_token();
    let raw_unsubscribe = new_token();
    let timestamp = now();
    let existing = subscribers::Entity::find()
        .filter(subscribers::Column::Email.eq(email.clone()))
        .one(&state.db)
        .await?;
    if let Some(row) = existing {
        if row.status == "confirmed" {
            return Ok(success(SubscribeResult {
                status: "confirmed".to_string(),
                message: "这个邮箱已经订阅过了，无需重复确认".to_string(),
            }));
        }
        let mut active = row.into_active_model();
        active.name = Set(name);
        active.status = Set("pending".to_string());
        active.confirm_token_hash = Set(Some(hash_token(&raw_confirm)));
        active.unsubscribe_token_hash = Set(Some(hash_token(&raw_unsubscribe)));
        active.unsubscribed_at = Set(None);
        // Re-requesting confirmation restarts the documented 24-hour confirmation window.
        active.created_at = Set(Some(timestamp));
        active.update(&state.db).await?;
    } else {
        subscribers::ActiveModel {
            id: sea_orm::NotSet,
            email: Set(email.clone()),
            name: Set(name),
            status: Set("pending".to_string()),
            confirm_token_hash: Set(Some(hash_token(&raw_confirm))),
            unsubscribe_token_hash: Set(Some(hash_token(&raw_unsubscribe))),
            created_at: Set(Some(timestamp)),
            confirmed_at: Set(None),
            unsubscribed_at: Set(None),
        }
        .insert(&state.db)
        .await?;
    }
    send_confirmation(&state, &email, &raw_confirm, &raw_unsubscribe).await?;
    Ok(success(SubscribeResult {
        status: "pending".to_string(),
        message: "确认邮件已发送，请打开邮件中的链接完成订阅".to_string(),
    }))
}

pub async fn confirm(
    State(state): State<AppState>,
    Json(payload): Json<TokenRequest>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let hash = hash_token(payload.token.trim());
    let row = subscribers::Entity::find()
        .filter(subscribers::Column::ConfirmTokenHash.eq(hash))
        .filter(subscribers::Column::Status.eq("pending"))
        .filter(subscribers::Column::CreatedAt.gte(now() - ChronoDuration::hours(24)))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::BadRequest("确认链接无效、已使用或已过期".to_string()))?;
    let mut active = row.clone().into_active_model();
    active.status = Set("confirmed".to_string());
    active.confirm_token_hash = Set(None);
    active.confirmed_at = Set(Some(now()));
    active.update(&state.db).await?;
    let _ = bump_daily_stat(&state.db, StatField::Subscribers, 1).await;
    let text = format!(
        "你好！你已成功订阅本站更新。\n\n以后有新文章发布时，我们会发邮件通知你。\n如需退订，请打开 {}/newsletter?email={} 并申请退订。",
        state.config.public_url,
        row.email.replace('@', "%40")
    );
    let _ = send_email(&state, &row.email, "订阅成功", &text, None).await;
    Ok(success(true))
}

async fn apply_unsubscribe(state: &AppState, row: subscribers::Model) -> AppResult<()> {
    let mut active = row.into_active_model();
    active.status = Set("unsubscribed".to_string());
    active.unsubscribe_token_hash = Set(None);
    active.unsubscribed_at = Set(Some(now()));
    active.update(&state.db).await?;
    Ok(())
}

pub async fn unsubscribe(
    State(state): State<AppState>,
    Json(payload): Json<TokenRequest>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let hash = hash_token(payload.token.trim());
    let row = subscribers::Entity::find()
        .filter(subscribers::Column::UnsubscribeTokenHash.eq(hash))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::BadRequest("退订链接无效或已使用".to_string()))?;
    apply_unsubscribe(&state, row).await?;
    Ok(success(true))
}

pub async fn request_unsubscribe(
    State(state): State<AppState>,
    client: ClientIp,
    Json(payload): Json<UnsubscribeRequest>,
) -> AppResult<Json<ApiResponse<bool>>> {
    if !state
        .limiter
        .check(&format!("unsub:{}", client.0), 8, Duration::from_secs(600))
    {
        return Err(AppError::TooManyRequests(
            "请求过于频繁，请稍后再试".to_string(),
        ));
    }
    let email = validate_email(&payload.email)?;
    if let Some(row) = subscribers::Entity::find()
        .filter(subscribers::Column::Email.eq(email.clone()))
        .filter(subscribers::Column::Status.eq("confirmed"))
        .one(&state.db)
        .await?
    {
        let raw = new_token();
        let mut active = row.into_active_model();
        active.unsubscribe_token_hash = Set(Some(hash_token(&raw)));
        active.update(&state.db).await?;
        let link = format!(
            "{}/newsletter/unsubscribe?token={}",
            state.config.public_url, raw
        );
        let text = format!(
            "请点击下面的链接退订本站更新：\n{link}\n\n如果不是你本人的操作，请忽略此邮件。"
        );
        send_email(&state, &email, "退订本站更新", &text, None).await?;
    }
    Ok(success(true))
}

pub async fn admin_list(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<SubscriberQuery>,
) -> AppResult<Json<ApiResponse<PageData<SubscriberView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 20, 100);
    let paginator = subscribers::Entity::find()
        .order_by(subscribers::Column::Id, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let items = rows
        .into_iter()
        .map(|row| SubscriberView {
            id: row.id,
            email: row.email,
            name: row.name,
            status: row.status,
            created_at: format_datetime(row.created_at),
            confirmed_at: format_datetime(row.confirmed_at),
        })
        .collect();
    Ok(success(PageData::new(items, total, page, size)))
}
