use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};

use crate::{
    entity::{article, comment, notifications, user},
    error::AppResult,
    services::mail,
    state::AppState,
    utils::now,
};

pub async fn create_notification(
    state: &AppState,
    user_id: i64,
    kind: &str,
    title: &str,
    content: &str,
    link: Option<&str>,
) -> AppResult<()> {
    notifications::ActiveModel {
        id: sea_orm::NotSet,
        user_id: Set(user_id),
        kind: Set(kind.to_string()),
        title: Set(title.to_string()),
        content: Set(content.to_string()),
        link: Set(link.map(ToOwned::to_owned)),
        read_at: Set(None),
        created_at: Set(Some(now())),
    }
    .insert(&state.db)
    .await?;
    Ok(())
}

pub async fn notify_new_comment(
    state: &AppState,
    article_row: &article::Model,
    created: &comment::Model,
    parent: Option<&comment::Model>,
) -> AppResult<()> {
    let link = article_row
        .slug
        .as_deref()
        .map(|slug| format!("/article/{slug}#comments"))
        .unwrap_or_else(|| format!("/article/{}#comments", article_row.id));
    let status_note = if created.status == 0 {
        "（待审核）"
    } else {
        ""
    };

    if let Some(author_id) = article_row.user_id
        && Some(author_id) != created.user_id
        && parent.and_then(|item| item.user_id) != Some(author_id)
    {
        create_notification(
            state,
            author_id,
            "comment",
            "文章收到新留言",
            &format!(
                "《{}》收到新留言{status_note}：{}",
                article_row.title,
                crate::utils::text::markdown_excerpt(&created.content, 80)
            ),
            Some(&link),
        )
        .await?;
        if let Some(author) = user::Entity::find_by_id(author_id).one(&state.db).await?
            && author.email_verified
            && let Some(email) = author.email.as_deref()
        {
            let text = format!(
                "《{}》收到新留言{}：\n\n{}\n\n查看：{}{}",
                article_row.title, status_note, created.content, state.config.public_url, link
            );
            // Queue the message instead of performing SMTP I/O inside the durable job worker.
            // The dedicated mail worker delivers it without blocking comment/sync jobs.
            let _ = mail::queue_email(
                state,
                email,
                &format!("《{}》有新留言", article_row.title),
                &text,
                None,
            )
            .await;
        }
    }

    if let Some(parent_row) = parent
        && let Some(parent_user_id) = parent_row.user_id
        && Some(parent_user_id) != created.user_id
        && Some(parent_user_id) != article_row.user_id
    {
        create_notification(
            state,
            parent_user_id,
            "reply",
            "你的留言收到回复",
            &format!(
                "{} 回复了你{status_note}：{}",
                created.qq,
                crate::utils::text::markdown_excerpt(&created.content, 80)
            ),
            Some(&link),
        )
        .await?;
    }
    Ok(())
}

/// Persists the comment notification job outside the request path.
pub async fn schedule_comment_notification(
    state: &AppState,
    article_row: &article::Model,
    created: &comment::Model,
    parent: Option<&comment::Model>,
) {
    if let Err(error) = crate::services::jobs::enqueue_comment(
        state,
        article_row.id,
        created.id,
        parent.map(|item| item.id),
    )
    .await
    {
        tracing::warn!(error = %error, article_id = article_row.id, comment_id = created.id, "持久化评论通知任务失败");
    }
}

pub async fn admin_user_ids(state: &AppState) -> AppResult<Vec<i64>> {
    use crate::entity::{permissions, roles_permissions, user_roles};
    // The built-in administrator role is identified by the wildcard permission in auth helpers.
    // Querying all role links through user_roles is cheap and avoids duplicating RBAC logic here.
    let wildcard = permissions::Entity::find()
        .filter(permissions::Column::PermissionName.eq("*"))
        .one(&state.db)
        .await?;
    let Some(wildcard) = wildcard else {
        return Ok(Vec::new());
    };
    let role_ids: Vec<i64> = roles_permissions::Entity::find()
        .filter(roles_permissions::Column::PermissionsId.eq(Some(wildcard.id)))
        .all(&state.db)
        .await?
        .into_iter()
        .filter_map(|item| item.roles_id)
        .collect();
    if role_ids.is_empty() {
        return Ok(Vec::new());
    }
    let user_ids = user_roles::Entity::find()
        .filter(user_roles::Column::RoleId.is_in(role_ids))
        .all(&state.db)
        .await?
        .into_iter()
        .map(|item| item.user_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(user_ids)
}
