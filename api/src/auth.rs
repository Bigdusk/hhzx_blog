use std::collections::{BTreeSet, HashSet};
use std::net::SocketAddr;

use axum::{
    Extension,
    extract::{ConnectInfo, Request},
    http::{HeaderMap, header::AUTHORIZATION},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};

use crate::{
    entity::{permissions, roles, roles_permissions, user, user_roles},
    error::{AppError, AppResult},
    state::AppState,
    utils::jwt,
};

/// Authenticated user plus the role/permission snapshot loaded from the database for this request.
#[derive(Clone, Debug)]
pub struct AuthUser {
    pub user: user::Model,
    pub roles: Vec<String>,
    pub permissions: HashSet<String>,
}

impl AuthUser {
    pub fn can(&self, permission: &str) -> bool {
        self.permissions.contains("*") || self.permissions.contains(permission)
    }
}

pub fn token_from_headers(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(AUTHORIZATION)?.to_str().ok()?.trim();
    if raw.is_empty() {
        return None;
    }
    let lowercase = raw.to_ascii_lowercase();
    if lowercase.starts_with("bearer ") {
        let token = raw[7..].trim();
        return (!token.is_empty()).then(|| token.to_string());
    }
    // Backwards compatibility with the original frontend, which sent the raw token.
    (raw.matches('.').count() == 2).then(|| raw.to_string())
}

pub async fn load_user_access(
    db: &DatabaseConnection,
    user_id: i64,
) -> AppResult<(Vec<String>, HashSet<String>)> {
    let links = user_roles::Entity::find()
        .filter(user_roles::Column::UserId.eq(user_id))
        .all(db)
        .await?;
    let role_ids: Vec<i64> = links.iter().map(|link| link.role_id).collect();
    if role_ids.is_empty() {
        return Ok((Vec::new(), HashSet::new()));
    }

    let role_rows = roles::Entity::find()
        .filter(roles::Column::Id.is_in(role_ids.clone()))
        .all(db)
        .await?;
    let role_names: Vec<String> = role_rows
        .iter()
        .map(|role| role.role_name.clone())
        .collect();

    let role_permission_rows = roles_permissions::Entity::find()
        .filter(roles_permissions::Column::RolesId.is_in(role_ids))
        .all(db)
        .await?;
    let permission_ids: Vec<i64> = role_permission_rows
        .iter()
        .filter_map(|link| link.permissions_id)
        .collect();
    let permission_rows = if permission_ids.is_empty() {
        Vec::new()
    } else {
        permissions::Entity::find()
            .filter(permissions::Column::Id.is_in(permission_ids))
            .all(db)
            .await?
    };

    let mut codes = BTreeSet::new();
    for permission in permission_rows {
        // `description = "*"` keeps compatibility with the old database seed.
        if permission.permission_name == "*" || permission.description.as_deref() == Some("*") {
            codes.insert("*".to_string());
        } else if !permission.permission_name.trim().is_empty() {
            codes.insert(permission.permission_name);
        }
    }

    Ok((role_names, codes.into_iter().collect()))
}

/// Load the permission codes attached to one role. Used by RBAC/user-management endpoints to
/// prevent a delegated manager from granting permissions they do not possess themselves.
pub async fn permission_codes_for_role(
    db: &DatabaseConnection,
    role_id: i64,
) -> AppResult<HashSet<String>> {
    let links = roles_permissions::Entity::find()
        .filter(roles_permissions::Column::RolesId.eq(role_id))
        .all(db)
        .await?;
    let permission_ids: Vec<i64> = links
        .iter()
        .filter_map(|link| link.permissions_id)
        .collect();
    if permission_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let rows = permissions::Entity::find()
        .filter(permissions::Column::Id.is_in(permission_ids))
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|permission| {
            if permission.permission_name == "*" || permission.description.as_deref() == Some("*") {
                Some("*".to_string())
            } else {
                let code = permission.permission_name.trim();
                (!code.is_empty()).then(|| code.to_string())
            }
        })
        .collect())
}

pub async fn load_auth_user(state: &AppState, token: &str) -> AppResult<AuthUser> {
    let claims = jwt::decode_token(token, &state.config.jwt_secret)?;
    let user_id = claims.user_id()?;
    let user = user::Entity::find_by_id(user_id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::Unauthorized("用户不存在或已被删除，请重新登录".to_string()))?;
    if claims.pwd != jwt::password_fingerprint(&user.password) {
        return Err(AppError::Unauthorized(
            "登录凭证已失效，请重新登录".to_string(),
        ));
    }
    let (roles, permissions) = load_user_access(&state.db, user_id).await?;
    Ok(AuthUser {
        user,
        roles,
        permissions,
    })
}

pub async fn optional_auth(state: &AppState, headers: &HeaderMap) -> Option<AuthUser> {
    let token = token_from_headers(headers)?;
    load_auth_user(state, &token).await.ok()
}

/// Middleware that authenticates the bearer token and optionally enforces one permission code.
pub async fn authenticate(
    state: AppState,
    mut request: Request,
    next: Next,
    required_permission: Option<&'static str>,
) -> Response {
    let Some(token) = token_from_headers(request.headers()) else {
        return AppError::Unauthorized("请先登录".to_string()).into_response();
    };

    let auth_user = match load_auth_user(&state, &token).await {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };

    if let Some(permission) = required_permission
        && !auth_user.can(permission)
    {
        return AppError::Forbidden("没有访问该功能的权限".to_string()).into_response();
    }

    let method = request.method().clone();
    let request_path = request.uri().path().to_string();
    let path = if request_path.starts_with("/api/") {
        request_path
    } else {
        format!("/api{request_path}")
    };
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0);
    let ip = crate::extract::resolve_client_ip(state.config.trust_proxy, request.headers(), peer);
    request.extensions_mut().insert(auth_user.clone());
    let response = next.run(request).await;
    let audited = path.starts_with("/api/admin")
        || path.starts_with("/api/files")
        || path.starts_with("/api/auth/");
    if audited
        && method != axum::http::Method::GET
        && method != axum::http::Method::HEAD
        && method != axum::http::Method::OPTIONS
        && response.status().is_success()
    {
        let mut segments = path.trim_start_matches("/api/").split('/');
        let resource_type = segments.next().unwrap_or("unknown");
        let resource_id =
            segments.find(|part| part.chars().all(|character| character.is_ascii_digit()));
        let action = format!("{} {}", method.as_str(), path);
        let detail = format!("HTTP {}", response.status().as_u16());
        if let Err(error) = crate::services::audit::record_audit(
            &state,
            Some(&auth_user),
            &action,
            Some(resource_type),
            resource_id,
            Some(&detail),
            Some(&ip),
        )
        .await
        {
            tracing::warn!(error = ?error, "failed to write audit log");
        }
    }
    response
}

/// Convenience extractor for handlers behind the `authenticate` middleware.
pub type CurrentUser = Extension<AuthUser>;
