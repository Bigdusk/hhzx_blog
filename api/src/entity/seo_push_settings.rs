use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq, Serialize, Deserialize)]
#[sea_orm(table_name = "seo_push_settings")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    pub auto_submit: bool,
    pub indexnow_enabled: bool,
    pub indexnow_key: String,
    pub indexnow_endpoint: String,
    pub indexnow_key_location: String,
    pub baidu_token: Option<String>,
    pub baidu_site: String,
    pub baidu_endpoint: String,
    pub bing_api_key: Option<String>,
    pub bing_site_url: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub google_service_account_json: Option<String>,
    pub google_site_url: Option<String>,
    pub timeout_secs: i32,
    pub updated_at: Option<DateTime>,
    pub updated_by: Option<i64>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
