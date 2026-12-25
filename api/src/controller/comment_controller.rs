use std::{collections::HashMap, time::Duration};

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::HeaderMap,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, EntityTrait, IntoActiveModel, Order, PaginatorTrait,
    QueryFilter, QueryOrder, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{AuthUser, optional_auth},
    entity::{article, comment, user},
    error::{AppError, AppResult},
    extract::ClientIp,
    response::{ApiResponse, PageData, normalize_page, success},
    services::{
        analytics::{StatField, bump_daily_stat, hash_token, new_token},
        notifications::{create_notification, schedule_comment_notification},
    },
    state::AppState,
    utils::{
        format_datetime, now,
        text::{validate_comment_text, validate_qq, validate_web_url},
    },
};

#[derive(Debug, Clone, Serialize)]
pub struct CommentView {
    pub id: i64,
    pub article_id: i64,
    pub parent_id: Option<i64>,
    pub user_id: Option<i64>,
    pub author_name: String,
    pub qq: String,
    pub web_url: Option<String>,
    pub content: String,
    pub status: i8,
    pub created_at: Option<String>,
    pub replies: Vec<CommentView>,
    pub can_manage: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manage_token: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AdminCommentView {
    pub id: i64,
    pub article_id: i64,
    pub article_title: String,
    pub parent_id: Option<i64>,
    pub author_name: String,
    pub qq: String,
    pub content: String,
    pub status: i8,
    pub created_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CommentCreate {
    pub qq: String,
    pub web_url: Option<String>,
    pub content: String,
    pub parent_id: Option<i64>,
    pub captcha_id: Option<String>,
    pub captcha_answer: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CommentPageQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct AdminCommentQuery {
    pub page: Option<u64>,
    pub size: Option<u64>,
    pub keyword: Option<String>,
    pub status: Option<i8>,
}

#[derive(Debug, Deserialize)]
pub struct CommentEditPayload {
    pub content: String,
    pub qq: Option<String>,
    pub web_url: Option<String>,
    pub manage_token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CommentTokenQuery {
    pub token: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CaptchaResponse {
    pub captcha_id: String,
    pub question: String,
    pub required: bool,
    pub expires_in_seconds: u64,
}

fn display_name(model: &comment::Model, users: &HashMap<i64, user::Model>) -> String {
    model
        .user_id
        .and_then(|id| users.get(&id))
        .and_then(|user| {
            user.nickname
                .clone()
                .filter(|name| !name.trim().is_empty())
                .or_else(|| Some(user.username.clone()))
        })
        .unwrap_or_else(|| "访客".to_string())
}

fn token_from<'a>(headers: &'a HeaderMap, fallback: Option<&'a str>) -> Option<&'a str> {
    fallback
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            headers
                .get("x-comment-token")
                .and_then(|value| value.to_str().ok())
        })
}

fn authenticated_manages(auth: Option<&AuthUser>, row: &comment::Model) -> bool {
    auth.map(|auth| auth.can("comment:manage") || row.user_id == Some(auth.user.id))
        .unwrap_or(false)
}

fn view_for(
    row: &comment::Model,
    users: &HashMap<i64, user::Model>,
    auth: Option<&AuthUser>,
    manage_token: Option<String>,
) -> CommentView {
    CommentView {
        id: row.id,
        article_id: row.article_id,
        parent_id: row.comment_id,
        user_id: row.user_id,
        author_name: display_name(row, users),
        qq: row.qq.clone(),
        web_url: row.web_url.clone(),
        content: row.content.clone(),
        status: row.status,
        created_at: format_datetime(row.create_time),
        replies: Vec::new(),
        can_manage: authenticated_manages(auth, row),
        manage_token,
    }
}

async fn authorize_manage(
    state: &AppState,
    headers: &HeaderMap,
    row: &comment::Model,
    token: Option<&str>,
) -> AppResult<Option<AuthUser>> {
    if let Some(token) = token
        && let Some(expected) = row.manage_token_hash.as_deref()
        && expected == hash_token(token.trim())
    {
        return Ok(None);
    }
    let auth = optional_auth(state, headers).await;
    if authenticated_manages(auth.as_ref(), row) {
        return Ok(auth);
    }
    Err(AppError::Forbidden(
        "没有权限修改或撤回这条留言".to_string(),
    ))
}

async fn load_users<C: sea_orm::ConnectionTrait>(
    db: &C,
    comments: &[comment::Model],
) -> AppResult<HashMap<i64, user::Model>> {
    let ids: Vec<i64> = comments.iter().filter_map(|item| item.user_id).collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = user::Entity::find()
        .filter(user::Column::Id.is_in(ids))
        .all(db)
        .await?;
    Ok(rows.into_iter().map(|row| (row.id, row)).collect())
}

pub async fn admin_comment_views<C: sea_orm::ConnectionTrait>(
    db: &C,
    rows: &[comment::Model],
) -> AppResult<Vec<AdminCommentView>> {
    let users = load_users(db, rows).await?;
    let article_ids: Vec<i64> = rows.iter().map(|row| row.article_id).collect();
    let articles = if article_ids.is_empty() {
        Vec::new()
    } else {
        article::Entity::find()
            .filter(article::Column::Id.is_in(article_ids))
            .all(db)
            .await?
    };
    Ok(rows
        .iter()
        .map(|row| AdminCommentView {
            id: row.id,
            article_id: row.article_id,
            article_title: articles
                .iter()
                .find(|article| article.id == row.article_id)
                .map(|article| article.title.clone())
                .unwrap_or_else(|| "已删除文章".to_string()),
            parent_id: row.comment_id,
            author_name: display_name(row, &users),
            qq: row.qq.clone(),
            content: row.content.clone(),
            status: row.status,
            created_at: format_datetime(row.create_time),
        })
        .collect())
}

pub async fn captcha(
    State(state): State<AppState>,
) -> AppResult<Json<ApiResponse<CaptchaResponse>>> {
    let required = crate::services::features::effective(&state)
        .await?
        .comment_captcha_enabled;
    let (captcha_id, question) = if required {
        state.captcha.issue()
    } else {
        (String::new(), String::new())
    };
    Ok(success(CaptchaResponse {
        captcha_id,
        question,
        required,
        expires_in_seconds: 600,
    }))
}

pub async fn list_by_article(
    State(state): State<AppState>,
    Path(article_id): Path<i64>,
    Query(query): Query<CommentPageQuery>,
    headers: HeaderMap,
) -> AppResult<Json<ApiResponse<PageData<CommentView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 10, 50);
    let published = article::Entity::find_by_id(article_id)
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .is_some();
    if !published {
        return Err(AppError::NotFound("文章不存在或尚未发布".to_string()));
    }
    let auth = optional_auth(&state, &headers).await;
    let paginator = comment::Entity::find()
        .filter(comment::Column::ArticleId.eq(article_id))
        .filter(comment::Column::Status.eq(1))
        .filter(comment::Column::CommentId.is_null())
        .order_by(comment::Column::CreateTime, Order::Asc)
        .order_by(comment::Column::Id, Order::Asc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let root_rows = paginator.fetch_page(page - 1).await?;
    let root_ids: Vec<i64> = root_rows.iter().map(|row| row.id).collect();
    let reply_rows = if root_ids.is_empty() {
        Vec::new()
    } else {
        comment::Entity::find()
            .filter(comment::Column::ArticleId.eq(article_id))
            .filter(comment::Column::Status.eq(1))
            .filter(comment::Column::CommentId.is_in(root_ids.clone()))
            .order_by(comment::Column::CreateTime, Order::Asc)
            .order_by(comment::Column::Id, Order::Asc)
            .all(&state.db)
            .await?
    };
    let mut all_rows = root_rows.clone();
    all_rows.extend(reply_rows.clone());
    let users = load_users(&state.db, &all_rows).await?;

    let mut views: Vec<CommentView> = root_rows
        .iter()
        .map(|row| view_for(row, &users, auth.as_ref(), None))
        .collect();
    let mut index: HashMap<i64, usize> = views
        .iter()
        .enumerate()
        .map(|(i, view)| (view.id, i))
        .collect();
    for child in &reply_rows {
        if let Some(parent_id) = child.comment_id
            && let Some(&position) = index.get(&parent_id)
        {
            let mut child_view = view_for(child, &users, auth.as_ref(), None);
            child_view.parent_id = Some(parent_id);
            views[position].replies.push(child_view);
        }
    }
    let _ = &mut index;
    Ok(success(PageData::new(views, total, page, size)))
}

pub async fn create(
    State(state): State<AppState>,
    client: ClientIp,
    headers: HeaderMap,
    Path(article_id): Path<i64>,
    Json(payload): Json<CommentCreate>,
) -> AppResult<Json<ApiResponse<CommentView>>> {
    let features = crate::services::features::effective(&state).await?;
    if !features.comments_enabled {
        return Err(AppError::Forbidden("评论功能已关闭".to_string()));
    }
    if !state.limiter.check(
        &format!("comment:{}", client.0),
        10,
        Duration::from_secs(60),
    ) {
        return Err(AppError::TooManyRequests(
            "留言过于频繁，请稍后再试".to_string(),
        ));
    }

    if features.comment_captcha_enabled {
        let id = payload.captcha_id.as_deref().unwrap_or_default();
        let answer = payload.captcha_answer.as_deref().unwrap_or_default();
        if !state.captcha.verify(id, answer) {
            return Err(AppError::BadRequest(
                "验证码错误或已过期，请刷新后重试".to_string(),
            ));
        }
    }

    let article_row = article::Entity::find_by_id(article_id)
        .filter(article::Column::Status.eq(1))
        .filter(article::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("文章不存在或尚未发布".to_string()))?;

    let qq = validate_qq(&payload.qq)?;
    let web_url = validate_web_url(payload.web_url.as_deref())?;
    let content = validate_comment_text(&payload.content)?;

    let mut parent_row = None;
    let mut root_parent_id = None;
    if let Some(parent_id) = payload.parent_id {
        let parent = comment::Entity::find_by_id(parent_id)
            .one(&state.db)
            .await?
            .ok_or_else(|| AppError::BadRequest("要回复的评论不存在".to_string()))?;
        if parent.article_id != article_id || parent.status != 1 {
            return Err(AppError::BadRequest("不能回复该评论".to_string()));
        }
        root_parent_id = Some(parent.comment_id.unwrap_or(parent.id));
        parent_row = Some(parent);
    }

    let auth = optional_auth(&state, &headers).await;
    let timestamp = now();
    let require_approval =
        crate::controller::settings_controller::comment_moderation_enabled(&state.db).await?;
    let status = if require_approval { 0 } else { 1 };
    let raw_manage_token = new_token();
    let manage_token_hash = hash_token(&raw_manage_token);
    let created = comment::ActiveModel {
        id: sea_orm::NotSet,
        comment_id: Set(root_parent_id),
        article_id: Set(article_id),
        user_id: Set(auth.as_ref().map(|auth| auth.user.id)),
        qq: Set(qq),
        web_url: Set(web_url),
        content: Set(content),
        create_time: Set(Some(timestamp)),
        update_time: Set(Some(timestamp)),
        status: Set(status),
        manage_token_hash: Set(Some(manage_token_hash)),
        ip: Set(Some(client.0.clone())),
    }
    .insert(&state.db)
    .await?;
    let _ = bump_daily_stat(&state.db, StatField::Comments, 1).await;
    // Pending comments are not announced yet. Approval enqueues the durable notification so a
    // rejected or withdrawn comment can never leak through the mail/notification worker.
    if created.status == 1 {
        schedule_comment_notification(&state, &article_row, &created, parent_row.as_ref()).await;
    }

    let users = load_users(&state.db, std::slice::from_ref(&created)).await?;
    let mut view = view_for(&created, &users, auth.as_ref(), Some(raw_manage_token));
    view.can_manage = true;
    Ok(success(view))
}

pub async fn edit(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(payload): Json<CommentEditPayload>,
) -> AppResult<Json<ApiResponse<CommentView>>> {
    let row = comment::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("评论不存在".to_string()))?;
    let token = token_from(&headers, payload.manage_token.as_deref());
    let auth = authorize_manage(&state, &headers, &row, token).await?;
    if row.status == 2 {
        return Err(AppError::BadRequest("已驳回的评论不能编辑".to_string()));
    }
    let content = validate_comment_text(&payload.content)?;
    let content_changed = content != row.content;
    let web_url = match payload.web_url.as_deref() {
        Some(value) => validate_web_url(Some(value))?,
        None => row.web_url.clone(),
    };
    let qq = match payload.qq.as_deref() {
        Some(value) if !value.trim().is_empty() => validate_qq(value)?,
        _ => row.qq.clone(),
    };
    let mut active = row.clone().into_active_model();
    active.content = Set(content);
    active.web_url = Set(web_url);
    active.qq = Set(qq);
    // Editing a previously approved comment must not bypass pre-moderation. Moderators may edit
    // directly; everyone else re-enters the pending queue when the visible content changes.
    if content_changed
        && crate::controller::settings_controller::comment_moderation_enabled(&state.db).await?
        && !auth.as_ref().is_some_and(|user| user.can("comment:manage"))
    {
        active.status = Set(0);
    }
    active.update_time = Set(Some(now()));
    let updated = active.update(&state.db).await?;
    let users = load_users(&state.db, std::slice::from_ref(&updated)).await?;
    Ok(success(view_for(&updated, &users, auth.as_ref(), None)))
}

pub async fn withdraw(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<CommentTokenQuery>,
    headers: HeaderMap,
) -> AppResult<Json<ApiResponse<bool>>> {
    let row = comment::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("评论不存在".to_string()))?;
    let token = token_from(&headers, query.token.as_deref());
    authorize_manage(&state, &headers, &row, token).await?;
    delete_comment_tree(&state, id).await?;
    Ok(success(true))
}

pub async fn list_admin(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Query(query): Query<AdminCommentQuery>,
) -> AppResult<Json<ApiResponse<PageData<AdminCommentView>>>> {
    let (page, size) = normalize_page(query.page, query.size, 10, 100);
    let mut select = comment::Entity::find();
    if let Some(status) = query.status {
        select = select.filter(comment::Column::Status.eq(status));
    }
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if keyword.chars().count() > 50 {
            return Err(AppError::BadRequest(
                "搜索关键字不能超过 50 个字符".to_string(),
            ));
        }
        let pattern = format!("%{}%", keyword.replace('%', "\\%").replace('_', "\\_"));
        select = select.filter(
            Condition::any()
                .add(comment::Column::Content.like(&pattern))
                .add(comment::Column::Qq.like(&pattern)),
        );
    }
    let paginator = select
        .order_by(comment::Column::Id, Order::Desc)
        .paginate(&state.db, size);
    let total = paginator.num_items().await?;
    let rows = paginator.fetch_page(page - 1).await?;
    let items = admin_comment_views(&state.db, &rows).await?;
    Ok(success(PageData::new(items, total, page, size)))
}

async fn set_status(state: &AppState, id: i64, status: i8) -> AppResult<Json<ApiResponse<bool>>> {
    let row = comment::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("评论不存在".to_string()))?;
    let mut active = row.clone().into_active_model();
    active.status = Set(status);
    active.update_time = Set(Some(now()));
    let updated = active.update(&state.db).await?;
    if status == 1
        && row.status != 1
        && let Some(article_row) = article::Entity::find_by_id(updated.article_id)
            .one(&state.db)
            .await?
    {
        let parent = if let Some(parent_id) = updated.comment_id {
            comment::Entity::find_by_id(parent_id)
                .one(&state.db)
                .await?
        } else {
            None
        };
        schedule_comment_notification(state, &article_row, &updated, parent.as_ref()).await;
    }
    if status == 1
        && row.status != 1
        && let Some(user_id) = updated.user_id
    {
        let _ = create_notification(
            state,
            user_id,
            "comment",
            "留言已通过审核",
            &format!(
                "你的留言已公开：{}",
                crate::utils::text::markdown_excerpt(&updated.content, 60)
            ),
            None,
        )
        .await;
    }
    Ok(success(true))
}

pub async fn approve(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    set_status(&state, id, 1).await
}

pub async fn reject(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    set_status(&state, id, 2).await
}

async fn delete_comment_tree(state: &AppState, id: i64) -> AppResult<()> {
    let txn = state.db.begin().await?;
    let mut all_ids = vec![id];
    let mut frontier = vec![id];
    while !frontier.is_empty() {
        let children = comment::Entity::find()
            .filter(comment::Column::CommentId.is_in(frontier))
            .all(&txn)
            .await?;
        let next: Vec<i64> = children.iter().map(|child| child.id).collect();
        if next.is_empty() {
            break;
        }
        all_ids.extend(next.iter().copied());
        frontier = next;
    }
    comment::Entity::delete_many()
        .filter(comment::Column::Id.is_in(all_ids))
        .exec(&txn)
        .await?;
    txn.commit().await?;
    Ok(())
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let existing = comment::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("评论不存在".to_string()))?;
    delete_comment_tree(&state, existing.id).await?;
    Ok(success(true))
}
