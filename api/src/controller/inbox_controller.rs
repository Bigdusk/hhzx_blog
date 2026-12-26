use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, IntoActiveModel, PaginatorTrait,
    QueryFilter, QueryOrder, Set, sea_query::Expr,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::{mail_messages, mail_sent_messages, mailboxes},
    error::{AppError, AppResult},
    response::{ApiResponse, normalize_page, success},
    services::{
        mailboxes::UserMailboxView,
        outbound_mail::{self, validate_body, validate_recipients, validate_subject},
    },
    state::AppState,
    utils::{format_datetime, now},
};

#[derive(Debug, Serialize)]
pub struct InboxMessageSummary {
    pub id: i64,
    pub mailbox_id: i64,
    pub sender: String,
    pub from_name: Option<String>,
    pub from_email: String,
    pub subject: String,
    pub preview: String,
    pub size_bytes: i64,
    pub received_at: Option<String>,
    pub read_at: Option<String>,
    pub is_read: bool,
}

#[derive(Debug, Serialize)]
pub struct InboxMessageDetail {
    #[serde(flatten)]
    pub summary: InboxMessageSummary,
    pub to_email: String,
    pub body_text: String,
    pub body_html: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct InboxPage {
    pub mailbox: Option<UserMailboxView>,
    pub items: Vec<InboxMessageSummary>,
    pub total: u64,
    pub unread: u64,
    pub page: u64,
    pub size: u64,
    pub delivery_mode: String,
    pub delivery_available: bool,
}

#[derive(Debug, Serialize)]
pub struct SentMessageSummary {
    pub id: i64,
    pub mailbox_id: i64,
    pub from_email: String,
    pub from_name: Option<String>,
    pub to_emails: Vec<String>,
    pub cc_emails: Vec<String>,
    pub bcc_emails: Vec<String>,
    pub subject: String,
    pub preview: String,
    pub status: String,
    pub error: Option<String>,
    pub attempts: i32,
    pub max_attempts: i32,
    pub created_at: Option<String>,
    pub last_attempt_at: Option<String>,
    pub sent_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SentMessageDetail {
    #[serde(flatten)]
    pub summary: SentMessageSummary,
    pub message_id: Option<String>,
    pub body_text: String,
    pub body_html: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SentPage {
    pub items: Vec<SentMessageSummary>,
    pub total: u64,
    pub page: u64,
    pub size: u64,
    pub delivery_mode: String,
    pub delivery_available: bool,
}

#[derive(Debug, Deserialize)]
pub struct SendMailPayload {
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
    pub subject: String,
    pub body_text: String,
}

#[derive(Debug, Deserialize)]
pub struct SentQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct InboxQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
    pub unread_only: Option<bool>,
}

impl From<&mail_messages::Model> for InboxMessageSummary {
    fn from(model: &mail_messages::Model) -> Self {
        Self {
            id: model.id,
            mailbox_id: model.mailbox_id,
            sender: model.sender.clone(),
            from_name: model.from_name.clone(),
            from_email: model.from_email.clone(),
            subject: model.subject.clone(),
            preview: model.preview.clone(),
            size_bytes: model.size_bytes,
            received_at: format_datetime(model.received_at),
            read_at: format_datetime(model.read_at),
            is_read: model.read_at.is_some(),
        }
    }
}

impl From<&mail_messages::Model> for InboxMessageDetail {
    fn from(model: &mail_messages::Model) -> Self {
        Self {
            summary: InboxMessageSummary::from(model),
            to_email: model.to_email.clone(),
            body_text: model.body_text.clone(),
            body_html: model.body_html.clone(),
        }
    }
}

fn decode_address_list(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

impl From<&mail_sent_messages::Model> for SentMessageSummary {
    fn from(model: &mail_sent_messages::Model) -> Self {
        Self {
            id: model.id,
            mailbox_id: model.mailbox_id,
            from_email: model.from_email.clone(),
            from_name: model.from_name.clone(),
            to_emails: decode_address_list(&model.to_emails),
            cc_emails: decode_address_list(&model.cc_emails),
            bcc_emails: decode_address_list(&model.bcc_emails),
            subject: model.subject.clone(),
            preview: crate::utils::text::markdown_excerpt(&model.body_text, 180),
            status: model.status.clone(),
            error: model
                .error
                .as_deref()
                .map(|value| value.chars().take(500).collect()),
            attempts: model.attempts,
            max_attempts: model.max_attempts,
            created_at: format_datetime(model.created_at),
            last_attempt_at: format_datetime(model.last_attempt_at),
            sent_at: format_datetime(model.sent_at),
        }
    }
}

impl From<&mail_sent_messages::Model> for SentMessageDetail {
    fn from(model: &mail_sent_messages::Model) -> Self {
        Self {
            summary: SentMessageSummary::from(model),
            message_id: model.message_id.clone(),
            body_text: model.body_text.clone(),
            body_html: model.body_html.clone(),
        }
    }
}

async fn mailbox_for_user(state: &AppState, user_id: i64) -> AppResult<Option<mailboxes::Model>> {
    crate::services::mailboxes::find_for_user(&state.db, user_id).await
}

async fn mailbox_by_id(state: &AppState, mailbox_id: i64) -> AppResult<mailboxes::Model> {
    mailboxes::Entity::find_by_id(mailbox_id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("邮箱不存在".to_string()))
}

async fn build_page(
    state: &AppState,
    mailbox_id: i64,
    mailbox_view: Option<UserMailboxView>,
    query: InboxQuery,
) -> AppResult<InboxPage> {
    let (page, size) = normalize_page(query.page, query.size, 20, 100);
    let mut select =
        mail_messages::Entity::find().filter(mail_messages::Column::MailboxId.eq(mailbox_id));

    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if keyword.chars().count() > 60 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 60 个字符".to_string(),
            ));
        }
        let pattern = format!("%{keyword}%");
        select = select.filter(
            Condition::any()
                .add(mail_messages::Column::Subject.like(&pattern))
                .add(mail_messages::Column::Sender.like(&pattern))
                .add(mail_messages::Column::FromName.like(&pattern))
                .add(mail_messages::Column::FromEmail.like(&pattern))
                .add(mail_messages::Column::ToEmail.like(&pattern))
                .add(mail_messages::Column::Preview.like(&pattern))
                .add(mail_messages::Column::BodyText.like(&pattern)),
        );
    }
    if query.unread_only.unwrap_or(false) {
        select = select.filter(mail_messages::Column::ReadAt.is_null());
    }

    let paginator = select
        .order_by_desc(mail_messages::Column::ReceivedAt)
        .order_by_desc(mail_messages::Column::Id)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let unread = mail_messages::Entity::find()
        .filter(mail_messages::Column::MailboxId.eq(mailbox_id))
        .filter(mail_messages::Column::ReadAt.is_null())
        .count(&state.db)
        .await?;
    Ok(InboxPage {
        mailbox: mailbox_view,
        items: rows.iter().map(InboxMessageSummary::from).collect(),
        total,
        unread,
        page,
        size,
        delivery_mode: outbound_mail::delivery_mode(state).to_string(),
        delivery_available: outbound_mail::delivery_available(state),
    })
}

pub async fn list_mine(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<InboxQuery>,
) -> AppResult<Json<ApiResponse<InboxPage>>> {
    let Some(mailbox) = mailbox_for_user(&state, auth.user.id).await? else {
        let (page, size) = normalize_page(query.page, query.size, 20, 100);
        return Ok(success(InboxPage {
            mailbox: None,
            items: Vec::new(),
            total: 0,
            unread: 0,
            page,
            size,
            delivery_mode: outbound_mail::delivery_mode(&state).to_string(),
            delivery_available: outbound_mail::delivery_available(&state),
        }));
    };
    let mailbox_view = UserMailboxView::from(mailbox.clone());
    let page = build_page(&state, mailbox.id, Some(mailbox_view), query).await?;
    Ok(success(page))
}

pub async fn get_mine(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<InboxMessageDetail>>> {
    let mailbox = mailbox_for_user(&state, auth.user.id)
        .await?
        .ok_or_else(|| AppError::NotFound("当前账号尚未分配邮箱地址".to_string()))?;
    let model = mail_messages::Entity::find()
        .filter(mail_messages::Column::Id.eq(id))
        .filter(mail_messages::Column::MailboxId.eq(mailbox.id))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("邮件不存在".to_string()))?;
    let model = mark_read(&state, model).await?;
    Ok(success(InboxMessageDetail::from(&model)))
}

pub async fn delete_mine(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let mailbox = mailbox_for_user(&state, auth.user.id)
        .await?
        .ok_or_else(|| AppError::NotFound("当前账号尚未分配邮箱地址".to_string()))?;
    delete_message(&state, mailbox.id, id).await?;
    Ok(success(true))
}

pub async fn read_all_mine(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<u64>>> {
    let Some(mailbox) = mailbox_for_user(&state, auth.user.id).await? else {
        return Ok(success(0));
    };
    let updated = mark_all_read(&state, mailbox.id).await?;
    Ok(success(updated))
}

/// Send a real e-mail from the signed-in user's assigned mailbox.
pub async fn send_mail(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<SendMailPayload>,
) -> AppResult<Json<ApiResponse<SentMessageDetail>>> {
    let mailbox = mailbox_for_user(&state, auth.user.id)
        .await?
        .ok_or_else(|| AppError::BadRequest("当前账号尚未分配邮箱地址，无法发信".to_string()))?;
    if mailbox.status != crate::services::mailboxes::STATUS_ACTIVE {
        return Err(AppError::Forbidden("当前邮箱已停用，无法发信".to_string()));
    }
    let (to, cc, bcc) = validate_recipients(&payload.to, &payload.cc, &payload.bcc)?;
    let subject = validate_subject(&payload.subject)?;
    let body_text = validate_body(&payload.body_text)?;
    let from_name = mailbox
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .or_else(|| {
            auth.user
                .nickname
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
        })
        .unwrap_or(&auth.user.username);
    let row = outbound_mail::queue_and_send_user_mail(
        &state,
        &mailbox,
        outbound_mail::NewUserMail {
            from_name: Some(from_name.to_string()),
            to,
            cc,
            bcc,
            subject,
            body_text,
        },
    )
    .await?;
    Ok(success(SentMessageDetail::from(&row)))
}

pub async fn list_sent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<SentQuery>,
) -> AppResult<Json<ApiResponse<SentPage>>> {
    let (page, size) = normalize_page(query.page, query.size, 20, 100);
    let Some(mailbox) = mailbox_for_user(&state, auth.user.id).await? else {
        return Ok(success(SentPage {
            items: Vec::new(),
            total: 0,
            page,
            size,
            delivery_mode: outbound_mail::delivery_mode(&state).to_string(),
            delivery_available: outbound_mail::delivery_available(&state),
        }));
    };
    let mut select = mail_sent_messages::Entity::find()
        .filter(mail_sent_messages::Column::MailboxId.eq(mailbox.id));
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if keyword.chars().count() > 60 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 60 个字符".to_string(),
            ));
        }
        let pattern = format!("%{keyword}%");
        select = select.filter(
            Condition::any()
                .add(mail_sent_messages::Column::Subject.like(&pattern))
                .add(mail_sent_messages::Column::ToEmails.like(&pattern))
                .add(mail_sent_messages::Column::BodyText.like(&pattern)),
        );
    }
    if let Some(status) = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if !matches!(status, "pending" | "outbox" | "sent" | "failed" | "bounced") {
            return Err(AppError::BadRequest("发件状态筛选值不正确".to_string()));
        }
        select = select.filter(mail_sent_messages::Column::Status.eq(status));
    }
    let paginator = select
        .order_by_desc(mail_sent_messages::Column::CreatedAt)
        .order_by_desc(mail_sent_messages::Column::Id)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    Ok(success(SentPage {
        items: rows.iter().map(SentMessageSummary::from).collect(),
        total,
        page,
        size,
        delivery_mode: outbound_mail::delivery_mode(&state).to_string(),
        delivery_available: outbound_mail::delivery_available(&state),
    }))
}

pub async fn get_sent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<SentMessageDetail>>> {
    let mailbox = mailbox_for_user(&state, auth.user.id)
        .await?
        .ok_or_else(|| AppError::NotFound("当前账号尚未分配邮箱地址".to_string()))?;
    let row = mail_sent_messages::Entity::find()
        .filter(mail_sent_messages::Column::Id.eq(id))
        .filter(mail_sent_messages::Column::MailboxId.eq(mailbox.id))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("发件记录不存在".to_string()))?;
    Ok(success(SentMessageDetail::from(&row)))
}

pub async fn delete_sent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let mailbox = mailbox_for_user(&state, auth.user.id)
        .await?
        .ok_or_else(|| AppError::NotFound("当前账号尚未分配邮箱地址".to_string()))?;
    let result = mail_sent_messages::Entity::delete_many()
        .filter(mail_sent_messages::Column::Id.eq(id))
        .filter(mail_sent_messages::Column::MailboxId.eq(mailbox.id))
        .exec(&state.db)
        .await?;
    if result.rows_affected == 0 {
        return Err(AppError::NotFound("发件记录不存在".to_string()));
    }
    Ok(success(true))
}

pub async fn retry_sent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<SentMessageDetail>>> {
    let mailbox = mailbox_for_user(&state, auth.user.id)
        .await?
        .ok_or_else(|| AppError::NotFound("当前账号尚未分配邮箱地址".to_string()))?;
    let owned = mail_sent_messages::Entity::find()
        .filter(mail_sent_messages::Column::Id.eq(id))
        .filter(mail_sent_messages::Column::MailboxId.eq(mailbox.id))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("发件记录不存在".to_string()))?;
    let updated = outbound_mail::retry_sent_now(&state, owned.id).await?;
    Ok(success(SentMessageDetail::from(&updated)))
}

pub async fn list_admin(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(mailbox_id): Path<i64>,
    Query(query): Query<InboxQuery>,
) -> AppResult<Json<ApiResponse<InboxPage>>> {
    let mailbox = mailbox_by_id(&state, mailbox_id).await?;
    let view = UserMailboxView::from(mailbox.clone());
    let page = build_page(&state, mailbox.id, Some(view), query).await?;
    Ok(success(page))
}

pub async fn get_admin(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path((mailbox_id, message_id)): Path<(i64, i64)>,
) -> AppResult<Json<ApiResponse<InboxMessageDetail>>> {
    let model = mail_messages::Entity::find()
        .filter(mail_messages::Column::Id.eq(message_id))
        .filter(mail_messages::Column::MailboxId.eq(mailbox_id))
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("邮件不存在".to_string()))?;
    let model = mark_read(&state, model).await?;
    Ok(success(InboxMessageDetail::from(&model)))
}

pub async fn delete_admin(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path((mailbox_id, message_id)): Path<(i64, i64)>,
) -> AppResult<Json<ApiResponse<bool>>> {
    delete_message(&state, mailbox_id, message_id).await?;
    Ok(success(true))
}

pub async fn read_all_admin(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(mailbox_id): Path<i64>,
) -> AppResult<Json<ApiResponse<u64>>> {
    let mailbox = mailbox_by_id(&state, mailbox_id).await?;
    let updated = mark_all_read(&state, mailbox.id).await?;
    Ok(success(updated))
}

async fn mark_read(
    state: &AppState,
    model: mail_messages::Model,
) -> AppResult<mail_messages::Model> {
    if model.read_at.is_some() {
        return Ok(model);
    }
    let mut active = model.into_active_model();
    active.read_at = Set(Some(now()));
    Ok(active.update(&state.db).await?)
}

async fn mark_all_read(state: &AppState, mailbox_id: i64) -> AppResult<u64> {
    let result = mail_messages::Entity::update_many()
        .col_expr(mail_messages::Column::ReadAt, Expr::value(Some(now())))
        .filter(mail_messages::Column::MailboxId.eq(mailbox_id))
        .filter(mail_messages::Column::ReadAt.is_null())
        .exec(&state.db)
        .await?;
    Ok(result.rows_affected)
}

async fn delete_message(state: &AppState, mailbox_id: i64, message_id: i64) -> AppResult<()> {
    let result = mail_messages::Entity::delete_many()
        .filter(mail_messages::Column::Id.eq(message_id))
        .filter(mail_messages::Column::MailboxId.eq(mailbox_id))
        .exec(&state.db)
        .await?;
    if result.rows_affected == 0 {
        return Err(AppError::NotFound("邮件不存在".to_string()));
    }
    Ok(())
}
