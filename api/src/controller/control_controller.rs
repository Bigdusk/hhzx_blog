use axum::{
    Extension, Json,
    extract::{Path, State},
};
use sea_orm::{EntityTrait, QueryOrder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    auth::AuthUser,
    controller::{
        article_controller, dashboard_controller, mailbox_controller, media_controller,
        seo_push_controller, settings_controller, sync_controller,
    },
    entity::user,
    error::{AppError, AppResult},
    response::{ApiResponse, success},
    services::{
        features::{self, SiteFeatures, SiteFeaturesUpdate},
        index_check, jobs, mail, mailboxes as mailbox_service,
        mta_settings::{self, InboundSettingsUpdate, InboundSettingsView},
        offsite_backup, outbound_mail,
    },
    state::AppState,
};

#[derive(Clone, Debug, Serialize)]
pub struct ControlEndpoint {
    pub group: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub description: &'static str,
}

const ENDPOINTS: [ControlEndpoint; 27] = [
    ControlEndpoint {
        group: "内容",
        method: "GET/POST",
        path: "/api/admin/articles",
        description: "文章列表、新建、草稿/定时/发布、回收站与历史版本",
    },
    ControlEndpoint {
        group: "内容",
        method: "GET/PUT/DELETE",
        path: "/api/admin/articles/{id}",
        description: "文章详情、更新、软删除",
    },
    ControlEndpoint {
        group: "内容",
        method: "GET/POST",
        path: "/api/admin/categories",
        description: "分类列表与新建；/api/admin/categories/{id} 更新删除",
    },
    ControlEndpoint {
        group: "内容",
        method: "GET/POST",
        path: "/api/admin/tags",
        description: "标签列表与新建；/api/admin/tags/{id} 更新删除",
    },
    ControlEndpoint {
        group: "互动",
        method: "GET/DELETE",
        path: "/api/admin/comments",
        description: "评论审核/删除；/{id}/approve、/{id}/reject 审核",
    },
    ControlEndpoint {
        group: "内容",
        method: "GET/POST/DELETE",
        path: "/api/admin/media",
        description: "媒体库、孤立清理、删除与上传 /api/files",
    },
    ControlEndpoint {
        group: "账号",
        method: "GET/PUT/DELETE",
        path: "/api/admin/users",
        description: "用户列表、资料/角色/重置密码、删除；/{id}",
    },
    ControlEndpoint {
        group: "账号",
        method: "GET/POST/PUT/DELETE",
        path: "/api/admin/roles",
        description: "角色与权限管理；/api/admin/permissions 权限列表",
    },
    ControlEndpoint {
        group: "账号",
        method: "POST/PUT/DELETE",
        path: "/api/admin/timeline",
        description: "站点时间线管理",
    },
    ControlEndpoint {
        group: "站点",
        method: "GET/PUT",
        path: "/api/admin/settings",
        description: "站点名称、首页、页脚、评论审核、主题色等；可改用 control/site",
    },
    ControlEndpoint {
        group: "邮件",
        method: "GET/POST/PUT/DELETE",
        path: "/api/admin/mailboxes",
        description: "邮箱目录、分配、绑定、启停、删除与收件视图",
    },
    ControlEndpoint {
        group: "邮件",
        method: "GET/PUT",
        path: "/api/admin/mailboxes/config",
        description: "邮箱默认域名与注册自动分配；可改用 control/mailbox-policy",
    },
    ControlEndpoint {
        group: "邮件",
        method: "GET/PUT",
        path: "/api/admin/mailboxes/inbound-config",
        description: "收信网关参数/TLS；可改用 control/mail-gateway",
    },
    ControlEndpoint {
        group: "邮件",
        method: "GET/PUT/POST/DELETE",
        path: "/api/admin/mailboxes/{id}/messages",
        description: "管理员查看/删除任意邮箱邮件、标记已读",
    },
    ControlEndpoint {
        group: "邮件",
        method: "GET/POST",
        path: "/api/admin/subscribers",
        description: "订阅者列表与管理",
    },
    ControlEndpoint {
        group: "邮件",
        method: "GET/POST",
        path: "/api/admin/emails",
        description: "发件箱记录与手动重试 /{id}/retry",
    },
    ControlEndpoint {
        group: "SEO",
        method: "GET/PUT",
        path: "/api/admin/seo/push-config",
        description: "IndexNow/百度/Bing/Google 配置；可改用 control/seo-push",
    },
    ControlEndpoint {
        group: "SEO",
        method: "GET/POST",
        path: "/api/admin/seo/push-logs",
        description: "SEO 推送日志与手动重推 /push/{id}",
    },
    ControlEndpoint {
        group: "SEO",
        method: "GET/POST",
        path: "/api/admin/seo/article-index",
        description: "文章收录状态、单篇与批量复检",
    },
    ControlEndpoint {
        group: "分发",
        method: "GET/POST/PUT/DELETE",
        path: "/api/admin/sync/targets",
        description: "微信公众号草稿/Webhook 同步目标；可改用 control/sync-targets/{id}",
    },
    ControlEndpoint {
        group: "分发",
        method: "GET/POST",
        path: "/api/admin/sync/logs",
        description: "同步日志、手动重试与按文章手动同步",
    },
    ControlEndpoint {
        group: "运维",
        method: "GET/POST",
        path: "/api/admin/backup/export|import|offsite",
        description: "备份导出、合并导入、异地备份",
    },
    ControlEndpoint {
        group: "运维",
        method: "GET",
        path: "/api/admin/audit-logs",
        description: "操作审计日志查询",
    },
    ControlEndpoint {
        group: "运维",
        method: "GET",
        path: "/api/admin/dashboard",
        description: "仪表盘统计、趋势与近期内容",
    },
    ControlEndpoint {
        group: "控制",
        method: "GET",
        path: "/api/admin/control/overview",
        description: "一次获取全部可调配置、统计与接口索引",
    },
    ControlEndpoint {
        group: "控制",
        method: "PATCH/PUT",
        path: "/api/admin/control/features",
        description: "所有功能开关与维护模式（部分更新）",
    },
    ControlEndpoint {
        group: "控制",
        method: "POST",
        path: "/api/admin/control/actions/{action}",
        description: "执行缓存、定时发布、队列、重试、清理、补发邮箱等运维动作",
    },
];

#[derive(Debug, Serialize)]
pub struct ControlRuntimeInfo {
    pub public_url: String,
    pub inbound_bind: String,
    pub inbound_port: u16,
    pub outbound_smtp_configured: bool,
    pub mta_runtime_file_configured: bool,
    pub cache_entries: usize,
}

#[derive(Debug, Serialize)]
pub struct ControlOverview {
    pub features: SiteFeatures,
    pub site: settings_controller::SiteSettings,
    pub mailbox_policy: mailbox_service::MailboxPolicyView,
    pub mta: InboundSettingsView,
    pub seo_push: seo_push_controller::SeoPushConfigView,
    pub sync_targets: Vec<sync_controller::SyncTargetView>,
    /// Present only when the caller also has `dashboard:view`.
    pub stats: Option<dashboard_controller::DashboardStats>,
    pub runtime: ControlRuntimeInfo,
    pub endpoints: Vec<ControlEndpoint>,
}

pub async fn overview(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> AppResult<Json<ApiResponse<ControlOverview>>> {
    let features = features::effective(&state).await?;
    let site = settings_controller::read_settings(&state.db).await?;
    let mailbox_policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
    let mta = mta_settings::load(&state.db, &state.config.inbound_smtp, &state.config.mailbox)
        .await?
        .view();
    let Json(seo_response) = seo_push_controller::config(State(state.clone())).await?;
    let seo_push = seo_response
        .data
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("SEO 配置响应为空")))?;
    let Json(sync_response) =
        sync_controller::list_targets(State(state.clone()), Extension(auth.clone())).await?;
    let sync_targets = sync_response.data.unwrap_or_default();
    let stats = if auth.can("dashboard:view") {
        let Json(dashboard) =
            dashboard_controller::overview(State(state.clone()), Extension(auth.clone())).await?;
        dashboard.data.map(|data| data.stats)
    } else {
        None
    };
    Ok(success(ControlOverview {
        features,
        site,
        mailbox_policy,
        mta,
        seo_push,
        sync_targets,
        stats,
        runtime: ControlRuntimeInfo {
            public_url: state.config.public_url.clone(),
            inbound_bind: state.config.inbound_smtp.bind.clone(),
            inbound_port: state.config.inbound_smtp.port,
            outbound_smtp_configured: state.config.smtp.is_some(),
            mta_runtime_file_configured: state.config.mta_runtime_file.is_some(),
            cache_entries: state.cache.len(),
        },
        endpoints: ENDPOINTS.to_vec(),
    }))
}

pub async fn get_features(
    State(state): State<AppState>,
) -> AppResult<Json<ApiResponse<SiteFeatures>>> {
    Ok(success(features::effective(&state).await?))
}

pub async fn update_features(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<SiteFeaturesUpdate>,
) -> AppResult<Json<ApiResponse<SiteFeatures>>> {
    Ok(success(apply_features_update(&state, payload).await?))
}

/// Shared implementation for `PATCH/PUT /api/admin/control/features`.
pub async fn apply_features_update(
    state: &AppState,
    payload: SiteFeaturesUpdate,
) -> AppResult<SiteFeatures> {
    let existing = features::effective(state).await?;
    let updated = features::merge_update(&existing, payload)?;
    features::save(&state.db, &updated).await?;
    state.cache.invalidate("features");
    state.cache.set(
        "features".to_string(),
        updated.clone(),
        std::time::Duration::from_secs(5),
    );
    Ok(updated)
}

/// Public, non-sensitive feature flags used by the front-end and external clients.
pub async fn capabilities(
    State(state): State<AppState>,
) -> AppResult<Json<ApiResponse<SiteFeatures>>> {
    Ok(success(features::effective(&state).await?))
}

pub async fn update_site(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<settings_controller::SiteSettings>,
) -> AppResult<Json<ApiResponse<settings_controller::SiteSettings>>> {
    Ok(success(
        settings_controller::apply_update(&state, payload, &auth).await?,
    ))
}

pub async fn update_mailbox_policy(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<mailbox_service::MailboxPolicyView>,
) -> AppResult<Json<ApiResponse<mailbox_service::MailboxPolicyView>>> {
    Ok(success(
        mailbox_controller::apply_policy_update(&state, payload).await?,
    ))
}

pub async fn update_mail_gateway(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthUser>,
    Json(payload): Json<InboundSettingsUpdate>,
) -> AppResult<Json<ApiResponse<InboundSettingsView>>> {
    Ok(success(
        mailbox_controller::apply_inbound_update(&state, payload).await?,
    ))
}

pub async fn update_seo_push(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(payload): Json<seo_push_controller::SeoPushUpdatePayload>,
) -> AppResult<Json<ApiResponse<seo_push_controller::SeoPushConfigView>>> {
    seo_push_controller::update(State(state), Extension(auth), Json(payload)).await
}

pub async fn update_sync_target(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(payload): Json<sync_controller::TargetPayload>,
) -> AppResult<Json<ApiResponse<sync_controller::SyncTargetView>>> {
    sync_controller::update_target(State(state), Extension(auth), Path(id), Json(payload)).await
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ControlActionRequest {
    pub limit: Option<usize>,
    pub stale_hours: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ControlActionResult {
    pub action: String,
    pub message: String,
    pub data: Value,
}

fn action_data<T: Serialize>(value: T) -> AppResult<Value> {
    serde_json::to_value(value)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("控制动作结果序列化失败: {error}")))
}

pub async fn perform_action(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(action): Path<String>,
    Json(payload): Json<ControlActionRequest>,
) -> AppResult<Json<ApiResponse<ControlActionResult>>> {
    let normalized = action.trim().to_ascii_lowercase();
    let (message, data) = match normalized.as_str() {
        "cache.clear" => {
            state.cache.clear();
            (
                "已清空当前 API 进程的内存缓存".to_string(),
                json!({"cleared": true}),
            )
        }
        "articles.publish_due" => {
            let published = article_controller::publish_due_articles(&state).await?;
            (
                format!("已立即检查定时文章，发布 {published} 篇"),
                json!({"published": published}),
            )
        }
        "jobs.run_once" => {
            let (jobs_processed, emails_retried) = jobs::run_worker_tick(&state).await?;
            (
                "已执行一轮持久化任务队列".to_string(),
                json!({"jobs_processed": jobs_processed, "emails_retried": emails_retried}),
            )
        }
        "emails.retry_due" => {
            let limit = payload.limit.unwrap_or(20).clamp(1, 100);
            let attempted = mail::retry_due_emails(&state, limit).await?;
            let user_attempted = outbound_mail::retry_due_sent(&state, limit).await?;
            (
                format!(
                    "本轮邮件重试：系统发件箱 {attempted} 封、用户发件 {user_attempted} 封（上限 {limit}）"
                ),
                json!({"attempted": attempted, "user_attempted": user_attempted, "limit": limit}),
            )
        }
        "media.cleanup_orphans" => {
            let Json(response) =
                media_controller::cleanup(State(state.clone()), Extension(auth.clone())).await?;
            let result = response
                .data
                .ok_or_else(|| AppError::Internal(anyhow::anyhow!("媒体清理响应为空")))?;
            let data = action_data(result)?;
            ("已清理未被引用的媒体文件".to_string(), data)
        }
        "mailboxes.assign_missing" => {
            let policy = mailbox_service::resolve_policy(&state.db, &state.config.mailbox).await?;
            let users = user::Entity::find()
                .order_by_asc(user::Column::Id)
                .all(&state.db)
                .await?;
            let mut assigned = Vec::new();
            let mut skipped = 0_usize;
            for account in users {
                if mailbox_service::find_for_user(&state.db, account.id)
                    .await?
                    .is_some()
                {
                    skipped += 1;
                    continue;
                }
                match mailbox_service::provision_for_user(
                    &state.db,
                    account.id,
                    &account.username,
                    account.nickname.as_deref(),
                    &policy.domain,
                )
                .await
                {
                    Ok(mailbox) => assigned.push(json!({
                        "user_id": account.id,
                        "username": account.username,
                        "address": mailbox.address,
                    })),
                    Err(error) => {
                        skipped += 1;
                        tracing::warn!(error = ?error, user_id = account.id, "failed to assign mailbox in control action");
                    }
                }
            }
            (
                format!(
                    "已为 {} 个未分配邮箱的用户补发邮箱，跳过 {skipped} 个",
                    assigned.len()
                ),
                json!({"assigned": assigned.len(), "skipped": skipped, "domain": policy.domain, "items": assigned}),
            )
        }
        "mta.resync" => {
            state.notify_inbound_changed();
            (
                "已通知收信监督任务重新读取数据库配置并同步 Postfix".to_string(),
                json!({"notified": true}),
            )
        }
        "backup.offsite.run" => {
            let result = offsite_backup::run_backup(&state).await?;
            let data = action_data(result)?;
            ("异地备份已立即执行".to_string(), data)
        }
        "seo.index_check_batch" => {
            let stale_hours = payload
                .stale_hours
                .unwrap_or(state.config.index_check_interval_hours as i64)
                .clamp(0, 8760);
            let limit = payload
                .limit
                .unwrap_or(state.config.index_check_batch_size as usize)
                .clamp(1, 100);
            let checked = index_check::batch_check_published(&state, stale_hours, limit).await?;
            (
                format!("已复检 {checked} 篇已发布文章的收录状态"),
                json!({"checked": checked, "stale_hours": stale_hours, "limit": limit}),
            )
        }
        _ => {
            return Err(AppError::BadRequest(format!(
                "未知控制动作 {action}；支持 cache.clear、articles.publish_due、jobs.run_once、emails.retry_due、media.cleanup_orphans、mailboxes.assign_missing、mta.resync、backup.offsite.run、seo.index_check_batch"
            )));
        }
    };
    Ok(success(ControlActionResult {
        action: normalized,
        message,
        data,
    }))
}
