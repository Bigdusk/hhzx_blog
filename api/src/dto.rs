use serde::Serialize;

use crate::{entity::user, utils::format_datetime};

#[derive(Debug, Clone, Serialize)]
pub struct UserView {
    pub id: i64,
    pub username: String,
    pub email: Option<String>,
    pub nickname: String,
    pub avatar: Option<String>,
    pub email_verified: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl From<user::Model> for UserView {
    fn from(model: user::Model) -> Self {
        let nickname = model
            .nickname
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| model.username.clone());
        Self {
            id: model.id,
            username: model.username,
            email: model.email,
            nickname,
            avatar: model.avatar,
            email_verified: model.email_verified,
            created_at: format_datetime(model.create_time),
            updated_at: format_datetime(model.update_time),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TagView {
    pub id: i64,
    pub name: String,
    pub article_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CategoryView {
    pub id: i64,
    pub name: String,
    pub icon: Option<String>,
    pub article_count: u64,
}
