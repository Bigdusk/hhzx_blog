use std::time::Duration;

use axum::{Extension, Json, extract::State};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, IntoActiveModel, PaginatorTrait,
    QueryFilter, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    database,
    dto::UserView,
    entity::{mailboxes, roles, user, user_roles},
    error::{AppError, AppResult},
    extract::ClientIp,
    response::{ApiResponse, success},
    services::{
        analytics::{StatField, bump_daily_stat},
        mail::{
            find_valid_email_token, invalidate_email_tokens, mark_email_token_used,
            send_password_reset_email, send_verification_email,
        },
        mailboxes::{self as mailbox_service, UserMailboxView},
        notifications::create_notification,
    },
    state::AppState,
    utils::{
        jwt, now,
        password::{hash_password, legacy_password_matches, verify_password},
        text::{
            optional_text, required_text, validate_email, validate_password, validate_username,
        },
    },
};

/// Serializes first-run installation inside one API process. The zero-user check is repeated inside
/// the database transaction below; together they close the check-then-hash-then-insert race.
static SETUP_INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    #[serde(default)]
    pub email: Option<String>,
    pub password: String,
    pub nickname: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProfileResponse {
    pub user: UserView,
    pub roles: Vec<String>,
    pub permissions: Vec<String>,
    pub mailbox: Option<UserMailboxView>,
}

#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub token: String,
    #[serde(flatten)]
    pub profile: ProfileResponse,
}

fn profile_response(auth: &AuthUser, mailbox: Option<UserMailboxView>) -> ProfileResponse {
    let mut permissions: Vec<String> = auth.permissions.iter().cloned().collect();
    permissions.sort();
    ProfileResponse {
        user: UserView::from(auth.user.clone()),
        roles: auth.roles.clone(),
        permissions,
        mailbox,
    }
}

pub async fn issue_auth_response(
    state: &AppState,
    current_user: user::Model,
) -> AppResult<AuthResponse> {
    let token = jwt::create_token(
        current_user.id,
        &current_user.username,
        &current_user.password,
        &state.config.jwt_secret,
        state.config.jwt_ttl_hours,
    )?;
    let (roles, permissions) = crate::auth::load_user_access(&state.db, current_user.id).await?;
    let mailbox = mailbox_service::find_for_user(&state.db, current_user.id)
        .await?
        .map(UserMailboxView::from);
    let profile = profile_response(
        &AuthUser {
            user: current_user,
            roles,
            permissions,
        },
        mailbox,
    );
    Ok(AuthResponse { token, profile })
}

pub async fn login(
    State(state): State<AppState>,
    client: ClientIp,
    Json(payload): Json<LoginRequest>,
) -> AppResult<Json<ApiResponse<AuthResponse>>> {
    let account = payload.username.trim().to_lowercase();
    if account.is_empty() || payload.password.is_empty() {
        return Err(AppError::BadRequest("请输入用户名和密码".to_string()));
    }
    if !state
        .limiter
        .check(&format!("login:{}", client.0), 30, Duration::from_secs(300))
    {
        return Err(AppError::TooManyRequests(
            "登录尝试过于频繁，请稍后再试".to_string(),
        ));
    }

    let found_by_account = user::Entity::find()
        .filter(
            Condition::any()
                .add(user::Column::Username.eq(payload.username.trim()))
                .add(user::Column::Email.eq(account.clone())),
        )
        .one(&state.db)
        .await?;
    let found_by_mailbox = match found_by_account {
        Some(account_user) => Some(account_user),
        None => match mailbox_service::find_active_by_address(&state.db, &account).await? {
            Some(mailbox) => match mailbox.user_id {
                Some(user_id) => user::Entity::find_by_id(user_id).one(&state.db).await?,
                None => None,
            },
            None => None,
        },
    };

    let Some(mut current_user) = found_by_mailbox else {
        return Err(AppError::Unauthorized("用户名或密码错误".to_string()));
    };

    let valid = if legacy_password_matches(&payload.password, &current_user.password) {
        let upgraded = hash_password(payload.password.clone()).await?;
        let mut active = current_user.clone().into_active_model();
        active.password = Set(upgraded.clone());
        active.update_time = Set(Some(now()));
        current_user.password = upgraded;
        let _ = active.update(&state.db).await?;
        true
    } else {
        verify_password(payload.password.clone(), current_user.password.clone()).await
    };

    if !valid {
        return Err(AppError::Unauthorized("用户名或密码错误".to_string()));
    }

    Ok(success(issue_auth_response(&state, current_user).await?))
}

pub async fn register(
    State(state): State<AppState>,
    client: ClientIp,
    Json(payload): Json<RegisterRequest>,
) -> AppResult<Json<ApiResponse<AuthResponse>>> {
    if user::Entity::find().count(&state.db).await? == 0 {
        return Err(AppError::Conflict(
            "站点尚未完成首次安装，请先创建管理员账号".to_string(),
        ));
    }
    if !crate::services::features::effective(&state)
        .await?
        .registration_enabled
    {
        return Err(AppError::Forbidden("注册功能暂未开放".to_string()));
    }
    if !state.limiter.check(
        &format!("register:{}", client.0),
        10,
        Duration::from_secs(600),
    ) {
        return Err(AppError::TooManyRequests(
            "注册请求过于频繁，请稍后再试".to_string(),
        ));
    }
    let username = validate_username(&payload.username)?;
    let email = match payload
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(validate_email(value)?),
        None => None,
    };
    let mailbox_policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    if email.is_none() && !mailbox_policy.auto_assign {
        return Err(AppError::BadRequest("请填写邮箱".to_string()));
    }
    if let Some(email_value) = &email
        && mailboxes::Entity::find()
            .filter(mailboxes::Column::Address.eq(email_value.clone()))
            .one(&state.db)
            .await?
            .is_some()
    {
        return Err(AppError::Conflict("该邮箱已被使用".to_string()));
    }
    validate_password(&payload.password)?;
    let nickname = optional_text("昵称", payload.nickname.as_deref(), 30)?
        .unwrap_or_else(|| "新朋友".to_string());

    let mut exists_query = user::Entity::find();
    exists_query = match &email {
        Some(email) => exists_query.filter(
            Condition::any()
                .add(user::Column::Username.eq(username.clone()))
                .add(user::Column::Email.eq(email.clone())),
        ),
        None => exists_query.filter(user::Column::Username.eq(username.clone())),
    };
    let exists = exists_query.one(&state.db).await?;
    if exists.is_some() {
        return Err(AppError::Conflict("用户名或邮箱已被使用".to_string()));
    }

    let password_hash = hash_password(payload.password).await?;
    let timestamp = now();
    let txn = state.db.begin().await?;
    let created = user::ActiveModel {
        id: sea_orm::NotSet,
        username: Set(username),
        password: Set(password_hash),
        email: Set(email),
        nickname: Set(Some(nickname)),
        avatar: Set(None),
        create_time: Set(Some(timestamp)),
        update_time: Set(Some(timestamp)),
        email_verified: Set(false),
    }
    .insert(&txn)
    .await
    .map_err(|error| {
        let message = error.to_string().to_lowercase();
        if message.contains("unique") || message.contains("duplicate") {
            AppError::Conflict("用户名或邮箱已被使用".to_string())
        } else {
            AppError::from(error)
        }
    })?;

    let default_role = roles::Entity::find()
        .filter(roles::Column::RoleName.eq("用户"))
        .one(&txn)
        .await?
        .ok_or_else(|| {
            AppError::Internal(anyhow::anyhow!("默认角色“用户”不存在，请先初始化数据库"))
        })?;
    user_roles::ActiveModel {
        id: sea_orm::NotSet,
        user_id: Set(created.id),
        role_id: Set(default_role.id),
    }
    .insert(&txn)
    .await?;
    if mailbox_policy.auto_assign {
        mailbox_service::provision_for_user(
            &txn,
            created.id,
            &created.username,
            created.nickname.as_deref(),
            &mailbox_policy.domain,
        )
        .await?;
    }
    txn.commit().await?;

    let _ = bump_daily_stat(&state.db, StatField::Users, 1).await;
    let _ = send_verification_email(&state, &created).await;
    Ok(success(issue_auth_response(&state, created).await?))
}

#[derive(Debug, Deserialize)]
pub struct SetupRequest {
    pub site_name: String,
    pub site_description: Option<String>,
    pub admin_username: String,
    pub admin_email: String,
    pub admin_password: String,
    pub admin_nickname: Option<String>,
    /// Required only when the operator configured `SETUP_TOKEN` for a fresh public deployment.
    #[serde(default)]
    pub setup_token: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SetupStatus {
    pub needs_setup: bool,
}

pub async fn setup_status(
    State(state): State<AppState>,
) -> AppResult<Json<ApiResponse<SetupStatus>>> {
    let needs_setup = user::Entity::find().count(&state.db).await? == 0;
    Ok(success(SetupStatus { needs_setup }))
}

pub async fn setup_install(
    State(state): State<AppState>,
    client: ClientIp,
    Json(payload): Json<SetupRequest>,
) -> AppResult<Json<ApiResponse<AuthResponse>>> {
    if let Some(expected) = state.config.setup_token.as_deref() {
        let supplied = payload.setup_token.as_deref().unwrap_or_default();
        if !constant_time_eq(supplied.as_bytes(), expected.as_bytes()) {
            return Err(AppError::Forbidden(
                "安装令牌不正确，请查看服务端 SETUP_TOKEN 配置".to_string(),
            ));
        }
    }
    if !state
        .limiter
        .check("setup:install", 10, Duration::from_secs(600))
    {
        return Err(AppError::TooManyRequests(
            "安装请求过于频繁，请稍后再试".to_string(),
        ));
    }
    let _setup_guard = SETUP_INSTALL_LOCK.lock().await;
    if user::Entity::find().count(&state.db).await? > 0 {
        return Err(AppError::Conflict(
            "站点已经完成初始化，不能重复安装".to_string(),
        ));
    }
    let site_name = required_text("站点名称", &payload.site_name, 1, 40)?;
    let site_description = optional_text("站点描述", payload.site_description.as_deref(), 160)?;
    let username = validate_username(&payload.admin_username)?;
    let email = validate_email(&payload.admin_email)?;
    validate_password(&payload.admin_password)?;
    let nickname = optional_text("管理员昵称", payload.admin_nickname.as_deref(), 30)?
        .unwrap_or_else(|| "站长".to_string());
    database::ensure_base_rbac(&state.db)
        .await
        .map_err(AppError::Internal)?;

    let password_hash = hash_password(payload.admin_password).await?;
    let mailbox_policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    let timestamp = now();
    let txn = state.db.begin().await?;
    // Re-check after acquiring the transaction connection. On SQLite this also waits behind any
    // concurrent installer; on MySQL the in-process mutex serializes the normal single-API setup.
    if user::Entity::find().count(&txn).await? > 0 {
        return Err(AppError::Conflict(
            "站点已经完成初始化，不能重复安装".to_string(),
        ));
    }
    let admin_role = roles::Entity::find()
        .filter(roles::Column::RoleName.eq("管理员"))
        .one(&txn)
        .await?
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("管理员角色缺失")))?;
    let created = user::ActiveModel {
        id: sea_orm::NotSet,
        username: Set(username),
        password: Set(password_hash),
        email: Set(Some(email)),
        nickname: Set(Some(nickname)),
        avatar: Set(None),
        create_time: Set(Some(timestamp)),
        update_time: Set(Some(timestamp)),
        email_verified: Set(true),
    }
    .insert(&txn)
    .await?;
    user_roles::ActiveModel {
        id: sea_orm::NotSet,
        user_id: Set(created.id),
        role_id: Set(admin_role.id),
    }
    .insert(&txn)
    .await?;
    if mailbox_policy.auto_assign {
        mailbox_service::provision_for_user(
            &txn,
            created.id,
            &created.username,
            created.nickname.as_deref(),
            &mailbox_policy.domain,
        )
        .await?;
    }
    txn.commit().await?;

    crate::controller::settings_controller::ensure_default_settings(&state.db).await?;
    crate::controller::settings_controller::upsert_setting(&state.db, "site_name", &site_name)
        .await?;
    if let Some(description) = site_description {
        crate::controller::settings_controller::upsert_setting(
            &state.db,
            "site_description",
            &description,
        )
        .await?;
        crate::controller::settings_controller::upsert_setting(
            &state.db,
            "hero_description",
            &description,
        )
        .await?;
    }
    crate::controller::settings_controller::upsert_setting(
        &state.db,
        "author_name",
        &created
            .nickname
            .clone()
            .unwrap_or_else(|| created.username.clone()),
    )
    .await?;
    crate::controller::settings_controller::upsert_setting(
        &state.db,
        "footer_text",
        &format!("{site_name} · 用文字记录成长"),
    )
    .await?;
    if crate::entity::category::Entity::find()
        .count(&state.db)
        .await?
        == 0
    {
        use sea_orm::ActiveModelTrait;
        crate::entity::category::ActiveModel {
            id: sea_orm::NotSet,
            category_name: Set("默认".to_string()),
            ioc: Set(Some("🌱".to_string())),
            create_time: Set(Some(timestamp)),
            update_time: Set(Some(timestamp)),
        }
        .insert(&state.db)
        .await?;
    }
    state.invalidate_settings_cache();
    state.invalidate_content_cache();
    let _ = bump_daily_stat(&state.db, StatField::Users, 1).await;
    let _ = crate::entity::audit_logs::ActiveModel {
        id: sea_orm::NotSet,
        user_id: Set(Some(created.id)),
        username: Set(Some(created.username.clone())),
        action: Set("setup.install".to_string()),
        resource_type: Set(Some("site".to_string())),
        resource_id: Set(None),
        detail: Set(Some(format!(
            "首次安装完成，管理员 {}，IP {}",
            created.username, client.0
        ))),
        ip: Set(Some(client.0.clone())),
        created_at: Set(Some(now())),
    }
    .insert(&state.db)
    .await;
    Ok(success(issue_auth_response(&state, created).await?))
}

pub async fn me(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<ProfileResponse>>> {
    let mailbox = mailbox_service::find_for_user(&state.db, auth.user.id)
        .await?
        .map(UserMailboxView::from);
    Ok(success(profile_response(&auth, mailbox)))
}

#[derive(Debug, Deserialize)]
pub struct UpdateProfileRequest {
    pub nickname: String,
    #[serde(default)]
    pub email: Option<String>,
    pub avatar: Option<String>,
    /// Required when the contact e-mail address changes. A bearer token alone must not be enough
    /// to turn a temporary session into permanent account ownership.
    #[serde(default)]
    pub current_password: Option<String>,
}

pub async fn update_profile(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<UpdateProfileRequest>,
) -> AppResult<Json<ApiResponse<ProfileResponse>>> {
    let nickname = required_text("昵称", &payload.nickname, 1, 30)?;
    let email = match payload
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(validate_email(value)?),
        None => None,
    };
    if email.is_none()
        && mailbox_service::find_for_user(&state.db, auth.user.id)
            .await?
            .is_none()
    {
        return Err(AppError::BadRequest(
            "请填写联系邮箱，或联系管理员分配邮箱地址".to_string(),
        ));
    }
    let avatar =
        crate::utils::text::validate_optional_url("头像地址", payload.avatar.as_deref(), 1000)?;

    if let Some(email_value) = &email {
        if let Some(mailbox) = mailboxes::Entity::find()
            .filter(mailboxes::Column::Address.eq(email_value.clone()))
            .one(&state.db)
            .await?
            && mailbox.user_id != Some(auth.user.id)
        {
            return Err(AppError::Conflict(
                "该地址已是站内邮箱，不能作为其他账号的联系邮箱".to_string(),
            ));
        }
        let conflict = user::Entity::find()
            .filter(user::Column::Email.eq(email_value.clone()))
            .filter(user::Column::Id.ne(auth.user.id))
            .one(&state.db)
            .await?;
        if conflict.is_some() {
            return Err(AppError::Conflict("该邮箱已被其他账号使用".to_string()));
        }
    }
    let email_changed = auth.user.email.as_deref() != email.as_deref();
    if email_changed {
        let current_password = payload.current_password.as_deref().unwrap_or_default();
        if current_password.is_empty() {
            return Err(AppError::BadRequest(
                "修改联系邮箱需要验证当前密码".to_string(),
            ));
        }
        let current_valid = legacy_password_matches(current_password, &auth.user.password)
            || verify_password(current_password.to_string(), auth.user.password.clone()).await;
        if !current_valid {
            return Err(AppError::BadRequest("当前密码不正确".to_string()));
        }
    }

    let mut active = auth.user.clone().into_active_model();
    active.nickname = Set(Some(nickname));
    active.email = Set(email.clone());
    active.avatar = Set(avatar);
    active.update_time = Set(Some(now()));
    if email_changed {
        active.email_verified = Set(false);
    }
    if email_changed {
        // Reset tokens issued for the previous address must never survive an address change.
        invalidate_email_tokens(&state.db, auth.user.id, "reset").await?;
    }
    let updated = active.update(&state.db).await?;
    if email_changed && email.is_some() {
        let _ = send_verification_email(&state, &updated).await;
    }
    let mailbox = mailbox_service::find_for_user(&state.db, updated.id)
        .await?
        .map(UserMailboxView::from);
    let profile = profile_response(
        &AuthUser {
            user: updated,
            roles: auth.roles,
            permissions: auth.permissions,
        },
        mailbox,
    );
    Ok(success(profile))
}

#[derive(Debug, Deserialize)]
pub struct VerifyEmailRequest {
    pub token: String,
}

pub async fn verify_email(
    State(state): State<AppState>,
    Json(payload): Json<VerifyEmailRequest>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let token = find_valid_email_token(&state.db, payload.token.trim(), "verify")
        .await?
        .ok_or_else(|| AppError::BadRequest("验证链接无效或已过期".to_string()))?;
    let Some(mut model) = user::Entity::find_by_id(token.user_id)
        .one(&state.db)
        .await?
    else {
        return Err(AppError::BadRequest("用户不存在".to_string()));
    };
    if model.email.as_deref() != Some(token.email.as_str()) {
        return Err(AppError::BadRequest(
            "邮箱已变更，请重新发送验证邮件".to_string(),
        ));
    }
    let mut active = model.clone().into_active_model();
    active.email_verified = Set(true);
    active.update_time = Set(Some(now()));
    model.email_verified = true;
    active.update(&state.db).await?;
    mark_email_token_used(&state.db, token).await?;
    let _ = create_notification(
        &state,
        model.id,
        "system",
        "邮箱验证成功",
        "你的邮箱已通过验证，可以接收回复和订阅通知。",
        Some("/admin/profile"),
    )
    .await;
    Ok(success(true))
}

pub async fn resend_verification(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<bool>>> {
    if auth.user.email_verified {
        return Err(AppError::BadRequest("邮箱已经验证过了".to_string()));
    }
    let Some(_email) = auth.user.email.as_deref() else {
        return Err(AppError::BadRequest("请先填写邮箱".to_string()));
    };
    if !state.limiter.check(
        &format!("verify-resend:{}", auth.user.id),
        5,
        Duration::from_secs(600),
    ) {
        return Err(AppError::TooManyRequests(
            "发送过于频繁，请稍后再试".to_string(),
        ));
    }
    send_verification_email(&state, &auth.user).await?;
    Ok(success(true))
}

#[derive(Debug, Deserialize)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

pub async fn forgot_password(
    State(state): State<AppState>,
    client: ClientIp,
    Json(payload): Json<ForgotPasswordRequest>,
) -> AppResult<Json<ApiResponse<bool>>> {
    if !state.limiter.check(
        &format!("forgot:{}", client.0),
        10,
        Duration::from_secs(900),
    ) {
        return Err(AppError::TooManyRequests(
            "请求过于频繁，请稍后再试".to_string(),
        ));
    }
    let email = validate_email(&payload.email)?;
    if let Some(model) = user::Entity::find()
        .filter(user::Column::Email.eq(email))
        .filter(user::Column::EmailVerified.eq(true))
        .one(&state.db)
        .await?
    {
        let _ = send_password_reset_email(&state, &model).await;
        let _ = create_notification(
            &state,
            model.id,
            "system",
            "收到重置密码请求",
            "如果这不是你本人的操作，请尽快修改密码并检查账号安全。",
            Some("/admin/profile"),
        )
        .await;
    }
    // Do not reveal whether the email exists.
    Ok(success(true))
}

#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    pub token: String,
    pub new_password: String,
}

pub async fn reset_password(
    State(state): State<AppState>,
    Json(payload): Json<ResetPasswordRequest>,
) -> AppResult<Json<ApiResponse<bool>>> {
    validate_password(&payload.new_password)?;
    let token = find_valid_email_token(&state.db, payload.token.trim(), "reset")
        .await?
        .ok_or_else(|| AppError::BadRequest("重置链接无效或已过期".to_string()))?;
    let Some(model) = user::Entity::find_by_id(token.user_id)
        .one(&state.db)
        .await?
    else {
        return Err(AppError::BadRequest("用户不存在".to_string()));
    };
    if !model.email_verified || model.email.as_deref() != Some(token.email.as_str()) {
        return Err(AppError::BadRequest(
            "重置链接与当前已验证邮箱不匹配，请重新申请".to_string(),
        ));
    }
    let hash = hash_password(payload.new_password).await?;
    let mut active = model.clone().into_active_model();
    active.password = Set(hash);
    active.update_time = Set(Some(now()));
    active.update(&state.db).await?;
    mark_email_token_used(&state.db, token).await?;
    let _ = create_notification(
        &state,
        model.id,
        "system",
        "密码已重置",
        "你的登录密码刚刚被重置。如果这不是你本人的操作，请立即联系管理员。",
        Some("/admin/profile"),
    )
    .await;
    Ok(success(true))
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

pub async fn change_password(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<ChangePasswordRequest>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let current_valid = legacy_password_matches(&payload.current_password, &auth.user.password)
        || verify_password(payload.current_password.clone(), auth.user.password.clone()).await;
    if !current_valid {
        return Err(AppError::BadRequest("当前密码不正确".to_string()));
    }
    validate_password(&payload.new_password)?;
    if payload.current_password == payload.new_password {
        return Err(AppError::BadRequest("新密码不能与当前密码相同".to_string()));
    }
    let hash = hash_password(payload.new_password).await?;
    let mut active = auth.user.into_active_model();
    active.password = Set(hash);
    active.update_time = Set(Some(now()));
    active.update(&state.db).await?;
    Ok(success(true))
}
