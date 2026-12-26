//! Locally managed outbound mail created from a user's mailbox (webmail Sent folder).

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq, Serialize, Deserialize)]
#[sea_orm(table_name = "mail_sent_messages")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub mailbox_id: i64,
    pub from_email: String,
    pub from_name: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub to_emails: String,
    #[sea_orm(column_type = "Text")]
    pub cc_emails: String,
    #[sea_orm(column_type = "Text")]
    pub bcc_emails: String,
    pub subject: String,
    #[sea_orm(column_type = "Text")]
    pub body_text: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub body_html: Option<String>,
    pub message_id: Option<String>,
    pub status: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub error: Option<String>,
    pub attempts: i32,
    pub max_attempts: i32,
    pub next_attempt_at: Option<DateTime>,
    pub last_attempt_at: Option<DateTime>,
    pub sent_at: Option<DateTime>,
    pub local_delivered: bool,
    pub created_at: Option<DateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
