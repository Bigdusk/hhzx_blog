use chrono::Duration;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    Set,
};
use serde::{Deserialize, Serialize};

use crate::{
    entity::{article, comment, notification_jobs},
    error::{AppError, AppResult},
    services::{mail, notifications, outbound_mail},
    state::AppState,
    utils::now,
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum JobPayload {
    SubscriberArticle {
        article_id: i64,
    },
    Comment {
        article_id: i64,
        comment_id: i64,
        parent_id: Option<i64>,
    },
    ContentSync {
        log_id: i64,
    },
}

async fn enqueue(
    state: &AppState,
    kind: &str,
    payload: &JobPayload,
    dedup_key: Option<String>,
    max_attempts: i32,
) -> AppResult<()> {
    if let Some(key) = dedup_key.as_deref() {
        let exists = notification_jobs::Entity::find()
            .filter(notification_jobs::Column::DedupKey.eq(key))
            .one(&state.db)
            .await?;
        if exists.is_some() {
            return Ok(());
        }
    }
    let timestamp = now();
    let payload = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let result = notification_jobs::ActiveModel {
        id: sea_orm::NotSet,
        kind: Set(kind.to_string()),
        payload: Set(payload),
        dedup_key: Set(dedup_key.clone()),
        status: Set("pending".to_string()),
        attempts: Set(0),
        max_attempts: Set(max_attempts.clamp(1, 20)),
        next_attempt_at: Set(Some(timestamp)),
        last_error: Set(None),
        created_at: Set(Some(timestamp)),
        updated_at: Set(Some(timestamp)),
    }
    .insert(&state.db)
    .await;
    match result {
        Ok(_) => Ok(()),
        Err(error) => {
            if let Some(key) = dedup_key.as_deref() {
                let exists = notification_jobs::Entity::find()
                    .filter(notification_jobs::Column::DedupKey.eq(key))
                    .one(&state.db)
                    .await?;
                if exists.is_some() {
                    return Ok(());
                }
            }
            Err(error.into())
        }
    }
}

pub async fn enqueue_subscriber_article(
    state: &AppState,
    article_row: &article::Model,
) -> AppResult<()> {
    let stamp = article_row
        .update_time
        .or(article_row.publish_time)
        .map(|value| value.and_utc().timestamp())
        .unwrap_or_default();
    enqueue(
        state,
        "subscriber_article",
        &JobPayload::SubscriberArticle {
            article_id: article_row.id,
        },
        Some(format!("subscriber:{}:{stamp}", article_row.id)),
        8,
    )
    .await
}

pub async fn enqueue_comment(
    state: &AppState,
    article_id: i64,
    comment_id: i64,
    parent_id: Option<i64>,
) -> AppResult<()> {
    enqueue(
        state,
        "comment",
        &JobPayload::Comment {
            article_id,
            comment_id,
            parent_id,
        },
        Some(format!("comment:{comment_id}")),
        8,
    )
    .await
}

pub async fn enqueue_content_sync(state: &AppState, log_id: i64) -> AppResult<()> {
    enqueue(
        state,
        "content_sync",
        &JobPayload::ContentSync { log_id },
        Some(format!("sync:{log_id}")),
        5,
    )
    .await
}

fn retry_delay_minutes(attempts: i32) -> i64 {
    let exponent = attempts.saturating_sub(1).clamp(0, 8) as u32;
    2_i64.pow(exponent).min(60)
}

async fn execute_job(state: &AppState, payload: &str) -> AppResult<()> {
    let payload: JobPayload = serde_json::from_str(payload).map_err(|error| {
        AppError::Internal(anyhow::anyhow!("invalid notification job payload: {error}"))
    })?;
    match payload {
        JobPayload::SubscriberArticle { article_id } => {
            if let Some(article_row) = article::Entity::find_by_id(article_id)
                .one(&state.db)
                .await?
                && article_row.status == 1
                && article_row.deleted_at.is_none()
            {
                mail::notify_subscribers_new_article(state, &article_row).await?;
            }
        }
        JobPayload::Comment {
            article_id,
            comment_id,
            parent_id,
        } => {
            let Some(article_row) = article::Entity::find_by_id(article_id)
                .one(&state.db)
                .await?
            else {
                return Ok(());
            };
            let Some(comment_row) = comment::Entity::find_by_id(comment_id)
                .one(&state.db)
                .await?
            else {
                return Ok(());
            };
            // Re-check publication state at execution time. A queued notification must not leak a
            // withdrawn article or a pending/rejected comment if moderation changed after enqueue.
            if article_row.status != 1
                || article_row.deleted_at.is_some()
                || comment_row.status != 1
            {
                return Ok(());
            }
            let parent = if let Some(parent_id) = parent_id {
                comment::Entity::find_by_id(parent_id)
                    .one(&state.db)
                    .await?
                    .filter(|row| row.status == 1)
            } else {
                None
            };
            notifications::notify_new_comment(state, &article_row, &comment_row, parent.as_ref())
                .await?;
        }
        JobPayload::ContentSync { log_id } => {
            crate::services::content_sync::process_sync_log(state, log_id).await?;
        }
    }
    Ok(())
}

/// Claims due jobs atomically per row, executes them, and applies exponential backoff on failure.
/// Jobs left in `processing` for more than 10 minutes are reclaimed after a process crash.
pub async fn process_due_jobs(state: &AppState, limit: usize) -> AppResult<usize> {
    let timestamp = now();
    let stale_before = timestamp - Duration::minutes(10);
    let rows = notification_jobs::Entity::find()
        .filter(
            Condition::any()
                .add(
                    Condition::all()
                        .add(notification_jobs::Column::Status.eq("pending"))
                        .add(
                            Condition::any()
                                .add(notification_jobs::Column::NextAttemptAt.is_null())
                                .add(notification_jobs::Column::NextAttemptAt.lte(timestamp)),
                        ),
                )
                .add(
                    Condition::all()
                        .add(notification_jobs::Column::Status.eq("processing"))
                        .add(notification_jobs::Column::UpdatedAt.lt(stale_before)),
                ),
        )
        .order_by_asc(notification_jobs::Column::Id)
        .limit(limit as u64)
        .all(&state.db)
        .await?;
    let mut processed = 0;
    for row in rows {
        let claim = notification_jobs::Entity::update_many()
            .col_expr(
                notification_jobs::Column::Status,
                sea_orm::sea_query::Expr::value("processing"),
            )
            .col_expr(
                notification_jobs::Column::UpdatedAt,
                sea_orm::sea_query::Expr::value(Some(timestamp)),
            )
            .filter(notification_jobs::Column::Id.eq(row.id))
            .filter(notification_jobs::Column::Status.eq(&row.status))
            .filter(notification_jobs::Column::UpdatedAt.eq(row.updated_at))
            .exec(&state.db)
            .await?;
        if claim.rows_affected == 0 {
            continue;
        }
        processed += 1;
        let job_id = row.id;
        let max_attempts = row.max_attempts;
        let attempts = row.attempts.saturating_add(1);
        match execute_job(state, &row.payload).await {
            Ok(()) => {
                let mut active: notification_jobs::ActiveModel = row.into();
                active.status = Set("done".to_string());
                active.attempts = Set(attempts);
                active.last_error = Set(None);
                active.next_attempt_at = Set(None);
                active.updated_at = Set(Some(now()));
                active.update(&state.db).await?;
            }
            Err(error) => {
                let failed = attempts >= max_attempts;
                let mut active: notification_jobs::ActiveModel = row.into();
                active.status = Set(if failed {
                    "failed".to_string()
                } else {
                    "pending".to_string()
                });
                active.attempts = Set(attempts);
                active.last_error = Set(Some(error.to_string().chars().take(2000).collect()));
                active.next_attempt_at = Set(if failed {
                    None
                } else {
                    Some(now() + Duration::minutes(retry_delay_minutes(attempts)))
                });
                active.updated_at = Set(Some(now()));
                active.update(&state.db).await?;
                tracing::warn!(job_id, attempts, failed, error = %error, "通知任务执行失败");
            }
        }
    }
    Ok(processed)
}

/// Runs one durable maintenance sweep: notification jobs, due e-mail retries and stale claims.
pub async fn run_worker_tick(state: &AppState) -> AppResult<(usize, usize)> {
    let jobs = process_due_jobs(state, 20).await?;
    let emails = mail::retry_due_emails(state, 20).await?;
    let _ = outbound_mail::retry_due_sent(state, 20).await?;
    Ok((jobs, emails))
}
