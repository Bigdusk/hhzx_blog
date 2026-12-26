use std::time::{Duration, Instant};

use axum::{
    Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderName, HeaderValue, Method, Request, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowOrigin, CorsLayer},
    services::ServeDir,
    set_header::SetResponseHeaderLayer,
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

use crate::{auth, config::Config, controller::*, error::AppError, state::AppState};

fn permission_layer(
    router: Router<AppState>,
    state: AppState,
    permission: Option<&'static str>,
) -> Router<AppState> {
    router.route_layer(middleware::from_fn_with_state(
        state,
        move |State(state): State<AppState>, request: Request<axum::body::Body>, next: Next| async move {
            auth::authenticate(state, request, next, permission).await
        },
    ))
}

fn cors_layer(config: &Config) -> CorsLayer {
    let origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
            HeaderName::from_static("x-comment-token"),
        ])
        .max_age(Duration::from_secs(3600))
}

async fn observe_metrics(
    State(state): State<AppState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let started = Instant::now();
    state.metrics.begin();
    let response = next.run(request).await;
    state.metrics.finish(
        response.status().as_u16(),
        started.elapsed().as_micros().min(u64::MAX as u128) as u64,
    );
    response
}

/// While maintenance mode is active, block anonymous site APIs except the minimal endpoints needed
/// for login, setup, settings/capability discovery, verification and subscription consent actions.
async fn public_api_feature_gate(
    State(state): State<AppState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let always_allowed = matches!(
        path,
        "/health"
            | "/setup/status"
            | "/setup/install"
            | "/auth/login"
            | "/auth/verify-email"
            | "/auth/forgot-password"
            | "/auth/reset-password"
            | "/settings"
            | "/capabilities"
            | "/mailboxes/policy"
            | "/subscriptions/confirm"
            | "/subscriptions/unsubscribe"
            | "/subscriptions/unsubscribe-request"
    );
    if !always_allowed
        && let Ok(features) = crate::services::features::effective(&state).await
        && features.maintenance_mode
    {
        return AppError::ServiceUnavailable(features.maintenance_message).into_response();
    }
    next.run(request).await
}

/// Server-rendered public pages return a real 503 maintenance page; metrics stay observable.
async fn public_page_feature_gate(
    State(state): State<AppState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if request.uri().path() == "/metrics" {
        return next.run(request).await;
    }
    if let Ok(features) = crate::services::features::effective(&state).await
        && features.maintenance_mode
    {
        let message = crate::services::mail::html_escape(&features.maintenance_message);
        let html = format!(
            "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><meta name=\"robots\" content=\"noindex,nofollow\"><title>站点维护中</title></head><body style=\"font-family:system-ui,sans-serif;display:grid;place-items:center;min-height:90vh;margin:0;background:#f5f2e9;color:#1d231f\"><main style=\"max-width:34rem;padding:2rem;text-align:center\"><h1>站点维护中</h1><p>{message}</p></main></body></html>"
        );
        return (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            html,
        )
            .into_response();
    }
    next.run(request).await
}

/// Build the complete application router. Useful for both `main` and integration tests.
pub fn build_router(state: AppState) -> Router {
    let config = state.config.clone();
    let upload_dir = config.upload_dir.clone();

    let public = Router::new()
        .route("/", get(index_controller::index))
        .route("/health", get(index_controller::health))
        .route("/setup/status", get(auth_controller::setup_status))
        .route("/setup/install", post(auth_controller::setup_install))
        .route("/auth/login", post(auth_controller::login))
        .route("/auth/register", post(auth_controller::register))
        .route("/auth/verify-email", post(auth_controller::verify_email))
        .route(
            "/auth/forgot-password",
            post(auth_controller::forgot_password),
        )
        .route(
            "/auth/reset-password",
            post(auth_controller::reset_password),
        )
        .route("/captcha", get(comment_controller::captcha))
        .route("/articles", get(article_controller::list_public))
        .route("/articles/{id}", get(article_controller::get_public))
        .route(
            "/articles/{id}/like",
            post(article_controller::like).delete(article_controller::unlike),
        )
        .route(
            "/articles/{id}/related",
            get(article_controller::list_related),
        )
        .route(
            "/articles/{id}/comments",
            get(comment_controller::list_by_article).post(comment_controller::create),
        )
        .route(
            "/comments/{id}",
            put(comment_controller::edit).delete(comment_controller::withdraw),
        )
        .route("/preview/{token}", get(article_controller::get_preview))
        .route("/archives", get(article_controller::archives))
        .route("/authors/{id}", get(author_controller::profile))
        .route("/subscriptions", post(subscription_controller::subscribe))
        .route(
            "/subscriptions/confirm",
            post(subscription_controller::confirm),
        )
        .route(
            "/subscriptions/unsubscribe",
            post(subscription_controller::unsubscribe),
        )
        .route(
            "/subscriptions/unsubscribe-request",
            post(subscription_controller::request_unsubscribe),
        )
        .route(
            "/prerender/article/{slug}",
            get(seo_controller::prerender_alias),
        )
        .route("/categories", get(category_controller::list))
        .route("/tags", get(tag_controller::list))
        .route("/timeline", get(timeline_controller::list))
        .route("/mailboxes/policy", get(mailbox_controller::policy))
        .route("/capabilities", get(control_controller::capabilities))
        .route("/settings", get(settings_controller::get));
    let public = public.route_layer(middleware::from_fn_with_state(
        state.clone(),
        public_api_feature_gate,
    ));

    let auth_only = permission_layer(
        Router::new()
            .route("/auth/me", get(auth_controller::me))
            .route("/auth/profile", put(auth_controller::update_profile))
            .route("/auth/password", put(auth_controller::change_password))
            .route("/mailboxes/me", get(mailbox_controller::my_mailbox))
            .route("/inbox/messages", get(inbox_controller::list_mine))
            .route(
                "/inbox/messages/read-all",
                post(inbox_controller::read_all_mine),
            )
            .route(
                "/inbox/messages/{id}",
                get(inbox_controller::get_mine).delete(inbox_controller::delete_mine),
            )
            .route(
                "/inbox/messages/{id}/attachments/{attachment_id}",
                get(inbox_controller::download_mine_attachment),
            )
            .route("/inbox/send", post(inbox_controller::send_mail))
            .route("/inbox/diagnostics", post(inbox_controller::diagnose))
            .route("/inbox/sent", get(inbox_controller::list_sent))
            .route(
                "/inbox/sent/{id}",
                get(inbox_controller::get_sent).delete(inbox_controller::delete_sent),
            )
            .route("/inbox/sent/{id}/retry", post(inbox_controller::retry_sent))
            .route(
                "/inbox/sent/{id}/attachments/{attachment_id}",
                get(inbox_controller::download_sent_attachment),
            )
            .route(
                "/auth/verify-email/resend",
                post(auth_controller::resend_verification),
            )
            .route("/notifications", get(notification_controller::list))
            .route(
                "/notifications/read-all",
                post(notification_controller::mark_all_read),
            )
            .route(
                "/notifications/{id}/read",
                post(notification_controller::mark_read),
            ),
        state.clone(),
        None,
    );

    let article_write = permission_layer(
        Router::new()
            .route(
                "/admin/articles",
                get(article_controller::list_admin).post(article_controller::create),
            )
            .route("/admin/articles/trash", get(article_controller::list_trash))
            .route(
                "/admin/articles/{id}",
                get(article_controller::get_admin)
                    .put(article_controller::update)
                    .delete(article_controller::delete),
            )
            .route(
                "/admin/articles/{id}/restore",
                post(article_controller::restore_from_trash),
            )
            .route(
                "/admin/articles/{id}/purge",
                delete(article_controller::purge),
            )
            .route(
                "/admin/articles/{id}/revisions",
                get(article_controller::list_revisions),
            )
            .route(
                "/admin/articles/{id}/revisions/{revision_id}",
                get(article_controller::get_revision),
            )
            .route(
                "/admin/articles/{id}/revisions/{revision_id}/restore",
                post(article_controller::restore_revision),
            ),
        state.clone(),
        Some("article:write"),
    );

    let dashboard_view = permission_layer(
        Router::new().route("/admin/dashboard", get(dashboard_controller::overview)),
        state.clone(),
        Some("dashboard:view"),
    );

    let file_upload = permission_layer(
        Router::new()
            .route("/files", post(file_controller::upload))
            .route("/admin/media", get(media_controller::list))
            .route("/admin/media/{id}", delete(media_controller::remove)),
        state.clone(),
        Some("file:upload"),
    );

    let media_admin = permission_layer(
        Router::new()
            .route("/admin/media/orphans", get(media_controller::orphans))
            .route("/admin/media/cleanup", post(media_controller::cleanup)),
        state.clone(),
        Some("media:manage"),
    );

    let category_admin = permission_layer(
        Router::new()
            .route("/admin/categories", post(category_controller::create))
            .route(
                "/admin/categories/{id}",
                put(category_controller::update).delete(category_controller::delete),
            ),
        state.clone(),
        Some("category:manage"),
    );

    let tag_admin = permission_layer(
        Router::new()
            .route("/admin/tags", post(tag_controller::create))
            .route(
                "/admin/tags/{id}",
                put(tag_controller::update).delete(tag_controller::delete),
            ),
        state.clone(),
        Some("tag:manage"),
    );

    let comment_admin = permission_layer(
        Router::new()
            .route("/admin/comments", get(comment_controller::list_admin))
            .route("/admin/comments/{id}", delete(comment_controller::delete))
            .route(
                "/admin/comments/{id}/approve",
                post(comment_controller::approve),
            )
            .route(
                "/admin/comments/{id}/reject",
                post(comment_controller::reject),
            ),
        state.clone(),
        Some("comment:manage"),
    );

    let user_admin = permission_layer(
        Router::new()
            .route("/admin/users", get(user_controller::list))
            .route(
                "/admin/users/{id}",
                put(user_controller::update).delete(user_controller::delete),
            ),
        state.clone(),
        Some("user:manage"),
    );

    let rbac_admin = permission_layer(
        Router::new()
            .route("/admin/permissions", get(rbac_controller::list_permissions))
            .route(
                "/admin/roles",
                get(rbac_controller::list_roles).post(rbac_controller::create_role),
            )
            .route(
                "/admin/roles/{id}",
                put(rbac_controller::update_role).delete(rbac_controller::delete_role),
            ),
        state.clone(),
        Some("role:manage"),
    );

    let mailbox_admin = permission_layer(
        Router::new()
            .route(
                "/admin/mailboxes",
                get(mailbox_controller::list).post(mailbox_controller::create),
            )
            .route(
                "/admin/mailboxes/config",
                get(mailbox_controller::config).put(mailbox_controller::update_config),
            )
            .route(
                "/admin/mailboxes/inbound-config",
                get(mailbox_controller::inbound_config)
                    .put(mailbox_controller::update_inbound_config),
            )
            .route(
                "/admin/mailboxes/delivery-config",
                get(mailbox_controller::delivery_config)
                    .put(mailbox_controller::update_delivery_config),
            )
            .route("/admin/mailboxes/stats", get(mailbox_controller::stats))
            .route(
                "/admin/mailboxes/user-options",
                get(mailbox_controller::user_options),
            )
            .route(
                "/admin/mailboxes/{id}/messages",
                get(inbox_controller::list_admin),
            )
            .route(
                "/admin/mailboxes/{id}/messages/read-all",
                post(inbox_controller::read_all_admin),
            )
            .route(
                "/admin/mailboxes/{id}/messages/{message_id}",
                get(inbox_controller::get_admin).delete(inbox_controller::delete_admin),
            )
            .route(
                "/admin/mailboxes/{id}/messages/{message_id}/attachments/{attachment_id}",
                get(inbox_controller::download_admin_attachment),
            )
            .route(
                "/admin/mailboxes/{id}",
                get(mailbox_controller::get_one)
                    .put(mailbox_controller::update)
                    .delete(mailbox_controller::remove),
            ),
        state.clone(),
        Some("mailbox:manage"),
    );

    let control_admin = permission_layer(
        Router::new()
            .route("/admin/control/overview", get(control_controller::overview))
            .route(
                "/admin/control/features",
                get(control_controller::get_features)
                    .put(control_controller::update_features)
                    .patch(control_controller::update_features),
            )
            .route("/admin/control/site", put(control_controller::update_site))
            .route(
                "/admin/control/mailbox-policy",
                put(control_controller::update_mailbox_policy),
            )
            .route(
                "/admin/control/mail-gateway",
                put(control_controller::update_mail_gateway),
            )
            .route(
                "/admin/control/seo-push",
                put(control_controller::update_seo_push),
            )
            .route(
                "/admin/control/sync-targets/{id}",
                put(control_controller::update_sync_target),
            )
            .route(
                "/admin/control/actions/{action}",
                post(control_controller::perform_action),
            ),
        state.clone(),
        Some("control:manage"),
    );

    let timeline_admin = permission_layer(
        Router::new()
            .route("/admin/timeline", post(timeline_controller::create))
            .route(
                "/admin/timeline/{id}",
                put(timeline_controller::update).delete(timeline_controller::delete),
            ),
        state.clone(),
        Some("timeline:manage"),
    );

    let settings_admin = permission_layer(
        Router::new()
            .route(
                "/admin/settings",
                get(settings_controller::get).put(settings_controller::update),
            )
            .route("/admin/backup/export", get(backup_controller::export))
            .route("/admin/backup/import", post(backup_controller::import))
            .route("/admin/backup/offsite", post(backup_controller::offsite))
            .route(
                "/admin/subscribers",
                get(subscription_controller::admin_list),
            )
            .route(
                "/admin/seo/push-config",
                get(seo_push_controller::config).put(seo_push_controller::update),
            )
            .route("/admin/seo/push-logs", get(seo_push_controller::logs))
            .route(
                "/admin/seo/push/{id}",
                post(seo_push_controller::push_article),
            )
            .route("/admin/seo/article-index", get(seo_index_controller::list))
            .route(
                "/admin/seo/index-check/{id}",
                post(seo_index_controller::check),
            )
            .route(
                "/admin/seo/index-check-batch",
                post(seo_index_controller::check_batch),
            )
            .route(
                "/admin/sync/targets",
                get(sync_controller::list_targets).post(sync_controller::create_target),
            )
            .route(
                "/admin/sync/targets/{id}",
                put(sync_controller::update_target).delete(sync_controller::delete_target),
            )
            .route(
                "/admin/sync/targets/{id}/test",
                post(sync_controller::test_target_config),
            )
            .route("/admin/sync/logs", get(sync_controller::list_logs))
            .route(
                "/admin/sync/logs/{id}/retry",
                post(sync_controller::retry_log),
            )
            .route(
                "/admin/sync/articles/{id}",
                post(sync_controller::manual_sync),
            ),
        state.clone(),
        Some("settings:manage"),
    );

    let audit_admin = permission_layer(
        Router::new().route("/admin/audit-logs", get(audit_controller::list)),
        state.clone(),
        Some("audit:view"),
    );

    // Outbox rows contain the original transactional e-mail bodies (including one-time links) so
    // retries can resend them. Only wildcard super-administrators may inspect or retry that queue.
    let super_admin = permission_layer(
        Router::new()
            .route("/admin/emails", get(audit_controller::email_outbox_list))
            .route(
                "/admin/emails/{id}/retry",
                post(audit_controller::retry_email),
            ),
        state.clone(),
        Some("*"),
    );

    let api = public
        .merge(auth_only)
        .merge(article_write)
        .merge(dashboard_view)
        .merge(file_upload)
        .merge(media_admin)
        .merge(category_admin)
        .merge(tag_admin)
        .merge(comment_admin)
        .merge(user_admin)
        .merge(rbac_admin)
        .merge(mailbox_admin)
        .merge(control_admin)
        .merge(timeline_admin)
        .merge(settings_admin)
        .merge(audit_admin)
        .merge(super_admin)
        .with_state(state.clone());

    let site_pages = Router::new()
        .route("/", get(seo_controller::public_home))
        .route("/article/{slug}", get(seo_controller::public_article))
        .route("/category/{id}", get(seo_controller::public_category))
        .route("/tag/{id}", get(seo_controller::public_tag))
        .route("/author/{id}", get(seo_controller::public_author))
        .route("/archive", get(seo_controller::public_archive))
        .route("/timeline", get(seo_controller::public_timeline))
        .route(
            "/share/article/{slug}",
            get(seo_controller::prerender_article),
        )
        .route("/share/home", get(seo_controller::prerender_home))
        .route(
            "/share/category/{id}",
            get(seo_controller::prerender_category),
        )
        .route("/share/tag/{id}", get(seo_controller::prerender_tag))
        .route("/share/author/{id}", get(seo_controller::prerender_author))
        .route("/share/archive", get(seo_controller::prerender_archive))
        .route("/share/timeline", get(seo_controller::prerender_timeline))
        .route("/sitemap.xml", get(seo_controller::sitemap))
        .route("/rss.xml", get(seo_controller::rss))
        .route("/robots.txt", get(seo_controller::robots))
        .route("/indexnow-key.txt", get(seo_controller::indexnow_key))
        .route(
            "/metrics",
            get(crate::services::metrics::prometheus_metrics),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            public_page_feature_gate,
        ))
        .with_state(state.clone());

    let uploads = Router::new().nest_service(
        "/uploads",
        ServeDir::new(upload_dir).append_index_html_on_directories(false),
    );

    Router::new()
        .nest("/api", api)
        .merge(site_pages)
        .merge(uploads)
        .layer(
            tower::ServiceBuilder::new()
                .layer(TraceLayer::new_for_http())
                .layer(middleware::from_fn_with_state(
                    state.clone(),
                    observe_metrics,
                ))
                .layer(CompressionLayer::new())
                .layer(TimeoutLayer::with_status_code(
                    axum::http::StatusCode::REQUEST_TIMEOUT,
                    Duration::from_secs(60),
                ))
                .layer(cors_layer(&config))
                .layer(DefaultBodyLimit::max(
                    config.max_upload_bytes.max(20 * 1024 * 1024),
                ))
                .layer(SetResponseHeaderLayer::overriding(
                    HeaderName::from_static("x-content-type-options"),
                    HeaderValue::from_static("nosniff"),
                ))
                .layer(SetResponseHeaderLayer::overriding(
                    HeaderName::from_static("x-frame-options"),
                    HeaderValue::from_static("DENY"),
                ))
                .layer(SetResponseHeaderLayer::overriding(
                    HeaderName::from_static("referrer-policy"),
                    HeaderValue::from_static("strict-origin-when-cross-origin"),
                )),
        )
}
