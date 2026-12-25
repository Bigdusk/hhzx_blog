use sea_orm::{ActiveModelTrait, Set};

use crate::{auth::AuthUser, entity::audit_logs, error::AppResult, state::AppState, utils::now};

pub async fn record_audit(
    state: &AppState,
    actor: Option<&AuthUser>,
    action: &str,
    resource_type: Option<&str>,
    resource_id: Option<&str>,
    detail: Option<&str>,
    ip: Option<&str>,
) -> AppResult<()> {
    audit_logs::ActiveModel {
        id: sea_orm::NotSet,
        user_id: Set(actor.map(|user| user.user.id)),
        username: Set(actor.map(|user| user.user.username.clone())),
        action: Set(action.chars().take(160).collect()),
        resource_type: Set(resource_type.map(ToOwned::to_owned)),
        resource_id: Set(resource_id.map(ToOwned::to_owned)),
        detail: Set(detail.map(|value| value.chars().take(4000).collect())),
        ip: Set(ip.map(ToOwned::to_owned)),
        created_at: Set(Some(now())),
    }
    .insert(&state.db)
    .await?;
    Ok(())
}
