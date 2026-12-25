use std::collections::HashSet;

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, QueryOrder, Set, TransactionTrait, sea_query::Expr,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{AuthUser, load_user_access, permission_codes_for_role},
    dto::UserView,
    entity::{
        article, comment, mailboxes, permissions, roles, roles_permissions, user, user_roles,
    },
    error::{AppError, AppResult},
    response::{ApiResponse, PageData, normalize_page, success},
    state::AppState,
    utils::{
        now,
        password::hash_password,
        text::{required_text, validate_email, validate_optional_url, validate_password},
    },
};

/// A delegated user manager may only operate on accounts whose effective permissions are a subset
/// of their own. Wildcard administrators keep full control; users may always edit themselves.
async fn ensure_can_manage_account(
    auth: &AuthUser,
    db: &sea_orm::DatabaseConnection,
    target_id: i64,
) -> AppResult<()> {
    if auth.can("*") || target_id == auth.user.id {
        return Ok(());
    }
    let (_, target_permissions) = load_user_access(db, target_id).await?;
    if target_permissions
        .iter()
        .any(|permission| !auth.can(permission))
    {
        return Err(AppError::Forbidden(
            "不能修改权限高于或不同于当前账号的用户".to_string(),
        ));
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct UserAdminView {
    pub id: i64,
    pub username: String,
    pub email: Option<String>,
    pub nickname: String,
    pub avatar: Option<String>,
    pub email_verified: bool,
    pub role_id: Option<i64>,
    pub role_name: String,
    pub created_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UserQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserPayload {
    pub nickname: String,
    #[serde(default)]
    pub email: Option<String>,
    pub avatar: Option<String>,
    pub role_id: Option<i64>,
    pub email_verified: Option<bool>,
    pub new_password: Option<String>,
}

async fn user_role<C: ConnectionTrait>(db: &C, user_id: i64) -> AppResult<Option<(i64, String)>> {
    let Some(link) = user_roles::Entity::find()
        .filter(user_roles::Column::UserId.eq(user_id))
        .one(db)
        .await?
    else {
        return Ok(None);
    };
    let role = roles::Entity::find_by_id(link.role_id).one(db).await?;
    Ok(role.map(|role| (role.id, role.role_name)))
}

async fn role_has_wildcard<C: ConnectionTrait>(db: &C, role_id: i64) -> AppResult<bool> {
    let links = roles_permissions::Entity::find()
        .filter(roles_permissions::Column::RolesId.eq(role_id))
        .all(db)
        .await?;
    let ids: Vec<i64> = links
        .iter()
        .filter_map(|link| link.permissions_id)
        .collect();
    if ids.is_empty() {
        return Ok(false);
    }
    let rows = permissions::Entity::find()
        .filter(permissions::Column::Id.is_in(ids))
        .all(db)
        .await?;
    Ok(rows.iter().any(|permission| {
        permission.permission_name == "*" || permission.description.as_deref() == Some("*")
    }))
}

async fn count_admins<C: ConnectionTrait>(db: &C) -> AppResult<usize> {
    let all_permissions = permissions::Entity::find().all(db).await?;
    let wildcard_ids: Vec<i64> = all_permissions
        .iter()
        .filter(|permission| {
            permission.permission_name == "*" || permission.description.as_deref() == Some("*")
        })
        .map(|permission| permission.id)
        .collect();
    if wildcard_ids.is_empty() {
        return Ok(0);
    }
    let rp_links = roles_permissions::Entity::find()
        .filter(roles_permissions::Column::PermissionsId.is_in(wildcard_ids))
        .all(db)
        .await?;
    let role_ids: Vec<i64> = rp_links.iter().filter_map(|link| link.roles_id).collect();
    if role_ids.is_empty() {
        return Ok(0);
    }
    let user_links = user_roles::Entity::find()
        .filter(user_roles::Column::RoleId.is_in(role_ids))
        .all(db)
        .await?;
    let unique: HashSet<i64> = user_links.iter().map(|link| link.user_id).collect();
    Ok(unique.len())
}

async fn build_admin_view<C: ConnectionTrait>(
    db: &C,
    model: user::Model,
) -> AppResult<UserAdminView> {
    let role = user_role(db, model.id).await?;
    let view = UserView::from(model);
    Ok(UserAdminView {
        id: view.id,
        username: view.username,
        email: view.email,
        nickname: view.nickname,
        avatar: view.avatar,
        email_verified: view.email_verified,
        role_id: role.as_ref().map(|(id, _)| *id),
        role_name: role
            .map(|(_, name)| name)
            .unwrap_or_else(|| "未分配角色".to_string()),
        created_at: view.created_at,
    })
}

pub async fn list(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<UserQuery>,
) -> AppResult<Json<ApiResponse<PageData<UserAdminView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 10, 100);
    let mut select = user::Entity::find();
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if keyword.chars().count() > 50 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 50 个字符".to_string(),
            ));
        }
        let pattern = format!("%{keyword}%");
        select = select.filter(
            Condition::any()
                .add(user::Column::Username.like(&pattern))
                .add(user::Column::Email.like(&pattern))
                .add(user::Column::Nickname.like(&pattern)),
        );
    }
    let paginator = select
        .order_by(user::Column::Id, sea_orm::Order::Asc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(build_admin_view(&state.db, row).await?);
    }
    Ok(success(PageData::new(items, total, page, size)))
}

pub async fn update(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateUserPayload>,
) -> AppResult<Json<ApiResponse<UserAdminView>>> {
    let target = user::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("用户不存在".to_string()))?;
    ensure_can_manage_account(&auth, &state.db, target.id).await?;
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
    let avatar = validate_optional_url("头像地址", payload.avatar.as_deref(), 500)?;

    if email.is_none()
        && mailboxes::Entity::find()
            .filter(mailboxes::Column::UserId.eq(id))
            .one(&state.db)
            .await?
            .is_none()
    {
        return Err(AppError::BadRequest(
            "该用户尚未分配邮箱，请先填写联系邮箱".to_string(),
        ));
    }
    if let Some(email_value) = &email {
        if let Some(mailbox) = mailboxes::Entity::find()
            .filter(mailboxes::Column::Address.eq(email_value.clone()))
            .one(&state.db)
            .await?
            && mailbox.user_id != Some(id)
        {
            return Err(AppError::Conflict(
                "该地址已是站内邮箱，不能作为其他账号的联系邮箱".to_string(),
            ));
        }
        let conflict = user::Entity::find()
            .filter(user::Column::Email.eq(email_value.clone()))
            .filter(user::Column::Id.ne(id))
            .one(&state.db)
            .await?;
        if conflict.is_some() {
            return Err(AppError::Conflict("该邮箱已被其他账号使用".to_string()));
        }
    }
    let email_changed = target.email.as_deref() != email.as_deref();

    let target_role = user_role(&state.db, id).await?;
    let requested_role_id = payload
        .role_id
        .or_else(|| target_role.as_ref().map(|(role_id, _)| *role_id));
    if let Some(role_id) = payload.role_id {
        let role = roles::Entity::find_by_id(role_id)
            .one(&state.db)
            .await?
            .ok_or_else(|| AppError::BadRequest("所选角色不存在".to_string()))?;
        if target_role.as_ref().map(|(current, _)| *current) != Some(role_id) {
            if id == auth.user.id {
                return Err(AppError::BadRequest(
                    "不能修改自己的角色，请联系其他管理员".to_string(),
                ));
            }
            if !auth.can("role:manage") {
                return Err(AppError::Forbidden(
                    "修改用户角色需要角色管理权限".to_string(),
                ));
            }
            let granted_codes = permission_codes_for_role(&state.db, role.id).await?;
            if !auth.can("*") && granted_codes.iter().any(|permission| !auth.can(permission)) {
                return Err(AppError::Forbidden(
                    "不能分配拥有当前账号不具备权限的角色".to_string(),
                ));
            }
            let was_admin = role_has_wildcard(&state.db, role_id).await?;
            let target_was_admin = match &target_role {
                Some((current, _)) => role_has_wildcard(&state.db, *current).await?,
                None => false,
            };
            if target_was_admin && !was_admin && count_admins(&state.db).await? <= 1 {
                return Err(AppError::Forbidden("必须至少保留一名管理员".to_string()));
            }
        }
    }

    let password_hash = match payload
        .new_password
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(password) => {
            validate_password(password)?;
            Some(hash_password(password.to_string()).await?)
        }
        None => None,
    };

    let txn = state.db.begin().await?;
    let previous_verified = target.email_verified;
    let mut active = target.into_active_model();
    active.nickname = Set(Some(nickname));
    active.email = Set(email);
    active.avatar = Set(avatar);
    active.email_verified = Set(payload.email_verified.unwrap_or(if email_changed {
        false
    } else {
        previous_verified
    }));
    active.update_time = Set(Some(now()));
    if let Some(hash) = password_hash {
        active.password = Set(hash);
    }
    let updated = active.update(&txn).await?;
    if let Some(role_id) = requested_role_id
        && target_role.as_ref().map(|(current, _)| *current) != Some(role_id)
    {
        user_roles::Entity::delete_many()
            .filter(user_roles::Column::UserId.eq(id))
            .exec(&txn)
            .await?;
        user_roles::ActiveModel {
            id: sea_orm::NotSet,
            user_id: Set(id),
            role_id: Set(role_id),
        }
        .insert(&txn)
        .await?;
    }
    txn.commit().await?;
    Ok(success(build_admin_view(&state.db, updated).await?))
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let target = user::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("用户不存在".to_string()))?;
    if target.id == auth.user.id {
        return Err(AppError::BadRequest("不能删除当前登录的账号".to_string()));
    }
    ensure_can_manage_account(&auth, &state.db, target.id).await?;
    if let Some((role_id, _)) = user_role(&state.db, id).await?
        && role_has_wildcard(&state.db, role_id).await?
        && count_admins(&state.db).await? <= 1
    {
        return Err(AppError::Forbidden("必须至少保留一名管理员".to_string()));
    }

    let txn = state.db.begin().await?;
    article::Entity::update_many()
        .col_expr(article::Column::UserId, Expr::cust("NULL"))
        .filter(article::Column::UserId.eq(id))
        .exec(&txn)
        .await?;
    comment::Entity::update_many()
        .col_expr(comment::Column::UserId, Expr::cust("NULL"))
        .filter(comment::Column::UserId.eq(id))
        .exec(&txn)
        .await?;
    user_roles::Entity::delete_many()
        .filter(user_roles::Column::UserId.eq(id))
        .exec(&txn)
        .await?;
    // Keep the address in the mailbox directory after account deletion; it becomes unbound and can
    // be reassigned by an administrator.
    mailboxes::Entity::update_many()
        .col_expr(mailboxes::Column::UserId, Expr::cust("NULL"))
        .filter(mailboxes::Column::UserId.eq(id))
        .exec(&txn)
        .await?;
    user::Entity::delete_by_id(target.id).exec(&txn).await?;
    txn.commit().await?;
    Ok(success(true))
}
