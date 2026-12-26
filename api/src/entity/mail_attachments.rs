//! Metadata for attachments stored as content-addressed files under `UPLOAD_DIR/mail-attachments`.
//!
//! A row belongs either to a sent message (`sent_message_id`) or to one inbox copy
//! (`inbox_message_id`). Local delivery and multi-recipient inbound mail reuse the same immutable
//! blob; removing one metadata row never deletes a file that is still referenced elsewhere.

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq, Serialize, Deserialize)]
#[sea_orm(table_name = "mail_attachments")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub sent_message_id: Option<i64>,
    pub inbox_message_id: Option<i64>,
    pub filename: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub storage_key: String,
    pub created_at: Option<DateTime>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
