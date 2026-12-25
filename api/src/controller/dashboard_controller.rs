use axum::{Extension, Json, extract::State};
use chrono::{Duration, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Statement,
};
use serde::Serialize;

use crate::{
    auth::AuthUser,
    entity::{article, comment, daily_stats, user},
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    state::AppState,
};

use super::{
    article_controller::{ArticleCard, article_cards},
    comment_controller::{AdminCommentView, admin_comment_views},
};

#[derive(Debug, Serialize)]
pub struct DashboardStats {
    pub articles_total: u64,
    pub articles_published: u64,
    pub articles_draft: u64,
    pub articles_scheduled: u64,
    pub articles_trash: u64,
    pub comments_total: u64,
    pub comments_pending: u64,
    pub categories_total: u64,
    pub tags_total: u64,
    pub users_total: Option<u64>,
    pub views_total: i64,
    pub likes_total: i64,
    pub subscribers_total: u64,
}

#[derive(Debug, Serialize)]
pub struct DailyStatPoint {
    pub date: String,
    pub views: i64,
    pub likes: i64,
    pub articles: i64,
    pub comments: i64,
    pub users: i64,
    pub subscribers: i64,
}

#[derive(Debug, Serialize)]
pub struct DashboardResponse {
    pub stats: DashboardStats,
    pub recent_articles: Vec<ArticleCard>,
    pub recent_comments: Vec<AdminCommentView>,
    pub trends: Vec<DailyStatPoint>,
}

pub async fn overview(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<DashboardResponse>>> {
    if !auth.can("dashboard:view") {
        return Err(AppError::Forbidden("没有访问后台仪表盘的权限".to_string()));
    }
    let can_manage_articles = auth.can("article:manage");
    let scoped_articles = || {
        let mut query = article::Entity::find();
        if !can_manage_articles {
            query = query.filter(article::Column::UserId.eq(auth.user.id));
        }
        query
    };

    // One aggregate query replaces separate COUNT queries and loading every article row just to
    // sum views/likes. CAST keeps SUM(DECIMAL) decodable as i64 on MySQL; SQLite uses INTEGER.
    let signed = if state.db.get_database_backend() == DbBackend::MySql {
        "SIGNED"
    } else {
        "INTEGER"
    };
    let scope = if can_manage_articles {
        ""
    } else {
        " AND user_id = ?"
    };
    let article_sql = format!(
        "SELECT COUNT(*) AS total, \
         COALESCE(SUM(CASE WHEN deleted_at IS NULL AND status = 1 THEN 1 ELSE 0 END), 0) AS published, \
         COALESCE(SUM(CASE WHEN deleted_at IS NULL AND status = 0 THEN 1 ELSE 0 END), 0) AS draft, \
         COALESCE(SUM(CASE WHEN deleted_at IS NULL AND status = 2 THEN 1 ELSE 0 END), 0) AS scheduled, \
         COALESCE(SUM(CASE WHEN deleted_at IS NOT NULL THEN 1 ELSE 0 END), 0) AS trash, \
         CAST(COALESCE(SUM(CASE WHEN deleted_at IS NULL THEN COALESCE(views, 0) ELSE 0 END), 0) AS {signed}) AS views_total, \
         CAST(COALESCE(SUM(CASE WHEN deleted_at IS NULL THEN COALESCE(likes, 0) ELSE 0 END), 0) AS {signed}) AS likes_total \
         FROM `article` WHERE 1 = 1{scope}"
    );
    let mut values = Vec::new();
    if !can_manage_articles {
        values.push(auth.user.id.into());
    }
    let article_row = state
        .db
        .query_one_raw(Statement::from_sql_and_values(
            state.db.get_database_backend(),
            &article_sql,
            values,
        ))
        .await?
        .ok_or_else(|| {
            AppError::Internal(anyhow::anyhow!("dashboard aggregate returned no row"))
        })?;
    let articles_total = article_row.try_get_by_index::<i64>(0)?.max(0) as u64;
    let articles_published = article_row.try_get_by_index::<i64>(1)?.max(0) as u64;
    let articles_draft = article_row.try_get_by_index::<i64>(2)?.max(0) as u64;
    let articles_scheduled = article_row.try_get_by_index::<i64>(3)?.max(0) as u64;
    let articles_trash = article_row.try_get_by_index::<i64>(4)?.max(0) as u64;
    let views_total = article_row.try_get_by_index::<i64>(5)?;
    let likes_total = article_row.try_get_by_index::<i64>(6)?;

    let global_row = state
        .db
        .query_one_raw(Statement::from_string(
            state.db.get_database_backend(),
            "SELECT \
             (SELECT COUNT(*) FROM `comment`) AS comments_total, \
             (SELECT COUNT(*) FROM `comment` WHERE status = 0) AS comments_pending, \
             (SELECT COUNT(*) FROM `category`) AS categories_total, \
             (SELECT COUNT(*) FROM `tags`) AS tags_total, \
             (SELECT COUNT(*) FROM `subscribers` WHERE status = 'confirmed') AS subscribers_total"
                .to_string(),
        ))
        .await?
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("dashboard counts returned no row")))?;
    let can_manage_comments = auth.can("comment:manage");
    // Comment contents, moderation state and commenter identifiers belong to moderators only.
    // Other dashboard viewers still get aggregate article statistics scoped above.
    let comments_total = if can_manage_comments {
        global_row.try_get_by_index::<i64>(0)?.max(0) as u64
    } else {
        0
    };
    let comments_pending = if can_manage_comments {
        global_row.try_get_by_index::<i64>(1)?.max(0) as u64
    } else {
        0
    };
    let categories_total = global_row.try_get_by_index::<i64>(2)?.max(0) as u64;
    let tags_total = global_row.try_get_by_index::<i64>(3)?.max(0) as u64;
    let subscribers_total = global_row.try_get_by_index::<i64>(4)?.max(0) as u64;
    let users_total = if auth.can("user:manage") {
        Some(user::Entity::find().count(&state.db).await?)
    } else {
        None
    };

    let recent_models = scoped_articles()
        .filter(article::Column::DeletedAt.is_null())
        .order_by_desc(article::Column::UpdateTime)
        .order_by_desc(article::Column::Id)
        .limit(5)
        .all(&state.db)
        .await?;
    let recent_articles = article_cards(&state.db, recent_models).await?;

    let recent_comment_models = if can_manage_comments {
        comment::Entity::find()
            .order_by_desc(comment::Column::Id)
            .limit(5)
            .all(&state.db)
            .await?
    } else {
        Vec::new()
    };
    let recent_comments = admin_comment_views(&state.db, &recent_comment_models).await?;

    let today = Utc::now().date_naive();
    let dates: Vec<String> = (0..14)
        .rev()
        .map(|offset| {
            (today - Duration::days(offset))
                .format("%Y-%m-%d")
                .to_string()
        })
        .collect();
    let stat_rows = daily_stats::Entity::find()
        .filter(daily_stats::Column::StatDate.is_in(dates.clone()))
        .all(&state.db)
        .await?;
    let trends = dates
        .into_iter()
        .map(|date| {
            let row = stat_rows.iter().find(|row| row.stat_date == date);
            DailyStatPoint {
                date,
                views: row.map(|item| item.views).unwrap_or(0),
                likes: row.map(|item| item.likes).unwrap_or(0),
                articles: row.map(|item| item.articles).unwrap_or(0),
                comments: row.map(|item| item.comments).unwrap_or(0),
                users: row.map(|item| item.users).unwrap_or(0),
                subscribers: row.map(|item| item.subscribers).unwrap_or(0),
            }
        })
        .collect();

    Ok(success(DashboardResponse {
        stats: DashboardStats {
            articles_total,
            articles_published,
            articles_draft,
            articles_scheduled,
            articles_trash,
            comments_total,
            comments_pending,
            categories_total,
            tags_total,
            users_total,
            views_total,
            likes_total,
            subscribers_total,
        },
        recent_articles,
        recent_comments,
        trends,
    }))
}
