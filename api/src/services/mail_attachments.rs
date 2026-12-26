//! Validation and content-addressed storage for real e-mail attachments.
//!
//! Attachment bytes live under `<UPLOAD_DIR>/mail-attachments/<aa>/<sha256>`. The database only
//! stores metadata and the immutable storage key. Outbound messages, local inbox copies and
//! inbound external mail all use the same storage/cleanup path.

use std::{collections::HashSet, path::PathBuf};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, Set,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    entity::mail_attachments,
    error::{AppError, AppResult},
    services::mail_settings::MailLimits,
    state::AppState,
    utils::now,
};

/// One attachment uploaded in the JSON compose request. `data_base64` is standard padded base64.
#[derive(Debug, Clone, Deserialize)]
pub struct AttachmentUpload {
    pub filename: String,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub data_base64: String,
}

/// Decoded, validated attachment ready to be stored and referenced by a sent message.
#[derive(Debug, Clone)]
pub struct NewAttachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// Bytes loaded from disk for MIME construction.
#[derive(Debug, Clone)]
pub struct LoadedAttachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MailAttachmentView {
    pub id: i64,
    pub filename: String,
    pub content_type: String,
    pub size_bytes: i64,
}

pub fn view(row: &mail_attachments::Model) -> MailAttachmentView {
    MailAttachmentView {
        id: row.id,
        filename: row.filename.clone(),
        content_type: row.content_type.clone(),
        size_bytes: row.size_bytes,
    }
}

fn clean_filename(raw: &str, fallback: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let cleaned: String = base
        .chars()
        .filter(|character| !character.is_control())
        .map(|character| {
            if matches!(
                character,
                '"' | '\\' | '/' | '<' | '>' | '|' | ':' | '*' | '?'
            ) {
                '_'
            } else {
                character
            }
        })
        .take(120)
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn normalize_content_type(raw: Option<&str>) -> String {
    let value = raw
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let valid = value.len() <= 100
        && value.split_once('/').is_some_and(|(top, subtype)| {
            !top.is_empty()
                && !subtype.is_empty()
                && top
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
                && subtype.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '+' | '.' | '_')
                })
        });
    if valid {
        value
    } else {
        "application/octet-stream".to_string()
    }
}

/// Decode browser-supplied attachments and enforce count/size limits before touching the disk.
pub fn validate_uploads(
    uploads: &[AttachmentUpload],
    limits: &MailLimits,
) -> AppResult<Vec<NewAttachment>> {
    if uploads.len() > limits.outbound_max_attachments {
        return Err(AppError::BadRequest(format!(
            "附件最多 {} 个",
            limits.outbound_max_attachments
        )));
    }
    let mut total = 0usize;
    let mut decoded = Vec::with_capacity(uploads.len());
    for (index, upload) in uploads.iter().enumerate() {
        let data = BASE64.decode(upload.data_base64.trim()).map_err(|_| {
            AppError::BadRequest(format!("第 {} 个附件内容不是有效的 Base64", index + 1))
        })?;
        total = total.saturating_add(data.len());
        if total > limits.outbound_max_total_bytes {
            return Err(AppError::BadRequest(format!(
                "附件合计不能超过 {} MB",
                limits.outbound_max_total_bytes / (1024 * 1024)
            )));
        }
        decoded.push(NewAttachment {
            filename: clean_filename(&upload.filename, &format!("attachment-{}.bin", index + 1)),
            content_type: normalize_content_type(upload.content_type.as_deref()),
            data,
        });
    }
    Ok(decoded)
}

/// Normalize one MIME attachment for inbound storage. Returns `None` when it exceeds the
/// per-file cap; callers enforce aggregate/count limits while parsing.
pub fn inbound_attachment(
    filename: Option<&str>,
    content_type: &str,
    data: Vec<u8>,
    index: usize,
    max_single_bytes: usize,
) -> Option<NewAttachment> {
    if data.len() > max_single_bytes {
        return None;
    }
    Some(NewAttachment {
        filename: clean_filename(
            filename.unwrap_or(""),
            &format!("attachment-{}.bin", index + 1),
        ),
        content_type: normalize_content_type(Some(content_type)),
        data,
    })
}

fn attachment_dir(state: &AppState) -> PathBuf {
    state.config.upload_dir.join("mail-attachments")
}

fn blob_path(state: &AppState, key: &str) -> Option<PathBuf> {
    if key.len() != 64 || !key.chars().all(|character| character.is_ascii_hexdigit()) {
        return None;
    }
    Some(attachment_dir(state).join(&key[..2]).join(key))
}

/// Store bytes idempotently and return their SHA-256 content key.
pub async fn store_blob(state: &AppState, data: &[u8]) -> AppResult<String> {
    let key: String = Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let path = blob_path(state, &key)
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("生成的附件存储键无效")))?;
    if tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return Ok(key);
    }
    let parent = path
        .parent()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("附件存储目录无效")))?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| AppError::Internal(anyhow::anyhow!("创建附件目录失败: {error}")))?;
    let temp = parent.join(format!(".{key}.{}.tmp", nanoid::nanoid!(8)));
    tokio::fs::write(&temp, data)
        .await
        .map_err(|error| AppError::Internal(anyhow::anyhow!("保存附件失败: {error}")))?;
    if let Err(error) = tokio::fs::rename(&temp, &path).await {
        // Another delivery may have written the identical content concurrently.
        if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
            let _ = tokio::fs::remove_file(&temp).await;
            return Err(AppError::Internal(anyhow::anyhow!("保存附件失败: {error}")));
        }
        let _ = tokio::fs::remove_file(&temp).await;
    }
    Ok(key)
}

pub async fn read_blob(state: &AppState, key: &str) -> AppResult<Vec<u8>> {
    let path = blob_path(state, key)
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("附件存储键无效")))?;
    tokio::fs::read(&path)
        .await
        .map_err(|error| AppError::Internal(anyhow::anyhow!("读取附件失败: {error}")))
}

pub async fn list_for_sent(
    db: &DatabaseConnection,
    sent_message_id: i64,
) -> AppResult<Vec<mail_attachments::Model>> {
    Ok(mail_attachments::Entity::find()
        .filter(mail_attachments::Column::SentMessageId.eq(sent_message_id))
        .order_by_asc(mail_attachments::Column::Id)
        .all(db)
        .await?)
}

pub async fn list_for_inbox(
    db: &DatabaseConnection,
    inbox_message_id: i64,
) -> AppResult<Vec<mail_attachments::Model>> {
    Ok(mail_attachments::Entity::find()
        .filter(mail_attachments::Column::InboxMessageId.eq(inbox_message_id))
        .order_by_asc(mail_attachments::Column::Id)
        .all(db)
        .await?)
}

pub async fn load_for_sent(
    state: &AppState,
    sent_message_id: i64,
) -> AppResult<Vec<LoadedAttachment>> {
    let rows = list_for_sent(&state.db, sent_message_id).await?;
    let mut loaded = Vec::with_capacity(rows.len());
    for row in rows {
        loaded.push(LoadedAttachment {
            data: read_blob(state, &row.storage_key).await?,
            filename: row.filename,
            content_type: row.content_type,
        });
    }
    Ok(loaded)
}

async fn cleanup_unreferenced(state: &AppState, keys: impl IntoIterator<Item = String>) {
    let mut unique = HashSet::new();
    for key in keys {
        if !unique.insert(key.clone()) {
            continue;
        }
        let referenced = mail_attachments::Entity::find()
            .filter(mail_attachments::Column::StorageKey.eq(&key))
            .count(&state.db)
            .await
            .unwrap_or(1);
        if referenced == 0
            && let Some(path) = blob_path(state, &key)
        {
            let _ = tokio::fs::remove_file(path).await;
        }
    }
}

/// Remove any now-unreferenced immutable blobs. Call only after metadata rows were deleted and
/// committed.
pub async fn cleanup_keys(state: &AppState, keys: &[String]) {
    cleanup_unreferenced(state, keys.iter().cloned()).await;
}

pub async fn remove_rows_for_sent(state: &AppState, sent_message_id: i64) -> AppResult<()> {
    let rows = list_for_sent(&state.db, sent_message_id).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let keys = rows
        .iter()
        .map(|row| row.storage_key.clone())
        .collect::<Vec<_>>();
    mail_attachments::Entity::delete_many()
        .filter(mail_attachments::Column::SentMessageId.eq(sent_message_id))
        .exec(&state.db)
        .await?;
    cleanup_unreferenced(state, keys).await;
    Ok(())
}

pub async fn remove_rows_for_inbox(state: &AppState, inbox_message_id: i64) -> AppResult<()> {
    let rows = list_for_inbox(&state.db, inbox_message_id).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let keys = rows
        .iter()
        .map(|row| row.storage_key.clone())
        .collect::<Vec<_>>();
    mail_attachments::Entity::delete_many()
        .filter(mail_attachments::Column::InboxMessageId.eq(inbox_message_id))
        .exec(&state.db)
        .await?;
    cleanup_unreferenced(state, keys).await;
    Ok(())
}

/// Insert metadata rows for a sent message after its blobs have been written.
pub async fn bind_to_sent<C: sea_orm::ConnectionTrait>(
    conn: &C,
    sent_message_id: i64,
    attachments: &[NewAttachment],
) -> AppResult<Vec<mail_attachments::Model>> {
    let mut rows = Vec::with_capacity(attachments.len());
    for attachment in attachments {
        let state_key = Sha256::digest(&attachment.data)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        rows.push(
            mail_attachments::ActiveModel {
                id: sea_orm::NotSet,
                sent_message_id: Set(Some(sent_message_id)),
                inbox_message_id: Set(None),
                filename: Set(attachment.filename.clone()),
                content_type: Set(attachment.content_type.clone()),
                size_bytes: Set(attachment.data.len() as i64),
                storage_key: Set(state_key),
                created_at: Set(Some(now())),
            }
            .insert(conn)
            .await?,
        );
    }
    Ok(rows)
}

/// Insert metadata rows for an inbox message using already-persisted content keys.
pub async fn bind_to_inbox<C: sea_orm::ConnectionTrait>(
    conn: &C,
    inbox_message_id: i64,
    attachments: &[(NewAttachment, String)],
) -> AppResult<()> {
    for (attachment, storage_key) in attachments {
        mail_attachments::ActiveModel {
            id: sea_orm::NotSet,
            sent_message_id: Set(None),
            inbox_message_id: Set(Some(inbox_message_id)),
            filename: Set(attachment.filename.clone()),
            content_type: Set(attachment.content_type.clone()),
            size_bytes: Set(attachment.data.len() as i64),
            storage_key: Set(storage_key.clone()),
            created_at: Set(Some(now())),
        }
        .insert(conn)
        .await?;
    }
    Ok(())
}

/// Copy metadata from a sent message to one local inbox copy without duplicating blobs.
pub async fn copy_sent_to_inbox<C: sea_orm::ConnectionTrait>(
    conn: &C,
    sent_attachments: &[mail_attachments::Model],
    inbox_message_id: i64,
) -> AppResult<()> {
    for attachment in sent_attachments {
        mail_attachments::ActiveModel {
            id: sea_orm::NotSet,
            sent_message_id: Set(None),
            inbox_message_id: Set(Some(inbox_message_id)),
            filename: Set(attachment.filename.clone()),
            content_type: Set(attachment.content_type.clone()),
            size_bytes: Set(attachment.size_bytes),
            storage_key: Set(attachment.storage_key.clone()),
            created_at: Set(Some(now())),
        }
        .insert(conn)
        .await?;
    }
    Ok(())
}

pub fn total_size(rows: &[mail_attachments::Model]) -> i64 {
    rows.iter().map(|row| row.size_bytes).sum()
}

#[cfg(test)]
mod tests {
    use super::{AttachmentUpload, clean_filename, normalize_content_type, validate_uploads};
    use crate::services::mail_settings::MailLimits;

    #[test]
    fn filenames_and_mime_types_are_normalized() {
        assert_eq!(
            clean_filename("../../报告\"最终\".pdf", "fallback"),
            "报告_最终_.pdf"
        );
        assert_eq!(
            clean_filename("C:\\Users\\me\\photo.png", "fallback"),
            "photo.png"
        );
        assert_eq!(clean_filename("..", "fallback"), "fallback");
        assert_eq!(
            normalize_content_type(Some("APPLICATION/PDF; charset=utf-8")),
            "application/pdf"
        );
        assert_eq!(
            normalize_content_type(Some("text/html\r\nX-Evil: 1")),
            "application/octet-stream"
        );
        assert_eq!(normalize_content_type(None), "application/octet-stream");
    }

    #[test]
    fn upload_validation_decodes_and_rejects_bad_or_oversize_payloads() {
        let limits = MailLimits::default();
        let valid = validate_uploads(
            &[AttachmentUpload {
                filename: "hello.txt".to_string(),
                content_type: Some("text/plain".to_string()),
                data_base64: "aGVsbG8=".to_string(),
            }],
            &limits,
        )
        .unwrap();
        assert_eq!(valid[0].data, b"hello");
        assert!(
            validate_uploads(
                &[AttachmentUpload {
                    filename: "bad.bin".to_string(),
                    content_type: None,
                    data_base64: "not base64!".to_string(),
                }],
                &limits
            )
            .is_err()
        );
        let huge = "A".repeat((limits.outbound_max_total_bytes / 3) * 4 + 8);
        assert!(
            validate_uploads(
                &[AttachmentUpload {
                    filename: "huge.bin".to_string(),
                    content_type: None,
                    data_base64: huge,
                }],
                &limits
            )
            .is_err()
        );
        let tiny = MailLimits {
            outbound_max_attachments: 1,
            ..MailLimits::default()
        };
        assert!(
            validate_uploads(
                &[
                    AttachmentUpload {
                        filename: "a.txt".to_string(),
                        content_type: None,
                        data_base64: "YQ==".to_string(),
                    },
                    AttachmentUpload {
                        filename: "b.txt".to_string(),
                        content_type: None,
                        data_base64: "Yg==".to_string(),
                    },
                ],
                &tiny,
            )
            .is_err()
        );
    }
}
