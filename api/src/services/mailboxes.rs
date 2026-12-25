use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter, Set,
};
use serde::{Deserialize, Serialize};

use crate::{
    config::MailboxConfig,
    entity::{k_v, mailboxes, user},
    error::{AppError, AppResult},
    utils::{
        format_datetime, now,
        text::{mailbox_local_part_from_username, validate_mail_domain},
    },
};

pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_DISABLED: &str = "disabled";
pub const SOURCE_AUTO: &str = "auto";
pub const SOURCE_ADMIN: &str = "admin";

const POLICY_DOMAIN_KEY: &str = "mailbox_domain";
const POLICY_AUTO_ASSIGN_KEY: &str = "mailbox_auto_assign";

/// Effective mailbox policy shown to the public registration page and editable by administrators.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MailboxPolicyView {
    pub domain: String,
    pub auto_assign: bool,
}

/// Safe mailbox shape returned to the signed-in owner.
#[derive(Debug, Clone, Serialize)]
pub struct UserMailboxView {
    pub id: i64,
    pub address: String,
    pub local_part: String,
    pub domain: String,
    pub display_name: Option<String>,
    pub status: String,
    pub source: String,
    pub created_at: Option<String>,
}

impl From<mailboxes::Model> for UserMailboxView {
    fn from(model: mailboxes::Model) -> Self {
        Self {
            id: model.id,
            address: model.address,
            local_part: model.local_part,
            domain: model.domain,
            display_name: model.display_name,
            status: model.status,
            source: model.source,
            created_at: format_datetime(model.created_at),
        }
    }
}

/// Full mailbox representation for the admin console, including the optional owner and notes.
#[derive(Debug, Clone, Serialize)]
pub struct MailboxAdminView {
    pub id: i64,
    pub address: String,
    pub local_part: String,
    pub domain: String,
    pub display_name: Option<String>,
    pub user_id: Option<i64>,
    pub owner_username: Option<String>,
    pub owner_nickname: Option<String>,
    pub status: String,
    pub source: String,
    pub notes: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl MailboxAdminView {
    pub fn from_model(model: mailboxes::Model, owner: Option<&user::Model>) -> Self {
        let owner_nickname = owner
            .and_then(|owner| owner.nickname.clone())
            .filter(|value| !value.trim().is_empty())
            .or_else(|| owner.map(|owner| owner.username.clone()));
        Self {
            id: model.id,
            address: model.address,
            local_part: model.local_part,
            domain: model.domain,
            display_name: model.display_name,
            user_id: model.user_id,
            owner_username: owner.map(|owner| owner.username.clone()),
            owner_nickname,
            status: model.status,
            source: model.source,
            notes: model.notes,
            created_at: format_datetime(model.created_at),
            updated_at: format_datetime(model.updated_at),
        }
    }
}

pub fn valid_status(status: &str) -> bool {
    matches!(status, STATUS_ACTIVE | STATUS_DISABLED)
}

pub fn is_unique_violation(error: &sea_orm::DbErr) -> bool {
    let message = error.to_string().to_lowercase();
    message.contains("unique") || message.contains("duplicate")
}

/// Read runtime overrides from `k_v`; fall back to the environment defaults for missing or invalid
/// rows so a bad manual database edit cannot disable registration altogether.
pub async fn resolve_policy<C: ConnectionTrait>(
    db: &C,
    defaults: &MailboxConfig,
) -> AppResult<MailboxPolicyView> {
    let rows = k_v::Entity::find()
        .filter(k_v::Column::Key.is_in([POLICY_DOMAIN_KEY, POLICY_AUTO_ASSIGN_KEY]))
        .all(db)
        .await?;
    let mut policy = MailboxPolicyView {
        domain: defaults.domain.clone(),
        auto_assign: defaults.auto_assign,
    };
    for row in rows {
        let Some(value) = row.value else {
            continue;
        };
        match row.key.as_deref() {
            Some(POLICY_DOMAIN_KEY) => {
                if let Ok(domain) = validate_mail_domain(&value) {
                    policy.domain = domain;
                }
            }
            Some(POLICY_AUTO_ASSIGN_KEY) => {
                let normalized = value.trim().to_ascii_lowercase();
                if matches!(normalized.as_str(), "true" | "false" | "1" | "0") {
                    policy.auto_assign = matches!(normalized.as_str(), "true" | "1");
                }
            }
            _ => {}
        }
    }
    Ok(policy)
}

async fn upsert_kv<C: ConnectionTrait>(db: &C, key: &str, value: &str) -> AppResult<()> {
    if let Some(row) = k_v::Entity::find()
        .filter(k_v::Column::Key.eq(key))
        .one(db)
        .await?
    {
        let mut active = row.into_active_model();
        active.value = Set(Some(value.to_string()));
        active.update(db).await?;
    } else {
        k_v::ActiveModel {
            id: sea_orm::NotSet,
            key: Set(Some(key.to_string())),
            value: Set(Some(value.to_string())),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

pub async fn save_policy<C: ConnectionTrait>(db: &C, policy: &MailboxPolicyView) -> AppResult<()> {
    upsert_kv(db, POLICY_DOMAIN_KEY, &policy.domain).await?;
    upsert_kv(db, POLICY_AUTO_ASSIGN_KEY, &policy.auto_assign.to_string()).await?;
    Ok(())
}

pub async fn find_for_user<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
) -> AppResult<Option<mailboxes::Model>> {
    Ok(mailboxes::Entity::find()
        .filter(mailboxes::Column::UserId.eq(user_id))
        .one(db)
        .await?)
}

pub async fn find_active_by_address<C: ConnectionTrait>(
    db: &C,
    address: &str,
) -> AppResult<Option<mailboxes::Model>> {
    Ok(mailboxes::Entity::find()
        .filter(mailboxes::Column::Address.eq(address.trim().to_ascii_lowercase()))
        .filter(mailboxes::Column::Status.eq(STATUS_ACTIVE))
        .one(db)
        .await?)
}

/// A managed mailbox address must be unique in the mailbox directory and must not collide with a
/// different account's contact email (which is used for login and password recovery).
pub async fn address_available<C: ConnectionTrait>(
    db: &C,
    address: &str,
    owner_id: Option<i64>,
    exclude_mailbox_id: Option<i64>,
) -> AppResult<bool> {
    let address = address.trim().to_ascii_lowercase();
    let mut mailbox_query =
        mailboxes::Entity::find().filter(mailboxes::Column::Address.eq(address.clone()));
    if let Some(exclude_id) = exclude_mailbox_id {
        mailbox_query = mailbox_query.filter(mailboxes::Column::Id.ne(exclude_id));
    }
    if mailbox_query.one(db).await?.is_some() {
        return Ok(false);
    }

    let mut user_query = user::Entity::find().filter(user::Column::Email.eq(address));
    if let Some(owner_id) = owner_id {
        user_query = user_query.filter(user::Column::Id.ne(owner_id));
    }
    Ok(user_query.one(db).await?.is_none())
}

/// Find the first free `<base>@<domain>`, `<base>-2@<domain>`, ... address without inserting it.
pub async fn next_available_address<C: ConnectionTrait>(
    db: &C,
    base: &str,
    domain: &str,
    owner_id: Option<i64>,
) -> AppResult<(String, String, String)> {
    let domain = validate_mail_domain(domain)
        .map_err(|_| AppError::BadRequest("邮箱域名格式不正确".to_string()))?;
    let base = mailbox_local_part_from_username(base);
    for index in 1..=10_000_u32 {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!("-{index}")
        };
        let max_base_len = 64_usize.saturating_sub(suffix.len());
        let base_part = base
            .chars()
            .take(max_base_len)
            .collect::<String>()
            .trim_end_matches(['.', '-', '_'])
            .to_string();
        let local_part = format!("{base_part}{suffix}");
        let address = format!("{local_part}@{domain}");
        if address_available(db, &address, owner_id, None).await? {
            return Ok((address, local_part, domain));
        }
    }
    Err(AppError::Internal(anyhow::anyhow!("无法生成唯一邮箱地址")))
}

/// Create the default mailbox for a newly registered user. Runs inside the caller's transaction so
/// a failed allocation never leaves a half-registered account behind.
pub async fn provision_for_user<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    username: &str,
    display_name: Option<&str>,
    domain: &str,
) -> AppResult<mailboxes::Model> {
    if let Some(existing) = find_for_user(db, user_id).await? {
        return Ok(existing);
    }
    let domain = validate_mail_domain(domain)
        .map_err(|_| AppError::Internal(anyhow::anyhow!("自动分配邮箱失败：邮箱域名配置无效")))?;
    let base = mailbox_local_part_from_username(username);
    let timestamp = now();

    for index in 1..=10_000_u32 {
        let suffix = if index == 1 {
            String::new()
        } else {
            format!("-{index}")
        };
        let max_base_len = 64_usize.saturating_sub(suffix.len());
        let base_part = base
            .chars()
            .take(max_base_len)
            .collect::<String>()
            .trim_end_matches(['.', '-', '_'])
            .to_string();
        let local_part = format!("{base_part}{suffix}");
        let address = format!("{local_part}@{domain}");
        if !address_available(db, &address, Some(user_id), None).await? {
            continue;
        }
        let inserted = mailboxes::ActiveModel {
            id: sea_orm::NotSet,
            address: Set(address),
            local_part: Set(local_part),
            domain: Set(domain.clone()),
            display_name: Set(display_name.map(ToOwned::to_owned)),
            user_id: Set(Some(user_id)),
            status: Set(STATUS_ACTIVE.to_string()),
            source: Set(SOURCE_AUTO.to_string()),
            notes: Set(None),
            created_at: Set(Some(timestamp)),
            updated_at: Set(Some(timestamp)),
        }
        .insert(db)
        .await;
        match inserted {
            Ok(model) => return Ok(model),
            Err(error) if is_unique_violation(&error) => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(AppError::Internal(anyhow::anyhow!(
        "无法为用户名 {username} 生成唯一邮箱地址，请检查邮箱域名配置"
    )))
}
