use std::collections::HashMap;

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, IntoActiveModel, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    auth::AuthUser,
    entity::{mail_attachments, mail_messages, mail_sent_messages, mailboxes, user},
    error::{AppError, AppResult},
    response::{ApiResponse, PageData, normalize_page, success},
    services::mta_settings::{self, InboundSettingsUpdate, InboundSettingsView},
    services::{
        mail_attachments as attachment_service,
        mail_settings::{self, MailRuntimeView, UpdateMailRuntimePayload},
        mailboxes::{
            self as mailbox_service, MailboxAdminView, MailboxPolicyView, UserMailboxView,
        },
    },
    state::AppState,
    utils::{
        now,
        text::{
            normalize_mailbox_address, optional_text, validate_mail_domain,
            validate_mail_local_part,
        },
    },
};

/// Serde helper that distinguishes an omitted field (`None`) from an explicit `null` (`Some(None)`).
fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

pub async fn policy(
    State(state): State<AppState>,
) -> AppResult<Json<ApiResponse<MailboxPolicyView>>> {
    let policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    Ok(success(policy))
}

pub async fn my_mailbox(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<Option<UserMailboxView>>>> {
    let mailbox = mailbox_service::find_for_user(&state.db, auth.user.id)
        .await?
        .map(UserMailboxView::from);
    Ok(success(mailbox))
}

#[derive(Debug, Deserialize)]
pub struct MailboxQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
    pub status: Option<String>,
    pub binding: Option<String>,
    pub domain: Option<String>,
    pub user_id: Option<i64>,
}

async fn load_owner(state: &AppState, user_id: Option<i64>) -> AppResult<Option<user::Model>> {
    let Some(user_id) = user_id else {
        return Ok(None);
    };
    Ok(user::Entity::find_by_id(user_id).one(&state.db).await?)
}

async fn admin_view_for(state: &AppState, model: mailboxes::Model) -> AppResult<MailboxAdminView> {
    let owner = load_owner(state, model.user_id).await?;
    Ok(MailboxAdminView::from_model(model, owner.as_ref()))
}

pub async fn list(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<MailboxQuery>,
) -> AppResult<Json<ApiResponse<PageData<MailboxAdminView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 10, 100);
    let mut select = mailboxes::Entity::find();

    if let Some(keyword) = non_empty(query.keyword.as_deref()) {
        if keyword.chars().count() > 60 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 60 个字符".to_string(),
            ));
        }
        let pattern = format!("%{keyword}%");
        let mut condition = Condition::any()
            .add(mailboxes::Column::Address.like(&pattern))
            .add(mailboxes::Column::LocalPart.like(&pattern))
            .add(mailboxes::Column::Domain.like(&pattern))
            .add(mailboxes::Column::DisplayName.like(&pattern))
            .add(mailboxes::Column::Notes.like(&pattern));
        let owners = user::Entity::find()
            .filter(
                Condition::any()
                    .add(user::Column::Username.like(&pattern))
                    .add(user::Column::Nickname.like(&pattern)),
            )
            .all(&state.db)
            .await?;
        if !owners.is_empty() {
            let ids: Vec<i64> = owners.into_iter().map(|owner| owner.id).collect();
            condition = condition.add(mailboxes::Column::UserId.is_in(ids));
        }
        select = select.filter(condition);
    }

    if let Some(status) = non_empty(query.status.as_deref()) {
        if !mailbox_service::valid_status(status) {
            return Err(AppError::BadRequest(
                "邮箱状态只能是 active 或 disabled".to_string(),
            ));
        }
        select = select.filter(mailboxes::Column::Status.eq(status));
    }

    if let Some(binding) = non_empty(query.binding.as_deref()) {
        match binding {
            "bound" => select = select.filter(mailboxes::Column::UserId.is_not_null()),
            "unbound" => select = select.filter(mailboxes::Column::UserId.is_null()),
            _ => {
                return Err(AppError::BadRequest(
                    "绑定筛选只能是 bound 或 unbound".to_string(),
                ));
            }
        }
    }

    if let Some(domain) = non_empty(query.domain.as_deref()) {
        select = select.filter(mailboxes::Column::Domain.eq(domain.to_ascii_lowercase()));
    }
    if let Some(user_id) = query.user_id {
        select = select.filter(mailboxes::Column::UserId.eq(user_id));
    }

    let paginator = select
        .order_by(mailboxes::Column::Id, sea_orm::Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;

    let owner_ids: Vec<i64> = rows.iter().filter_map(|row| row.user_id).collect();
    let mut owners: HashMap<i64, user::Model> = HashMap::new();
    if !owner_ids.is_empty() {
        for owner in user::Entity::find()
            .filter(user::Column::Id.is_in(owner_ids))
            .all(&state.db)
            .await?
        {
            owners.insert(owner.id, owner);
        }
    }
    let items = rows
        .into_iter()
        .map(|row| {
            let owner = row.user_id.and_then(|id| owners.get(&id));
            MailboxAdminView::from_model(row, owner)
        })
        .collect();
    Ok(success(PageData::new(items, total, page, size)))
}

pub async fn get_one(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<MailboxAdminView>>> {
    let model = mailboxes::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("邮箱不存在".to_string()))?;
    Ok(success(admin_view_for(&state, model).await?))
}

#[derive(Debug, Deserialize)]
pub struct CreateMailboxPayload {
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub local_part: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub user_id: Option<i64>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

fn full_address_from_local(local: &str, domain: &str) -> AppResult<(String, String, String)> {
    let local_part = validate_mail_local_part(local)?;
    let domain = validate_mail_domain(domain)?;
    let address = format!("{local_part}@{domain}");
    if address.len() > 255 {
        return Err(AppError::BadRequest(
            "邮箱地址不能超过 255 个字符".to_string(),
        ));
    }
    Ok((address, local_part, domain))
}

pub async fn create(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<CreateMailboxPayload>,
) -> AppResult<Json<ApiResponse<MailboxAdminView>>> {
    let policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    let address_input = non_empty(payload.address.as_deref());
    let local_input = non_empty(payload.local_part.as_deref());
    if address_input.is_some() && local_input.is_some() {
        return Err(AppError::BadRequest(
            "请只填写完整邮箱地址或邮箱前缀之一".to_string(),
        ));
    }

    let owner = match payload.user_id {
        Some(user_id) => Some(
            user::Entity::find_by_id(user_id)
                .one(&state.db)
                .await?
                .ok_or_else(|| AppError::BadRequest("绑定的用户不存在".to_string()))?,
        ),
        None => None,
    };
    if let Some(owner) = &owner {
        let existing = mailboxes::Entity::find()
            .filter(mailboxes::Column::UserId.eq(owner.id))
            .one(&state.db)
            .await?;
        if existing.is_some() {
            return Err(AppError::Conflict(
                "该用户已绑定其他邮箱，请先解绑原邮箱".to_string(),
            ));
        }
    }

    let status = non_empty(payload.status.as_deref())
        .unwrap_or(mailbox_service::STATUS_ACTIVE)
        .to_string();
    if !mailbox_service::valid_status(&status) {
        return Err(AppError::BadRequest(
            "邮箱状态只能是 active 或 disabled".to_string(),
        ));
    }
    let mut display_name = optional_text("显示名称", payload.display_name.as_deref(), 60)?;
    if display_name.is_none() {
        display_name = owner.as_ref().map(|owner| {
            owner
                .nickname
                .clone()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| owner.username.clone())
        });
    }
    let notes = optional_text("备注", payload.notes.as_deref(), 500)?;

    let requested = if let Some(raw) = address_input {
        if raw.contains('@') {
            Some(normalize_mailbox_address(raw)?)
        } else {
            Some(full_address_from_local(raw, &policy.domain)?)
        }
    } else if let Some(raw) = local_input {
        Some(full_address_from_local(raw, &policy.domain)?)
    } else {
        None
    };
    let (address, local_part, domain) = match requested {
        Some((address, local_part, domain)) => {
            if !mailbox_service::address_available(&state.db, &address, payload.user_id, None)
                .await?
            {
                return Err(AppError::Conflict(
                    "该邮箱地址已被其他邮箱或用户联系邮箱占用".to_string(),
                ));
            }
            (address, local_part, domain)
        }
        None => {
            let base = match &owner {
                Some(owner) => owner.username.clone(),
                None => format!("mail-{}", nanoid::nanoid!(8).to_ascii_lowercase()),
            };
            mailbox_service::next_available_address(
                &state.db,
                &base,
                &policy.domain,
                payload.user_id,
            )
            .await?
        }
    };

    let timestamp = now();
    let created = mailboxes::ActiveModel {
        id: sea_orm::NotSet,
        address: Set(address),
        local_part: Set(local_part),
        domain: Set(domain),
        display_name: Set(display_name),
        user_id: Set(payload.user_id),
        status: Set(status),
        source: Set(mailbox_service::SOURCE_ADMIN.to_string()),
        notes: Set(notes),
        created_at: Set(Some(timestamp)),
        updated_at: Set(Some(timestamp)),
    }
    .insert(&state.db)
    .await
    .map_err(|error| {
        if mailbox_service::is_unique_violation(&error) {
            AppError::Conflict("邮箱地址已存在或该用户已绑定其他邮箱".to_string())
        } else {
            AppError::from(error)
        }
    })?;
    Ok(success(MailboxAdminView::from_model(
        created,
        owner.as_ref(),
    )))
}

#[derive(Debug, Deserialize)]
pub struct UpdateMailboxPayload {
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub display_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub user_id: Option<Option<i64>>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub notes: Option<Option<String>>,
}

pub async fn update(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateMailboxPayload>,
) -> AppResult<Json<ApiResponse<MailboxAdminView>>> {
    let target = mailboxes::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("邮箱不存在".to_string()))?;

    let (address, local_part, domain) = match non_empty(payload.address.as_deref()) {
        Some(raw) => normalize_mailbox_address(raw)?,
        None if payload.address.is_some() => {
            return Err(AppError::BadRequest("邮箱地址不能为空".to_string()));
        }
        None => (
            target.address.clone(),
            target.local_part.clone(),
            target.domain.clone(),
        ),
    };
    let status = match non_empty(payload.status.as_deref()) {
        Some(status) => {
            if !mailbox_service::valid_status(status) {
                return Err(AppError::BadRequest(
                    "邮箱状态只能是 active 或 disabled".to_string(),
                ));
            }
            status.to_string()
        }
        None if payload.status.is_some() => {
            return Err(AppError::BadRequest("邮箱状态不能为空".to_string()));
        }
        None => target.status.clone(),
    };
    let display_name = match payload.display_name {
        Some(value) => optional_text("显示名称", value.as_deref(), 60)?,
        None => target.display_name.clone(),
    };
    let notes = match payload.notes {
        Some(value) => optional_text("备注", value.as_deref(), 500)?,
        None => target.notes.clone(),
    };
    let new_user_id = match payload.user_id {
        Some(value) => value,
        None => target.user_id,
    };

    // Load both owners so we can keep accounts recoverable and avoid dangling bindings.
    let previous_owner = load_owner(&state, target.user_id).await?;
    if let Some(user_id) = new_user_id {
        let new_owner = if target.user_id == Some(user_id) {
            previous_owner.clone()
        } else {
            load_owner(&state, Some(user_id)).await?
        };
        if new_owner.is_none() {
            return Err(AppError::BadRequest("绑定的用户不存在".to_string()));
        }
        if let Some(other) = mailboxes::Entity::find()
            .filter(mailboxes::Column::UserId.eq(user_id))
            .filter(mailboxes::Column::Id.ne(target.id))
            .one(&state.db)
            .await?
        {
            return Err(AppError::Conflict(format!(
                "该用户已绑定邮箱 {}，请先解绑",
                other.address
            )));
        }
    }
    if target.user_id.is_some()
        && target.user_id != new_user_id
        && let Some(owner) = &previous_owner
        && non_empty(owner.email.as_deref()).is_none()
    {
        return Err(AppError::BadRequest(
            "原绑定用户未填写联系邮箱，不能移除其唯一邮箱；请先为该用户补充联系邮箱".to_string(),
        ));
    }
    if !mailbox_service::address_available(&state.db, &address, new_user_id, Some(target.id))
        .await?
    {
        return Err(AppError::Conflict(
            "该邮箱地址已被其他邮箱或用户联系邮箱占用".to_string(),
        ));
    }

    let timestamp = now();
    let mut active = target.into_active_model();
    active.address = Set(address);
    active.local_part = Set(local_part);
    active.domain = Set(domain);
    active.display_name = Set(display_name);
    active.user_id = Set(new_user_id);
    active.status = Set(status);
    active.notes = Set(notes);
    active.updated_at = Set(Some(timestamp));
    let updated = active.update(&state.db).await.map_err(|error| {
        if mailbox_service::is_unique_violation(&error) {
            AppError::Conflict("邮箱地址已存在或该用户已绑定其他邮箱".to_string())
        } else {
            AppError::from(error)
        }
    })?;
    Ok(success(admin_view_for(&state, updated).await?))
}

pub async fn remove(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let target = mailboxes::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("邮箱不存在".to_string()))?;
    if let Some(owner) = load_owner(&state, target.user_id).await?
        && non_empty(owner.email.as_deref()).is_none()
    {
        return Err(AppError::BadRequest(
            "该用户未填写联系邮箱，不能删除其唯一邮箱；请先补充联系邮箱或解绑到其他账号"
                .to_string(),
        ));
    }
    // Removing a mailbox removes both inbox copies and its Sent records; collect content keys so
    // files shared with another mailbox's copy survive while unreferenced blobs are cleaned up.
    let inbox_ids = mail_messages::Entity::find()
        .filter(mail_messages::Column::MailboxId.eq(target.id))
        .all(&state.db)
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let sent_ids = mail_sent_messages::Entity::find()
        .filter(mail_sent_messages::Column::MailboxId.eq(target.id))
        .all(&state.db)
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let mut attachment_select = mail_attachments::Entity::find();
    if !inbox_ids.is_empty() {
        attachment_select = attachment_select.filter(
            Condition::any()
                .add(mail_attachments::Column::InboxMessageId.is_in(inbox_ids.clone()))
                .add(mail_attachments::Column::SentMessageId.is_in(sent_ids.clone())),
        );
    } else if !sent_ids.is_empty() {
        attachment_select = attachment_select
            .filter(mail_attachments::Column::SentMessageId.is_in(sent_ids.clone()));
    } else {
        attachment_select = attachment_select.filter(mail_attachments::Column::Id.eq(-1));
    }
    let attachment_rows = attachment_select.all(&state.db).await?;
    let cleanup_keys = attachment_rows
        .iter()
        .map(|row| row.storage_key.clone())
        .collect::<Vec<_>>();
    let attachment_ids = attachment_rows.iter().map(|row| row.id).collect::<Vec<_>>();
    let txn = state.db.begin().await?;
    if !attachment_ids.is_empty() {
        mail_attachments::Entity::delete_many()
            .filter(mail_attachments::Column::Id.is_in(attachment_ids))
            .exec(&txn)
            .await?;
    }
    mail_messages::Entity::delete_many()
        .filter(mail_messages::Column::MailboxId.eq(target.id))
        .exec(&txn)
        .await?;
    mail_sent_messages::Entity::delete_many()
        .filter(mail_sent_messages::Column::MailboxId.eq(target.id))
        .exec(&txn)
        .await?;
    mailboxes::Entity::delete_by_id(target.id)
        .exec(&txn)
        .await?;
    txn.commit().await?;
    attachment_service::cleanup_keys(&state, &cleanup_keys).await;
    Ok(success(true))
}

#[derive(Debug, Serialize)]
pub struct MailboxStatsView {
    pub total: u64,
    pub active: u64,
    pub disabled: u64,
    pub bound: u64,
    pub unbound: u64,
    pub auto_assigned: u64,
}

pub async fn stats(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<MailboxStatsView>>> {
    let total = mailboxes::Entity::find().count(&state.db).await?;
    let active = mailboxes::Entity::find()
        .filter(mailboxes::Column::Status.eq(mailbox_service::STATUS_ACTIVE))
        .count(&state.db)
        .await?;
    let bound = mailboxes::Entity::find()
        .filter(mailboxes::Column::UserId.is_not_null())
        .count(&state.db)
        .await?;
    let auto_assigned = mailboxes::Entity::find()
        .filter(mailboxes::Column::Source.eq(mailbox_service::SOURCE_AUTO))
        .count(&state.db)
        .await?;
    Ok(success(MailboxStatsView {
        total,
        active,
        disabled: total.saturating_sub(active),
        bound,
        unbound: total.saturating_sub(bound),
        auto_assigned,
    }))
}

pub async fn config(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<MailboxPolicyView>>> {
    let policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    Ok(success(policy))
}

pub async fn update_config(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<MailboxPolicyView>,
) -> AppResult<Json<ApiResponse<MailboxPolicyView>>> {
    Ok(success(apply_policy_update(&state, payload).await?))
}

/// Validate and persist mailbox allocation policy; reused by the unified control API.
pub async fn apply_policy_update(
    state: &AppState,
    payload: MailboxPolicyView,
) -> AppResult<MailboxPolicyView> {
    let domain = validate_mail_domain(&payload.domain)?;
    let policy = MailboxPolicyView {
        domain,
        auto_assign: payload.auto_assign,
    };
    mailbox_service::save_policy(&state.db, &policy).await?;
    // With no explicit MTA hostname saved, the MTA follows this mailbox domain as its default.
    state.notify_inbound_changed();
    Ok(policy)
}

pub async fn inbound_config(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<InboundSettingsView>>> {
    let settings =
        mta_settings::load(&state.db, &state.config.inbound_smtp, &state.config.mailbox).await?;
    let policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    let runtime = mail_settings::load_runtime(&state.db, &state.config).await?;
    Ok(success(mta_settings::attach_dns_guide(
        settings.view(),
        &policy.domain,
        runtime.public_ip.as_deref(),
    )))
}

pub async fn update_inbound_config(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<InboundSettingsUpdate>,
) -> AppResult<Json<ApiResponse<InboundSettingsView>>> {
    Ok(success(apply_inbound_update(&state, payload).await?))
}

/// Validate and persist inbound MTA settings; reused by the unified control API.
pub async fn apply_inbound_update(
    state: &AppState,
    payload: InboundSettingsUpdate,
) -> AppResult<InboundSettingsView> {
    let existing =
        mta_settings::load(&state.db, &state.config.inbound_smtp, &state.config.mailbox).await?;
    let updated = mta_settings::validate_update(existing, payload)?;
    mta_settings::save(&state.db, &updated).await?;
    state.notify_inbound_changed();
    let policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    let runtime = mail_settings::load_runtime(&state.db, &state.config).await?;
    Ok(mta_settings::attach_dns_guide(
        updated.view(),
        &policy.domain,
        runtime.public_ip.as_deref(),
    ))
}

/// Admin-editable outbound transport, attachment limits and diagnostic/DNS settings.
pub async fn delivery_config(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<MailRuntimeView>>> {
    let runtime = mail_settings::load_runtime(&state.db, &state.config).await?;
    Ok(success(runtime.view()))
}

pub async fn update_delivery_config(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<UpdateMailRuntimePayload>,
) -> AppResult<Json<ApiResponse<MailRuntimeView>>> {
    let runtime = mail_settings::save_runtime(&state, payload).await?;
    Ok(success(runtime.view()))
}

#[derive(Debug, Deserialize)]
pub struct UserOptionsQuery {
    pub keyword: Option<String>,
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct MailboxUserOptionView {
    pub id: i64,
    pub username: String,
    pub nickname: String,
    pub email: Option<String>,
    pub mailbox_id: Option<i64>,
    pub mailbox_address: Option<String>,
}

pub async fn user_options(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<UserOptionsQuery>,
) -> AppResult<Json<ApiResponse<Vec<MailboxUserOptionView>>>> {
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let mut select = user::Entity::find();
    if let Some(keyword) = non_empty(query.keyword.as_deref()) {
        if keyword.chars().count() > 60 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 60 个字符".to_string(),
            ));
        }
        let pattern = format!("%{keyword}%");
        select = select.filter(
            Condition::any()
                .add(user::Column::Username.like(&pattern))
                .add(user::Column::Nickname.like(&pattern))
                .add(user::Column::Email.like(&pattern)),
        );
    }
    let rows = select
        .order_by(user::Column::Id, sea_orm::Order::Asc)
        .limit(limit)
        .all(&state.db)
        .await?;
    let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
    let mut mailbox_by_user: HashMap<i64, mailboxes::Model> = HashMap::new();
    if !ids.is_empty() {
        for mailbox in mailboxes::Entity::find()
            .filter(mailboxes::Column::UserId.is_in(ids))
            .all(&state.db)
            .await?
        {
            if let Some(user_id) = mailbox.user_id {
                mailbox_by_user.insert(user_id, mailbox);
            }
        }
    }
    let items = rows
        .into_iter()
        .map(|row| {
            let mailbox = mailbox_by_user.remove(&row.id);
            let nickname = row
                .nickname
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| row.username.clone());
            MailboxUserOptionView {
                id: row.id,
                username: row.username,
                nickname,
                email: row.email,
                mailbox_id: mailbox.as_ref().map(|item| item.id),
                mailbox_address: mailbox.map(|item| item.address),
            }
        })
        .collect();
    Ok(success(items))
}
