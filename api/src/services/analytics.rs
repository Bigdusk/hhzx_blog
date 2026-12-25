use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter, Set,
};
use sha2::{Digest, Sha256};

use crate::{
    entity::{daily_stats, subscribers},
    error::AppResult,
    utils::now,
};

#[derive(Clone, Copy)]
pub enum StatField {
    Views,
    Likes,
    Articles,
    Comments,
    Users,
    Subscribers,
}

pub async fn bump_daily_stat<C: ConnectionTrait>(
    db: &C,
    field: StatField,
    delta: i64,
) -> AppResult<()> {
    let date = Utc::now().format("%Y-%m-%d").to_string();
    let existing = daily_stats::Entity::find()
        .filter(daily_stats::Column::StatDate.eq(date.clone()))
        .one(db)
        .await?;
    if let Some(row) = existing {
        let mut active = row.into_active_model();
        match field {
            StatField::Views => active.views = Set((active.views.unwrap() + delta).max(0)),
            StatField::Likes => active.likes = Set((active.likes.unwrap() + delta).max(0)),
            StatField::Articles => active.articles = Set((active.articles.unwrap() + delta).max(0)),
            StatField::Comments => active.comments = Set((active.comments.unwrap() + delta).max(0)),
            StatField::Users => active.users = Set((active.users.unwrap() + delta).max(0)),
            StatField::Subscribers => {
                active.subscribers = Set((active.subscribers.unwrap() + delta).max(0))
            }
        }
        active.update(db).await?;
    } else {
        daily_stats::ActiveModel {
            id: sea_orm::NotSet,
            stat_date: Set(date),
            views: Set(if matches!(field, StatField::Views) {
                delta.max(0)
            } else {
                0
            }),
            likes: Set(if matches!(field, StatField::Likes) {
                delta.max(0)
            } else {
                0
            }),
            articles: Set(if matches!(field, StatField::Articles) {
                delta.max(0)
            } else {
                0
            }),
            comments: Set(if matches!(field, StatField::Comments) {
                delta.max(0)
            } else {
                0
            }),
            users: Set(if matches!(field, StatField::Users) {
                delta.max(0)
            } else {
                0
            }),
            subscribers: Set(if matches!(field, StatField::Subscribers) {
                delta.max(0)
            } else {
                0
            }),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn new_token() -> String {
    nanoid::nanoid!(48)
}

pub async fn active_subscriber_count<C: ConnectionTrait>(db: &C) -> AppResult<u64> {
    use sea_orm::PaginatorTrait;
    Ok(subscribers::Entity::find()
        .filter(subscribers::Column::Status.eq("confirmed"))
        .count(db)
        .await?)
}

pub fn now_minus_minutes(_minutes: i64) -> chrono::NaiveDateTime {
    now()
}
