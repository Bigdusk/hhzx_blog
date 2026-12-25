use std::time::Duration;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter, Set,
};
use serde::{Deserialize, Serialize};

use crate::{
    config::Config,
    entity::k_v,
    error::{AppError, AppResult},
    state::AppState,
};

const DEFAULT_MAINTENANCE_MESSAGE: &str = "站点正在维护中，请稍后访问。";

const KEY_MAINTENANCE_MODE: &str = "feature_maintenance_mode";
const KEY_MAINTENANCE_MESSAGE: &str = "feature_maintenance_message";
const KEY_REGISTRATION_ENABLED: &str = "feature_registration_enabled";
const KEY_COMMENTS_ENABLED: &str = "feature_comments_enabled";
const KEY_COMMENT_CAPTCHA_ENABLED: &str = "feature_comment_captcha_enabled";
const KEY_LIKES_ENABLED: &str = "feature_likes_enabled";
const KEY_SUBSCRIPTIONS_ENABLED: &str = "feature_subscriptions_enabled";
const KEY_SEARCH_ENABLED: &str = "feature_search_enabled";
const KEY_UPLOADS_ENABLED: &str = "feature_uploads_enabled";
const KEY_RSS_ENABLED: &str = "feature_rss_enabled";
const KEY_SITEMAP_ENABLED: &str = "feature_sitemap_enabled";

const ALL_KEYS: [&str; 11] = [
    KEY_MAINTENANCE_MODE,
    KEY_MAINTENANCE_MESSAGE,
    KEY_REGISTRATION_ENABLED,
    KEY_COMMENTS_ENABLED,
    KEY_COMMENT_CAPTCHA_ENABLED,
    KEY_LIKES_ENABLED,
    KEY_SUBSCRIPTIONS_ENABLED,
    KEY_SEARCH_ENABLED,
    KEY_UPLOADS_ENABLED,
    KEY_RSS_ENABLED,
    KEY_SITEMAP_ENABLED,
];

/// Runtime feature switches and maintenance mode, stored in `k_v` and applied without restart.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SiteFeatures {
    pub maintenance_mode: bool,
    pub maintenance_message: String,
    pub registration_enabled: bool,
    pub comments_enabled: bool,
    pub comment_captcha_enabled: bool,
    pub likes_enabled: bool,
    pub subscriptions_enabled: bool,
    pub search_enabled: bool,
    pub uploads_enabled: bool,
    pub rss_enabled: bool,
    pub sitemap_enabled: bool,
}

impl SiteFeatures {
    pub fn defaults(comment_captcha_required: bool) -> Self {
        Self {
            maintenance_mode: false,
            maintenance_message: DEFAULT_MAINTENANCE_MESSAGE.to_string(),
            registration_enabled: true,
            comments_enabled: true,
            comment_captcha_enabled: comment_captcha_required,
            likes_enabled: true,
            subscriptions_enabled: true,
            search_enabled: true,
            uploads_enabled: true,
            rss_enabled: true,
            sitemap_enabled: true,
        }
    }
}

/// Partial update for `PATCH/PUT /api/admin/control/features`; omitted fields stay unchanged.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SiteFeaturesUpdate {
    pub maintenance_mode: Option<bool>,
    pub maintenance_message: Option<String>,
    pub registration_enabled: Option<bool>,
    pub comments_enabled: Option<bool>,
    pub comment_captcha_enabled: Option<bool>,
    pub likes_enabled: Option<bool>,
    pub subscriptions_enabled: Option<bool>,
    pub search_enabled: Option<bool>,
    pub uploads_enabled: Option<bool>,
    pub rss_enabled: Option<bool>,
    pub sitemap_enabled: Option<bool>,
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

pub async fn resolve<C: ConnectionTrait>(db: &C, config: &Config) -> AppResult<SiteFeatures> {
    let mut features = SiteFeatures::defaults(config.comment_captcha_required);
    let rows = k_v::Entity::find()
        .filter(k_v::Column::Key.is_in(ALL_KEYS))
        .all(db)
        .await?;
    for row in rows {
        let Some(value) = row.value else {
            continue;
        };
        let boolean = parse_bool(&value);
        match row.key.as_deref() {
            Some(KEY_MAINTENANCE_MODE) => {
                if let Some(value) = boolean {
                    features.maintenance_mode = value;
                }
            }
            Some(KEY_MAINTENANCE_MESSAGE) => {
                let message = value.trim();
                if !message.is_empty() && message.chars().count() <= 300 {
                    features.maintenance_message = message.to_string();
                }
            }
            Some(KEY_REGISTRATION_ENABLED) => {
                if let Some(value) = boolean {
                    features.registration_enabled = value;
                }
            }
            Some(KEY_COMMENTS_ENABLED) => {
                if let Some(value) = boolean {
                    features.comments_enabled = value;
                }
            }
            Some(KEY_COMMENT_CAPTCHA_ENABLED) => {
                if let Some(value) = boolean {
                    features.comment_captcha_enabled = value;
                }
            }
            Some(KEY_LIKES_ENABLED) => {
                if let Some(value) = boolean {
                    features.likes_enabled = value;
                }
            }
            Some(KEY_SUBSCRIPTIONS_ENABLED) => {
                if let Some(value) = boolean {
                    features.subscriptions_enabled = value;
                }
            }
            Some(KEY_SEARCH_ENABLED) => {
                if let Some(value) = boolean {
                    features.search_enabled = value;
                }
            }
            Some(KEY_UPLOADS_ENABLED) => {
                if let Some(value) = boolean {
                    features.uploads_enabled = value;
                }
            }
            Some(KEY_RSS_ENABLED) => {
                if let Some(value) = boolean {
                    features.rss_enabled = value;
                }
            }
            Some(KEY_SITEMAP_ENABLED) => {
                if let Some(value) = boolean {
                    features.sitemap_enabled = value;
                }
            }
            _ => {}
        }
    }
    Ok(features)
}

/// Effective features for public request paths, cached briefly. Admin writes invalidate the cache.
pub async fn effective(state: &AppState) -> AppResult<SiteFeatures> {
    if let Some(features) = state.cache.get::<SiteFeatures>("features") {
        return Ok(features);
    }
    let features = resolve(&state.db, &state.config).await?;
    state.cache.set(
        "features".to_string(),
        features.clone(),
        Duration::from_secs(5),
    );
    Ok(features)
}

pub fn merge_update(
    existing: &SiteFeatures,
    update: SiteFeaturesUpdate,
) -> AppResult<SiteFeatures> {
    let mut features = existing.clone();
    if let Some(value) = update.maintenance_mode {
        features.maintenance_mode = value;
    }
    if let Some(value) = update.maintenance_message {
        let trimmed = value.trim();
        if trimmed.chars().count() > 300 {
            return Err(AppError::BadRequest(
                "维护提示语不能超过 300 个字符".to_string(),
            ));
        }
        features.maintenance_message = if trimmed.is_empty() {
            DEFAULT_MAINTENANCE_MESSAGE.to_string()
        } else {
            trimmed.to_string()
        };
    }
    if let Some(value) = update.registration_enabled {
        features.registration_enabled = value;
    }
    if let Some(value) = update.comments_enabled {
        features.comments_enabled = value;
    }
    if let Some(value) = update.comment_captcha_enabled {
        features.comment_captcha_enabled = value;
    }
    if let Some(value) = update.likes_enabled {
        features.likes_enabled = value;
    }
    if let Some(value) = update.subscriptions_enabled {
        features.subscriptions_enabled = value;
    }
    if let Some(value) = update.search_enabled {
        features.search_enabled = value;
    }
    if let Some(value) = update.uploads_enabled {
        features.uploads_enabled = value;
    }
    if let Some(value) = update.rss_enabled {
        features.rss_enabled = value;
    }
    if let Some(value) = update.sitemap_enabled {
        features.sitemap_enabled = value;
    }
    Ok(features)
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

pub async fn save<C: ConnectionTrait>(db: &C, features: &SiteFeatures) -> AppResult<()> {
    for (key, value) in [
        (KEY_MAINTENANCE_MODE, features.maintenance_mode.to_string()),
        (
            KEY_MAINTENANCE_MESSAGE,
            features.maintenance_message.clone(),
        ),
        (
            KEY_REGISTRATION_ENABLED,
            features.registration_enabled.to_string(),
        ),
        (KEY_COMMENTS_ENABLED, features.comments_enabled.to_string()),
        (
            KEY_COMMENT_CAPTCHA_ENABLED,
            features.comment_captcha_enabled.to_string(),
        ),
        (KEY_LIKES_ENABLED, features.likes_enabled.to_string()),
        (
            KEY_SUBSCRIPTIONS_ENABLED,
            features.subscriptions_enabled.to_string(),
        ),
        (KEY_SEARCH_ENABLED, features.search_enabled.to_string()),
        (KEY_UPLOADS_ENABLED, features.uploads_enabled.to_string()),
        (KEY_RSS_ENABLED, features.rss_enabled.to_string()),
        (KEY_SITEMAP_ENABLED, features.sitemap_enabled.to_string()),
    ] {
        upsert_kv(db, key, &value).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{SiteFeatures, SiteFeaturesUpdate, merge_update};

    #[test]
    fn partial_feature_update_preserves_omitted_fields_and_normalizes_message() {
        let existing = SiteFeatures::defaults(true);
        let updated = merge_update(
            &existing,
            SiteFeaturesUpdate {
                comments_enabled: Some(false),
                maintenance_message: Some("  升级中，请稍候  ".to_string()),
                ..SiteFeaturesUpdate::default()
            },
        )
        .unwrap();
        assert!(!updated.comments_enabled);
        assert!(updated.likes_enabled);
        assert!(updated.comment_captcha_enabled);
        assert_eq!(updated.maintenance_message, "升级中，请稍候");
        let blank = merge_update(
            &existing,
            SiteFeaturesUpdate {
                maintenance_message: Some("   ".to_string()),
                ..SiteFeaturesUpdate::default()
            },
        )
        .unwrap();
        assert_eq!(blank.maintenance_message, "站点正在维护中，请稍后访问。");
        let too_long = merge_update(
            &existing,
            SiteFeaturesUpdate {
                maintenance_message: Some("字".repeat(301)),
                ..SiteFeaturesUpdate::default()
            },
        );
        assert!(too_long.is_err());
    }
}
