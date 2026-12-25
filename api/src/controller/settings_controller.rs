use axum::{Extension, Json, extract::State};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthUser,
    entity::k_v,
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
    utils::text::{optional_text, required_text, validate_optional_url},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteSettings {
    pub site_name: String,
    pub site_description: String,
    pub hero_badge: String,
    pub hero_title: String,
    pub hero_quote: String,
    pub hero_description: String,
    pub hero_button_text: String,
    pub hero_background_image: String,
    pub hero_left_image: String,
    pub hero_right_image: String,
    pub author_name: String,
    pub author_avatar: String,
    pub author_bio: String,
    pub footer_text: String,
    pub footer_html: String,
    pub icp: String,
    pub comment_require_approval: bool,
    pub theme_color: String,
}

impl Default for SiteSettings {
    fn default() -> Self {
        Self {
            site_name: "Hhzx Blog".to_string(),
            site_description: "记录代码与生活，也记录一个毕业设计的成长。".to_string(),
            hero_badge: "A PERSONAL BLOG · SINCE 2024".to_string(),
            hero_title: "Hello world".to_string(),
            hero_quote: "无根树，花正幽，贪恋荣华谁肯休。\n浮生事，苦海舟，荡去飘来不自由。"
                .to_string(),
            hero_description: "记录代码与生活，也记录一个毕业设计的成长。".to_string(),
            hero_button_text: "开始阅读".to_string(),
            hero_background_image: String::new(),
            hero_left_image: String::new(),
            hero_right_image: String::new(),
            author_name: "Hhzx".to_string(),
            author_avatar: String::new(),
            author_bio: "一个正在把毕业设计认真做完的开发者。".to_string(),
            footer_text: "Hhzx Blog · 用文字记录成长".to_string(),
            footer_html: String::new(),
            icp: String::new(),
            comment_require_approval: false,
            theme_color: "#d6a01c".to_string(),
        }
    }
}

impl SiteSettings {
    fn assign(&mut self, key: &str, value: String) {
        match key {
            "site_name" => self.site_name = value,
            "site_description" => self.site_description = value,
            "hero_badge" => self.hero_badge = value,
            "hero_title" => self.hero_title = value,
            "hero_quote" => self.hero_quote = value,
            "hero_description" => self.hero_description = value,
            "hero_button_text" => self.hero_button_text = value,
            "hero_background_image" => self.hero_background_image = value,
            "hero_left_image" => self.hero_left_image = value,
            "hero_right_image" => self.hero_right_image = value,
            "author_name" => self.author_name = value,
            "author_avatar" => self.author_avatar = value,
            "author_bio" => self.author_bio = value,
            "footer_text" => self.footer_text = value,
            "footer_html" => self.footer_html = value,
            "icp" => self.icp = value,
            "comment_require_approval" => {
                self.comment_require_approval = matches!(value.as_str(), "true" | "1")
            }
            "theme_color" => self.theme_color = value,
            _ => {}
        }
    }

    pub(crate) fn as_pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("site_name", self.site_name.clone()),
            ("site_description", self.site_description.clone()),
            ("hero_badge", self.hero_badge.clone()),
            ("hero_title", self.hero_title.clone()),
            ("hero_quote", self.hero_quote.clone()),
            ("hero_description", self.hero_description.clone()),
            ("hero_button_text", self.hero_button_text.clone()),
            ("hero_background_image", self.hero_background_image.clone()),
            ("hero_left_image", self.hero_left_image.clone()),
            ("hero_right_image", self.hero_right_image.clone()),
            ("author_name", self.author_name.clone()),
            ("author_avatar", self.author_avatar.clone()),
            ("author_bio", self.author_bio.clone()),
            ("footer_text", self.footer_text.clone()),
            ("footer_html", self.footer_html.clone()),
            ("icp", self.icp.clone()),
            (
                "comment_require_approval",
                self.comment_require_approval.to_string(),
            ),
            ("theme_color", self.theme_color.clone()),
        ]
    }
}

pub(crate) async fn read_settings<C: ConnectionTrait>(db: &C) -> AppResult<SiteSettings> {
    let rows = k_v::Entity::find().all(db).await?;
    let mut settings = SiteSettings::default();
    for row in rows {
        if let Some(key) = row.key {
            settings.assign(&key, row.value.unwrap_or_default());
        }
    }
    // Always expose a valid color: missing, empty or corrupted rows fall back to yellow.
    settings.theme_color = theme_color_or_default(&settings.theme_color);
    Ok(settings)
}

pub(crate) fn validate_settings(payload: SiteSettings) -> AppResult<SiteSettings> {
    Ok(SiteSettings {
        site_name: required_text("站点名称", &payload.site_name, 1, 40)?,
        site_description: optional_text("站点描述", Some(&payload.site_description), 160)?
            .unwrap_or_default(),
        hero_badge: optional_text("首页小标题", Some(&payload.hero_badge), 80)?.unwrap_or_default(),
        hero_title: required_text("首页标题", &payload.hero_title, 1, 60)?,
        hero_quote: optional_text("首页诗句", Some(&payload.hero_quote), 300)?.unwrap_or_default(),
        hero_description: optional_text("首页描述", Some(&payload.hero_description), 300)?
            .unwrap_or_default(),
        hero_button_text: optional_text("首页按钮文字", Some(&payload.hero_button_text), 20)?
            .unwrap_or_default(),
        hero_background_image: validate_optional_url(
            "首页背景图",
            Some(&payload.hero_background_image),
            1000,
        )?
        .unwrap_or_default(),
        hero_left_image: validate_optional_url(
            "首页左侧装饰图",
            Some(&payload.hero_left_image),
            1000,
        )?
        .unwrap_or_default(),
        hero_right_image: validate_optional_url(
            "首页右侧装饰图",
            Some(&payload.hero_right_image),
            1000,
        )?
        .unwrap_or_default(),
        author_name: required_text("博主名称", &payload.author_name, 1, 40)?,
        author_avatar: validate_optional_url("头像地址", Some(&payload.author_avatar), 1000)?
            .unwrap_or_default(),
        author_bio: optional_text("博主简介", Some(&payload.author_bio), 300)?.unwrap_or_default(),
        footer_text: optional_text("页脚文字", Some(&payload.footer_text), 160)?
            .unwrap_or_default(),
        footer_html: optional_text("页脚 HTML", Some(&payload.footer_html), 20_000)?
            .unwrap_or_default(),
        icp: optional_text("备案信息", Some(&payload.icp), 80)?.unwrap_or_default(),
        comment_require_approval: payload.comment_require_approval,
        theme_color: validate_theme_color(&payload.theme_color)?,
    })
}

/// Theme colors are stored as canonical `#rrggbb` strings and injected into CSS variables.
pub(crate) fn validate_theme_color(value: &str) -> AppResult<String> {
    let trimmed = value.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() != 6 || !hex.chars().all(|character| character.is_ascii_hexdigit()) {
        return Err(AppError::BadRequest(
            "主题颜色必须是 #RRGGBB 格式的十六进制颜色".to_string(),
        ));
    }
    Ok(format!("#{}", hex.to_ascii_lowercase()))
}

pub(crate) fn theme_color_or_default(value: &str) -> String {
    validate_theme_color(value).unwrap_or_else(|_| SiteSettings::default().theme_color)
}

pub(crate) async fn upsert_setting<C: ConnectionTrait>(
    db: &C,
    key: &str,
    value: &str,
) -> AppResult<()> {
    let existing = k_v::Entity::find()
        .filter(k_v::Column::Key.eq(key))
        .one(db)
        .await?;
    if let Some(row) = existing {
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

pub async fn get(State(state): State<AppState>) -> AppResult<Json<ApiResponse<SiteSettings>>> {
    if let Some(settings) = state.cache.get::<SiteSettings>("settings") {
        return Ok(success(settings));
    }
    let settings = read_settings(&state.db).await?;
    state.cache.set(
        "settings".to_string(),
        settings.clone(),
        std::time::Duration::from_secs(60),
    );
    Ok(success(settings))
}

pub async fn update(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<SiteSettings>,
) -> AppResult<Json<ApiResponse<SiteSettings>>> {
    Ok(success(apply_update(&state, payload, &auth).await?))
}

/// Validate and persist all public site settings; reused by the unified control API.
pub async fn apply_update(
    state: &AppState,
    payload: SiteSettings,
    auth: &AuthUser,
) -> AppResult<SiteSettings> {
    let mut settings = validate_settings(payload)?;
    // footer_html is intentionally rendered as trusted HTML and may execute scripts. Only the
    // wildcard super-administrator may change it; ordinary settings/sync/SEO delegates cannot turn
    // a delegated configuration permission into same-origin script execution.
    if !auth.can("*") {
        let existing = read_settings(&state.db).await?;
        if settings.footer_html != existing.footer_html {
            return Err(AppError::Forbidden(
                "自定义页脚 HTML/脚本仅限超级管理员修改".to_string(),
            ));
        }
        settings.footer_html = existing.footer_html;
    }
    let txn = state.db.begin().await?;
    for (key, value) in settings.as_pairs() {
        upsert_setting(&txn, key, &value).await?;
    }
    txn.commit().await?;
    state.invalidate_settings_cache();
    read_settings(&state.db).await
}

pub async fn ensure_default_settings<C: ConnectionTrait>(db: &C) -> AppResult<()> {
    let existing = k_v::Entity::find().all(db).await?;
    if existing.is_empty() {
        for (key, value) in crate::database::seed_settings() {
            upsert_setting(db, key, value).await?;
        }
    }
    Ok(())
}

pub async fn comment_moderation_enabled<C: ConnectionTrait>(db: &C) -> AppResult<bool> {
    let row = k_v::Entity::find()
        .filter(k_v::Column::Key.eq("comment_require_approval"))
        .one(db)
        .await?;
    Ok(row
        .and_then(|item| item.value)
        .map(|value| matches!(value.as_str(), "true" | "1"))
        .unwrap_or(false))
}
