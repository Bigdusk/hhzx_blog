use std::collections::BTreeSet;

use axum::{
    Extension, Json,
    extract::{Path, State},
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter,
    QueryOrder, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{AuthUser, permission_codes_for_role},
    entity::{permissions, roles, roles_permissions, user_roles},
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
    utils::text::{optional_text, required_text},
};

async fn ensure_can_grant_permissions(
    state: &AppState,
    auth: &AuthUser,
    permission_ids: &[i64],
) -> AppResult<()> {
    if auth.can("*") {
        return Ok(());
    }
    let rows = permissions::Entity::find()
        .filter(permissions::Column::Id.is_in(permission_ids.to_vec()))
        .all(&state.db)
        .await?;
    if rows.iter().any(|permission| {
        permission.permission_name == "*"
            || permission.description.as_deref() == Some("*")
            || !auth.can(permission.permission_name.trim())
    }) {
        return Err(AppError::Forbidden(
            "不能授予当前账号自身不具备的权限".to_string(),
        ));
    }
    Ok(())
}

async fn ensure_can_manage_role(state: &AppState, auth: &AuthUser, role_id: i64) -> AppResult<()> {
    if auth.can("*") {
        return Ok(());
    }
    let holds_role = user_roles::Entity::find()
        .filter(user_roles::Column::UserId.eq(auth.user.id))
        .filter(user_roles::Column::RoleId.eq(role_id))
        .one(&state.db)
        .await?
        .is_some();
    if holds_role {
        return Err(AppError::Forbidden(
            "不能修改或删除自己当前持有的角色".to_string(),
        ));
    }
    let codes = permission_codes_for_role(&state.db, role_id).await?;
    if codes.iter().any(|permission| !auth.can(permission)) {
        return Err(AppError::Forbidden(
            "不能修改或删除权限高于当前账号的角色".to_string(),
        ));
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct PermissionView {
    pub id: i64,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct RoleView {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub is_system: bool,
    pub permission_ids: Vec<i64>,
    pub user_count: u64,
}

#[derive(Debug, Deserialize)]
pub struct RolePayload {
    pub name: String,
    pub description: Option<String>,
    #[serde(default)]
    pub permission_ids: Vec<i64>,
}

async fn build_role_views(state: &AppState, only_id: Option<i64>) -> AppResult<Vec<RoleView>> {
    let mut role_query = roles::Entity::find();
    if let Some(id) = only_id {
        role_query = role_query.filter(roles::Column::Id.eq(id));
    }
    let role_rows = role_query
        .order_by_asc(roles::Column::Id)
        .all(&state.db)
        .await?;
    let wildcard_ids: BTreeSet<i64> = permissions::Entity::find()
        .all(&state.db)
        .await?
        .into_iter()
        .filter(|permission| {
            permission.permission_name == "*" || permission.description.as_deref() == Some("*")
        })
        .map(|permission| permission.id)
        .collect();

    let mut views = Vec::with_capacity(role_rows.len());
    for role in role_rows {
        let links = roles_permissions::Entity::find()
            .filter(roles_permissions::Column::RolesId.eq(role.id))
            .all(&state.db)
            .await?;
        let permission_ids: Vec<i64> = links
            .iter()
            .filter_map(|link| link.permissions_id)
            .collect();
        let user_count = user_roles::Entity::find()
            .filter(user_roles::Column::RoleId.eq(role.id))
            .count(&state.db)
            .await?;
        let is_admin = permission_ids.iter().any(|id| wildcard_ids.contains(id));
        views.push(RoleView {
            id: role.id,
            name: role.role_name.clone(),
            description: role.description,
            is_system: is_admin || role.role_name == "用户",
            permission_ids,
            user_count,
        });
    }
    Ok(views)
}

pub async fn list_permissions(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<Vec<PermissionView>>>> {
    let rows = permissions::Entity::find()
        .order_by_asc(permissions::Column::Id)
        .all(&state.db)
        .await?;
    let views = rows
        .into_iter()
        .map(|row| PermissionView {
            id: row.id,
            code: row.permission_name.clone(),
            name: row
                .description
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(row.permission_name),
        })
        .collect();
    Ok(success(views))
}

pub async fn list_roles(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<Vec<RoleView>>>> {
    Ok(success(build_role_views(&state, None).await?))
}

async fn validate_role_payload(
    state: &AppState,
    payload: RolePayload,
    exclude_role_id: Option<i64>,
) -> AppResult<(String, Option<String>, Vec<i64>)> {
    let name = required_text("角色名称", &payload.name, 2, 30)?;
    let description = optional_text("角色描述", payload.description.as_deref(), 100)?;
    let mut query = roles::Entity::find().filter(roles::Column::RoleName.eq(name.clone()));
    if let Some(id) = exclude_role_id {
        query = query.filter(roles::Column::Id.ne(id));
    }
    if query.one(&state.db).await?.is_some() {
        return Err(AppError::Conflict("角色名称已存在".to_string()));
    }

    let unique_ids: BTreeSet<i64> = payload.permission_ids.into_iter().collect();
    if unique_ids.is_empty() {
        return Err(AppError::BadRequest("请至少为角色选择一项权限".to_string()));
    }
    let all_permissions = permissions::Entity::find().all(&state.db).await?;
    let allowed_ids: BTreeSet<i64> = all_permissions
        .iter()
        .filter(|permission| {
            !(permission.permission_name == "*" || permission.description.as_deref() == Some("*"))
        })
        .map(|permission| permission.id)
        .collect();
    if unique_ids.iter().any(|id| !allowed_ids.contains(id)) {
        return Err(AppError::BadRequest(
            "包含无效权限或全部权限（*），请重新选择".to_string(),
        ));
    }
    Ok((name, description, unique_ids.into_iter().collect()))
}

async fn replace_role_permissions(
    db: &impl sea_orm::ConnectionTrait,
    role_id: i64,
    permission_ids: &[i64],
) -> AppResult<()> {
    roles_permissions::Entity::delete_many()
        .filter(roles_permissions::Column::RolesId.eq(role_id))
        .exec(db)
        .await?;
    for permission_id in permission_ids {
        roles_permissions::ActiveModel {
            id: sea_orm::NotSet,
            roles_id: Set(Some(role_id)),
            permissions_id: Set(Some(*permission_id)),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

pub async fn create_role(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<RolePayload>,
) -> AppResult<Json<ApiResponse<RoleView>>> {
    let (name, description, permission_ids) = validate_role_payload(&state, payload, None).await?;
    ensure_can_grant_permissions(&state, &auth, &permission_ids).await?;
    let txn = state.db.begin().await?;
    let created = roles::ActiveModel {
        id: sea_orm::NotSet,
        role_name: Set(name),
        description: Set(description),
    }
    .insert(&txn)
    .await?;
    replace_role_permissions(&txn, created.id, &permission_ids).await?;
    txn.commit().await?;
    let view = build_role_views(&state, Some(created.id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("创建角色后读取失败")))?;
    Ok(success(view))
}

pub async fn update_role(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<RolePayload>,
) -> AppResult<Json<ApiResponse<RoleView>>> {
    let existing = roles::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("角色不存在".to_string()))?;
    let views = build_role_views(&state, Some(id)).await?;
    if views.first().map(|role| role.is_system).unwrap_or(false) {
        return Err(AppError::Forbidden("系统内置角色不可修改".to_string()));
    }
    ensure_can_manage_role(&state, &auth, id).await?;
    let (name, description, permission_ids) =
        validate_role_payload(&state, payload, Some(id)).await?;
    ensure_can_grant_permissions(&state, &auth, &permission_ids).await?;
    let txn = state.db.begin().await?;
    let mut active = existing.into_active_model();
    active.role_name = Set(name);
    active.description = Set(description);
    active.update(&txn).await?;
    replace_role_permissions(&txn, id, &permission_ids).await?;
    txn.commit().await?;
    let view = build_role_views(&state, Some(id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("更新角色后读取失败")))?;
    Ok(success(view))
}

pub async fn delete_role(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let existing = roles::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("角色不存在".to_string()))?;
    let views = build_role_views(&state, Some(id)).await?;
    if views.first().map(|role| role.is_system).unwrap_or(false) {
        return Err(AppError::Forbidden("系统内置角色不可删除".to_string()));
    }
    ensure_can_manage_role(&state, &auth, id).await?;
    let in_use = user_roles::Entity::find()
        .filter(user_roles::Column::RoleId.eq(id))
        .count(&state.db)
        .await?;
    if in_use > 0 {
        return Err(AppError::Conflict(
            "该角色仍有用户使用，请先调整用户角色".to_string(),
        ));
    }
    let txn = state.db.begin().await?;
    roles_permissions::Entity::delete_many()
        .filter(roles_permissions::Column::RolesId.eq(id))
        .exec(&txn)
        .await?;
    roles::Entity::delete_by_id(existing.id).exec(&txn).await?;
    txn.commit().await?;
    Ok(success(true))
}
