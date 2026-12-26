use std::{
    io::Cursor,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Query, State},
    http::{Method, Request, StatusCode},
    response::{IntoResponse, Response as AxumResponse},
    routing::{get, post, put},
};
use hhzx_blog_api::{
    config::{Config, InboundSmtpConfig, MailboxConfig, SeoPushConfig, SmtpConfig},
    database,
    entity::{
        article, email_outbox, notification_jobs, seo_push_logs, subscribers, user, user_roles,
    },
    router::build_router,
    services::{jobs, mail, offsite_backup, search},
    state::AppState,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait,
    IntoActiveModel, PaginatorTrait, QueryFilter, QueryOrder, Set,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
use tower::ServiceExt;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TestApp {
    router: Router,
    db: DatabaseConnection,
    state: AppState,
    upload_dir: PathBuf,
}

impl Drop for TestApp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.upload_dir);
    }
}

async fn setup() -> TestApp {
    setup_with_options(true, false).await
}

async fn setup_with_options(seed: bool, captcha: bool) -> TestApp {
    setup_with_seo_options(seed, captcha, None).await
}

async fn setup_with_seo_options(
    seed: bool,
    captcha: bool,
    seo_push: Option<SeoPushConfig>,
) -> TestApp {
    setup_with_full_options(seed, captcha, seo_push, None).await
}

async fn setup_with_full_options(
    seed: bool,
    captcha: bool,
    seo_push: Option<SeoPushConfig>,
    smtp: Option<SmtpConfig>,
) -> TestApp {
    setup_with_config(seed, captcha, seo_push, smtp, |_| {}).await
}

async fn setup_with_config(
    seed: bool,
    captcha: bool,
    seo_push: Option<SeoPushConfig>,
    smtp: Option<SmtpConfig>,
    customize: impl FnOnce(&mut Config),
) -> TestApp {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = std::env::temp_dir().join(format!(
        "hhzx_blog_api_test_{}_{}_{}",
        std::process::id(),
        stamp,
        id
    ));
    std::fs::create_dir_all(&base).unwrap();
    let db_path = base.join("test.db");
    let db_url = format!(
        "sqlite://{}?mode=rwc",
        db_path.to_string_lossy().replace('\\', "/")
    );
    let upload_dir = base.join("uploads");
    std::fs::create_dir_all(&upload_dir).unwrap();

    let db = database::connect(&db_url).await.unwrap();
    database::bootstrap(&db, &db_url).await.unwrap();
    if seed {
        database::seed_demo(&db).await.unwrap();
    }
    let mut config = Config {
        host: "127.0.0.1".to_string(),
        port: 0,
        database_url: db_url,
        jwt_secret: "integration-test-secret-with-more-than-32-characters".to_string(),
        jwt_ttl_hours: 2,
        allowed_origins: vec!["http://localhost:5173".to_string()],
        upload_dir: upload_dir.clone(),
        max_upload_bytes: 1024 * 1024,
        tls_cert_path: None,
        tls_key_path: None,
        trust_proxy: false,
        public_url: "https://blog.test".to_string(),
        smtp,
        comment_captcha_required: captcha,
        seo_push: seo_push.unwrap_or_else(|| SeoPushConfig::disabled("https://blog.test")),
        spa_index_file: None,
        index_check_interval_hours: 24,
        index_check_batch_size: 20,
        metrics_token: None,
        backup_remote_url: None,
        backup_remote_token: None,
        backup_interval_hours: 24,
        media_public_url: None,
        mailbox: MailboxConfig {
            domain: "hhzx.local".to_string(),
            auto_assign: true,
        },
        inbound_smtp: InboundSmtpConfig {
            enabled: false,
            bind: "127.0.0.1".to_string(),
            port: 0,
            hostname: "mail.test".to_string(),
            max_message_bytes: 2 * 1024 * 1024,
            max_recipients: 25,
            timeout_secs: 10,
        },
        mail_direct_delivery: false,
        mail_direct_smtp_port: 25,
        mail_direct_mx_override: None,
        mail_hostname: "mail.test".to_string(),
        mail_default_from: "Hhzx Blog <no-reply@hhzx.local>".to_string(),
        mail_public_ip: None,
        mta_runtime_file: None,
        setup_token: None,
    };
    customize(&mut config);
    let state = AppState::new(db.clone(), config);
    let router = build_router(state.clone());
    TestApp {
        router,
        db,
        state,
        upload_dir,
    }
}

async fn call(
    app: &TestApp,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = app.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }));
    (status, value)
}

async fn login(app: &TestApp, username: &str, password: &str) -> String {
    let (status, body) = call(
        app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": username, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login failed: {body}");
    body["data"]["token"].as_str().unwrap().to_string()
}

async fn upload_as(
    app: &TestApp,
    token: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> (StatusCode, Value) {
    let boundary = "----hhzxblogtestboundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/files")
        .header("authorization", format!("Bearer {token}"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }));
    (status, value)
}

#[tokio::test]
async fn public_endpoints_and_auth_protection_work() {
    let app = setup().await;

    let (status, health) = call(&app, Method::GET, "/api/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(health["data"]["status"], "ok");

    let (status, articles) =
        call(&app, Method::GET, "/api/articles?page=1&size=2", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(articles["data"]["total"], 3);
    assert_eq!(articles["data"]["items"].as_array().unwrap().len(), 2);
    assert!(articles["data"]["items"][0].get("markdown").is_none());

    let (status, _) = call(&app, Method::GET, "/api/admin/dashboard", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/dashboard",
        Some("not-a-jwt"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, bad_login) = call(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "hhzx", "password": "wrong-password-123" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(bad_login["code"], 401);

    let admin_token = login(&app, "hhzx", "Admin@123456").await;
    let (status, me) = call(&app, Method::GET, "/api/auth/me", Some(&admin_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["data"]["user"]["username"], "hhzx");
    assert!(me["data"]["user"].get("password").is_none());
    assert!(
        me["data"]["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value == "*")
    );

    let user_token = login(&app, "user1", "User@123456").await;
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/users",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, own_articles) = call(
        &app,
        Method::GET,
        "/api/admin/articles",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(own_articles["data"]["total"], 0);

    let (status, _anon_comments) = call(&app, Method::GET, "/api/admin/comments", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&user_token),
        Some(json!({ "title": "", "category_id": 1, "markdown": "", "tags": [], "status": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn article_crud_tags_search_and_ownership_work() {
    let app = setup().await;
    let admin_token = login(&app, "hhzx", "Admin@123456").await;
    let user_token = login(&app, "user1", "User@123456").await;

    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();

    let payload = json!({
        "title": "集成测试文章",
        "category_id": category_id,
        "markdown": "# 集成测试\n\n这是一篇带有 **Rust** 与唯一关键字的测试文章。",
        "cover": null,
        "tags": ["Rust", "测试标签", "rust"],
        "status": 1
    });
    let (status, created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin_token),
        Some(payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create article failed: {created}");
    let article_id = created["data"]["id"].as_i64().unwrap();
    assert_eq!(created["data"]["status"], 1);
    let created_tags = created["data"]["tags"].as_array().unwrap();
    assert_eq!(
        created_tags.len(),
        2,
        "duplicate tags must be normalized case-insensitively"
    );
    assert_eq!(
        created["data"]["summary"],
        "集成测试 这是一篇带有 Rust 与唯一关键字的测试文章。"
    );

    let (status, detail) = call(
        &app,
        Method::GET,
        &format!("/api/articles/{article_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["data"]["views"], 1);
    assert!(
        detail["data"]["markdown"]
            .as_str()
            .unwrap()
            .contains("集成测试")
    );
    let (_, detail_again) = call(
        &app,
        Method::GET,
        &format!("/api/articles/{article_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(detail_again["data"]["views"], 2);

    let (status, search) = call(
        &app,
        Method::GET,
        "/api/articles?keyword=%E5%94%AF%E4%B8%80%E5%85%B3%E9%94%AE%E5%AD%97",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(search["data"]["total"], 1);
    assert_eq!(search["data"]["items"][0]["id"], article_id);

    let new_tag_id = created_tags
        .iter()
        .find(|tag| tag["name"] == "测试标签")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (_, by_tag) = call(
        &app,
        Method::GET,
        &format!("/api/articles?tag_id={new_tag_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(by_tag["data"]["total"], 1);

    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/admin/articles/{article_id}"),
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/articles/{article_id}"),
        Some(&user_token),
        Some(json!({ "title": "越权修改", "category_id": category_id, "markdown": "x", "tags": [], "status": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, own) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&user_token),
        Some(json!({ "title": "普通用户的草稿", "category_id": category_id, "markdown": "草稿正文", "tags": ["Own"], "status": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let own_id = own["data"]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/articles/{own_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, own_list) = call(
        &app,
        Method::GET,
        "/api/admin/articles",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(own_list["data"]["total"], 1);
    let (_, admin_list) = call(
        &app,
        Method::GET,
        "/api/admin/articles",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(admin_list["data"]["total"], 6);

    let (status, updated) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin_token),
        Some(json!({ "title": "更新后的标题", "category_id": category_id, "markdown": "更新后的正文", "tags": ["Vue"], "status": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "update failed: {updated}");
    assert_eq!(updated["data"]["title"], "更新后的标题");
    assert_eq!(updated["data"]["tags"][0]["name"], "Vue");
    assert_eq!(updated["data"]["tags"].as_array().unwrap().len(), 1);

    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/articles/{article_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn comments_likes_and_safe_uploads_work() {
    let app = setup().await;
    let admin_token = login(&app, "hhzx", "Admin@123456").await;

    let (_, liked) = call(&app, Method::POST, "/api/articles/1/like", None, None).await;
    let initial_likes = liked["data"]["likes"].as_i64().unwrap();
    assert!(initial_likes >= 1);
    let (_, liked_again) = call(&app, Method::POST, "/api/articles/1/like", None, None).await;
    assert_eq!(
        liked_again["data"]["likes"].as_i64().unwrap(),
        initial_likes,
        "the same visitor must not inflate likes"
    );
    assert_eq!(liked_again["data"]["liked"], true);
    let (_, unliked) = call(&app, Method::DELETE, "/api/articles/1/like", None, None).await;
    assert_eq!(
        unliked["data"]["likes"].as_i64().unwrap(),
        initial_likes - 1
    );
    assert_eq!(unliked["data"]["liked"], false);

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        None,
        Some(json!({ "qq": "abc", "content": "bad qq" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, root) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        None,
        Some(json!({ "qq": "123456", "content": "集成测试根评论", "web_url": "https://example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create comment failed: {root}");
    let root_id = root["data"]["id"].as_i64().unwrap();

    let (status, reply) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        Some(&admin_token),
        Some(json!({ "qq": "654321", "content": "管理员回复", "parent_id": root_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let reply_id = reply["data"]["id"].as_i64().unwrap();
    assert_eq!(reply["data"]["parent_id"], root_id);

    // Replying to a reply is flattened to the root so the UI stays a clean two-level thread.
    let (status, nested_reply) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        None,
        Some(json!({ "qq": "123456", "content": "回复的回复", "parent_id": reply_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(nested_reply["data"]["parent_id"], root_id);

    let (_, list) = call(&app, Method::GET, "/api/articles/1/comments", None, None).await;
    let thread = list["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == root_id)
        .unwrap();
    assert_eq!(thread["replies"].as_array().unwrap().len(), 2);

    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/comments/{root_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list_after) = call(&app, Method::GET, "/api/articles/1/comments", None, None).await;
    assert!(
        list_after["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["id"] != root_id)
    );

    // Upload authentication and MIME/magic checks.
    let mut png_cursor = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(8, 8)
        .write_to(&mut png_cursor, image::ImageFormat::Png)
        .unwrap();
    let png = png_cursor.into_inner();
    let (status, _) = upload_as(&app, "", "a.png", "image/png", &png).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, bad) = upload_as(
        &app,
        &admin_token,
        "evil.jpg",
        "image/jpeg",
        b"<html><script>alert(1)</script>",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "non-image upload must be rejected: {bad}"
    );
    let (status, upload) = upload_as(&app, &admin_token, "../../a.png", "image/png", &png).await;
    assert_eq!(status, StatusCode::OK, "valid upload failed: {upload}");
    let url = upload["data"]["url"].as_str().unwrap();
    assert!(url.starts_with("/uploads/") && url.ends_with(".png"));
    assert_eq!(upload["data"]["name"], "a.png");
    assert_eq!(upload["data"]["width"], 8);
    assert!(
        upload["data"]["thumbnail_url"]
            .as_str()
            .unwrap()
            .ends_with("-thumb.png")
    );
    let medium_url = upload["data"]["medium_url"].as_str().unwrap();
    assert!(medium_url.starts_with("/uploads/") && medium_url.ends_with("-medium.png"));
    let medium_name = medium_url.strip_prefix("/uploads/").unwrap();
    assert!(
        app.upload_dir.join(medium_name).exists(),
        "medium image variant must be written to disk"
    );
    assert!(upload["data"]["srcset"].as_str().unwrap().contains("960w"));

    let response = app
        .router
        .clone()
        .oneshot(Request::builder().uri(url).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let served = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert!(served.starts_with(b"\x89PNG\r\n\x1a\n"));

    let (status, media_list) = call(
        &app,
        Method::GET,
        "/api/admin/media",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(media_list["data"]["total"], 1);
    let media_id = media_list["data"]["items"][0]["id"].as_i64().unwrap();
    let (status, cleanup) = call(
        &app,
        Method::POST,
        "/api/admin/media/cleanup",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cleanup["data"]["deleted_count"], 1);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/media/{media_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let mut oversized = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    oversized.resize(1024 * 1024 + 10, 1);
    let (status, too_big) = upload_as(&app, &admin_token, "big.png", "image/png", &oversized).await;
    assert_eq!(
        status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "oversized upload response: {too_big}"
    );
}

#[tokio::test]
async fn rbac_settings_timeline_and_legacy_password_migration_work() {
    let app = setup().await;
    let admin_token = login(&app, "hhzx", "Admin@123456").await;

    let (_, permissions) = call(
        &app,
        Method::GET,
        "/api/admin/permissions",
        Some(&admin_token),
        None,
    )
    .await;
    let permission_list = permissions["data"].as_array().unwrap();
    let dashboard_id = permission_list
        .iter()
        .find(|item| item["code"] == "dashboard:view")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let write_id = permission_list
        .iter()
        .find(|item| item["code"] == "article:write")
        .unwrap()["id"]
        .as_i64()
        .unwrap();

    let (status, role) = call(
        &app,
        Method::POST,
        "/api/admin/roles",
        Some(&admin_token),
        Some(json!({ "name": "内容作者", "description": "测试自定义角色", "permission_ids": [dashboard_id, write_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create role failed: {role}");
    let role_id = role["data"]["id"].as_i64().unwrap();
    assert_eq!(role["data"]["is_system"], false);

    let (_, roles) = call(
        &app,
        Method::GET,
        "/api/admin/roles",
        Some(&admin_token),
        None,
    )
    .await;
    let role_list = roles["data"].as_array().unwrap();
    let admin_role = role_list
        .iter()
        .find(|item| item["name"] == "管理员")
        .unwrap();
    let user_role = role_list
        .iter()
        .find(|item| item["name"] == "用户")
        .unwrap();
    assert_eq!(admin_role["is_system"], true);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/roles/{}", admin_role["id"]),
        Some(&admin_token),
        Some(json!({ "name": "hacked", "permission_ids": [dashboard_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Register a new user, then assign the custom role.
    let (status, registered) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({ "username": "writer1", "email": "writer1@example.com", "password": "Writer@123456", "nickname": "写作者" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "register failed: {registered}");
    let writer_token = registered["data"]["token"].as_str().unwrap().to_string();
    let writer_id = registered["data"]["user"]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/roles",
        Some(&admin_token),
        Some(json!({ "name": "内容作者", "permission_ids": [dashboard_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, updated_user) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/users/{writer_id}"),
        Some(&admin_token),
        Some(json!({ "nickname": "写作者", "email": "writer1@example.com", "role_id": role_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "update user failed: {updated_user}");
    assert_eq!(updated_user["data"]["role_id"], role_id);
    // Existing JWT is still valid, but permissions are read from DB on every request.
    let (_, dashboard) = call(
        &app,
        Method::GET,
        "/api/admin/dashboard",
        Some(&writer_token),
        None,
    )
    .await;
    assert_eq!(dashboard["code"], 200);
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/users",
        Some(&writer_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/roles/{role_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Self role change and self deletion are rejected so the last admin cannot lock the site.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/users/1",
        Some(&admin_token),
        Some(
            json!({ "nickname": "Hhzx", "email": "admin@hhzx.local", "role_id": user_role["id"] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::DELETE,
        "/api/admin/users/1",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Settings are stored in k_v and immediately visible on the public endpoint.
    let (_, current_settings) = call(&app, Method::GET, "/api/settings", None, None).await;
    assert_eq!(current_settings["data"]["hero_title"], "Hello world");
    assert_eq!(
        current_settings["data"]["hero_badge"],
        "A PERSONAL BLOG · SINCE 2024"
    );
    assert_eq!(current_settings["data"]["footer_html"], "");
    let mut settings = current_settings["data"].clone();
    settings["site_name"] = json!("重构后的博客");
    settings["hero_badge"] = json!("MY NOTES · 2026");
    settings["hero_title"] = json!("认真记录，慢慢生长");
    settings["hero_quote"] = json!("第一行\n第二行");
    settings["hero_description"] = json!("首页专属的新描述");
    settings["hero_button_text"] = json!("进入文章");
    settings["hero_background_image"] = json!("/uploads/hero-bg.png");
    settings["hero_left_image"] = json!("/uploads/hero-left.png");
    settings["hero_right_image"] = json!("https://example.com/hero-right.png");
    settings["footer_text"] = json!("新的页脚文字");
    let footer_html = format!(
        "<div class=\"friend-links\"><a href=\"https://example.com\">友链</a></div>{}<script>window.__footerLoaded = true</script>",
        "<span>徽章</span>".repeat(40)
    );
    assert!(
        footer_html.len() > 255,
        "test footer HTML should exceed the old VARCHAR(255) limit"
    );
    settings["footer_html"] = json!(footer_html);
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&admin_token),
        Some(settings),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "save settings failed: {saved}");
    let (_, public_settings) = call(&app, Method::GET, "/api/settings", None, None).await;
    assert_eq!(public_settings["data"]["site_name"], "重构后的博客");
    assert_eq!(public_settings["data"]["hero_badge"], "MY NOTES · 2026");
    assert_eq!(public_settings["data"]["hero_title"], "认真记录，慢慢生长");
    assert_eq!(
        public_settings["data"]["hero_description"],
        "首页专属的新描述"
    );
    assert_eq!(public_settings["data"]["hero_button_text"], "进入文章");
    assert_eq!(
        public_settings["data"]["hero_background_image"],
        "/uploads/hero-bg.png"
    );
    assert_eq!(
        public_settings["data"]["hero_left_image"],
        "/uploads/hero-left.png"
    );
    assert_eq!(
        public_settings["data"]["hero_right_image"],
        "https://example.com/hero-right.png"
    );
    assert_eq!(public_settings["data"]["footer_html"], footer_html);
    assert_eq!(public_settings["data"]["footer_text"], "新的页脚文字");

    let mut invalid_settings = public_settings["data"].clone();
    invalid_settings["hero_background_image"] = json!("javascript:alert(1)");
    let (status, invalid) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&admin_token),
        Some(invalid_settings),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid["code"], 400);

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/timeline",
        Some(&admin_token),
        Some(json!({ "type": "invalid", "title": "bad", "time": "2026-01-01T00:00:00Z" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, timeline_item) = call(
        &app,
        Method::POST,
        "/api/admin/timeline",
        Some(&admin_token),
        Some(json!({ "type": "success", "title": "测试节点", "content": "完成", "time": "2026-01-01T00:00:00Z" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let timeline_id = timeline_item["data"]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/timeline/{timeline_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Category and tag management.
    let (status, category) = call(
        &app,
        Method::POST,
        "/api/admin/categories",
        Some(&admin_token),
        Some(json!({ "name": "测试分类", "icon": "🧪" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let category_id = category["data"]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/categories",
        Some(&admin_token),
        Some(json!({ "name": "测试分类" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/categories/{category_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, tag) = call(
        &app,
        Method::POST,
        "/api/admin/tags",
        Some(&admin_token),
        Some(json!({ "name": "集成标签" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let tag_id = tag["data"]["id"].as_i64().unwrap();
    let (status, renamed) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/tags/{tag_id}"),
        Some(&admin_token),
        Some(json!({ "name": "重命名标签" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(renamed["data"]["name"], "重命名标签");
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/tags/{tag_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Legacy plaintext passwords are transparently migrated on first successful login.
    let legacy = user::ActiveModel {
        id: Set(Default::default()),
        username: Set("legacy_user".to_string()),
        password: Set("123456".to_string()),
        email: Set(Some("legacy@example.com".to_string())),
        nickname: Set(Some("旧用户".to_string())),
        avatar: Set(None),
        create_time: Set(None),
        update_time: Set(None),
        email_verified: Set(true),
    }
    .insert(&app.db)
    .await
    .unwrap();
    user_roles::ActiveModel {
        id: Set(Default::default()),
        user_id: Set(legacy.id),
        role_id: Set(user_role["id"].as_i64().unwrap()),
    }
    .insert(&app.db)
    .await
    .unwrap();
    let _legacy_token = login(&app, "legacy_user", "123456").await;
    let stored = user::Entity::find()
        .filter(user::Column::Username.eq("legacy_user"))
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert!(
        stored.password.starts_with("$argon2"),
        "legacy password should be hashed after login"
    );
    let _ = login(&app, "legacy_user", "123456").await;
}

fn solve_captcha(question: &str) -> String {
    let clean = question.trim_end_matches("= ?").trim();
    let parts: Vec<&str> = clean.split_whitespace().collect();
    let left: i32 = parts[0].parse().unwrap();
    let right: i32 = parts[2].parse().unwrap();
    if parts[1] == "+" {
        (left + right).to_string()
    } else {
        (left - right).to_string()
    }
}

fn token_after(text: &str, key: &str, stop: &[char]) -> String {
    let marker = format!("{key}=");
    let start = text.find(&marker).expect("token marker missing") + marker.len();
    text[start..]
        .chars()
        .take_while(|character| !stop.contains(character))
        .collect()
}

async fn call_with_comment_token(
    app: &TestApp,
    method: Method,
    uri: &str,
    comment_token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = comment_token {
        builder = builder.header("x-comment-token", token);
    }
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = app.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
    (status, value)
}

#[tokio::test]
async fn first_install_setup_is_required_and_cannot_repeat() {
    let app = setup_with_options(false, false).await;
    let (status, status_body) = call(&app, Method::GET, "/api/setup/status", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(status_body["data"]["needs_setup"], true);

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({ "username": "early", "email": "early@example.com", "password": "Early@123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let setup_payload = json!({
        "site_name": "刚装好的博客",
        "site_description": "首次安装创建的站点",
        "admin_username": "owner",
        "admin_email": "owner@example.com",
        "admin_password": "Owner@123456",
        "admin_nickname": "站长"
    });
    let (status, installed) = call(
        &app,
        Method::POST,
        "/api/setup/install",
        None,
        Some(setup_payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "setup failed: {installed}");
    assert_eq!(installed["data"]["user"]["username"], "owner");
    assert_eq!(installed["data"]["mailbox"]["address"], "owner@hhzx.local");
    assert_eq!(installed["data"]["mailbox"]["source"], "auto");
    assert!(
        installed["data"]["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == "*")
    );

    let (_, after_status) = call(&app, Method::GET, "/api/setup/status", None, None).await;
    assert_eq!(after_status["data"]["needs_setup"], false);
    let (_, settings) = call(&app, Method::GET, "/api/settings", None, None).await;
    assert_eq!(settings["data"]["site_name"], "刚装好的博客");

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/setup/install",
        None,
        Some(setup_payload),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn slug_seo_scheduling_revisions_trash_preview_and_feeds_work() {
    let app = setup().await;
    let admin_token = login(&app, "hhzx", "Admin@123456").await;
    let (_status, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();

    let create_payload = json!({
        "title": "SEO 与 Slug 测试",
        "slug": "my-first-post",
        "category_id": category_id,
        "markdown": "## 二级标题\n\n这是用于测试 **SSR** 和 RSS 的正文。",
        "tags": ["Rust", "SEO"],
        "status": 1,
        "seo_title": "自定义 SEO 标题",
        "seo_description": "自定义 SEO 描述",
        "seo_keywords": "rust, seo, 博客",
        "og_image": "/uploads/og.png",
        "canonical_url": "https://example.com/canonical"
    });
    let (status, created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin_token),
        Some(create_payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create failed: {created}");
    let article_id = created["data"]["id"].as_i64().unwrap();
    assert_eq!(created["data"]["slug"], "my-first-post");
    assert_eq!(created["data"]["seo_title"], "自定义 SEO 标题");
    assert_eq!(
        created["data"]["canonical_url"],
        "https://example.com/canonical"
    );
    assert!(created["data"]["preview_token"].as_str().unwrap().len() >= 16);

    let (status, second) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin_token),
        Some(json!({
            "title": "同 Slug 的第二篇",
            "slug": "my-first-post",
            "category_id": category_id,
            "markdown": "第二篇正文",
            "tags": ["Rust"],
            "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["data"]["slug"], "my-first-post-2");

    let (status, by_slug) =
        call(&app, Method::GET, "/api/articles/my-first-post", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(by_slug["data"]["title"], "SEO 与 Slug 测试");
    assert!(by_slug["data"]["prev"].is_object() || by_slug["data"]["prev"].is_null());
    assert!(by_slug["data"].get("next").is_some());

    let (_, related) = call(
        &app,
        Method::GET,
        "/api/articles/my-first-post/related",
        None,
        None,
    )
    .await;
    assert!(
        related["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["slug"] == "my-first-post-2")
    );
    let (_, archives) = call(&app, Method::GET, "/api/archives", None, None).await;
    assert!(!archives["data"].as_array().unwrap().is_empty());
    let (status, author) = call(&app, Method::GET, "/api/authors/1", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(author["data"]["article_count"].as_u64().unwrap() >= 2);
    let (_, search) = call(&app, Method::GET, "/api/articles?keyword=SEO", None, None).await;
    assert!(search["data"]["total"].as_u64().unwrap() >= 1);
    let (_, hot) = call(&app, Method::GET, "/api/articles?sort=hot", None, None).await;
    assert!(!hot["data"]["items"].as_array().unwrap().is_empty());

    // Revision history is captured before update and can be restored.
    let (status, _updated) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin_token),
        Some(json!({
            "title": "更新后的标题",
            "slug": "my-first-post",
            "category_id": category_id,
            "markdown": "## 更新后的正文\n\n第二版内容。",
            "tags": ["Rust", "SEO"],
            "status": 1,
            "seo_title": "新 SEO 标题",
            "seo_description": "新描述"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, revisions) = call(
        &app,
        Method::GET,
        &format!("/api/admin/articles/{article_id}/revisions"),
        Some(&admin_token),
        None,
    )
    .await;
    let revision_list = revisions["data"].as_array().unwrap();
    assert_eq!(revision_list.len(), 1);
    assert_eq!(revision_list[0]["title"], "SEO 与 Slug 测试");
    let revision_id = revision_list[0]["id"].as_i64().unwrap();
    let (status, revision) = call(
        &app,
        Method::GET,
        &format!("/api/admin/articles/{article_id}/revisions/{revision_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        revision["data"]["markdown"]
            .as_str()
            .unwrap()
            .contains("二级标题")
    );
    let (status, restored) = call(
        &app,
        Method::POST,
        &format!("/api/admin/articles/{article_id}/revisions/{revision_id}/restore"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(restored["data"]["title"], "SEO 与 Slug 测试");

    // Scheduled article becomes public once publish_time is due.
    let future = (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339();
    let (status, scheduled) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin_token),
        Some(json!({
            "title": "定时发布测试",
            "slug": "scheduled-post",
            "category_id": category_id,
            "markdown": "定时发布正文",
            "tags": ["Rust"],
            "status": 2,
            "scheduled_time": future
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "schedule failed: {scheduled}");
    let scheduled_id = scheduled["data"]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/articles/scheduled-post",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let row = article::Entity::find_by_id(scheduled_id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let mut active = row.into_active_model();
    active.publish_time = Set(Some(
        chrono::Utc::now().naive_utc() - chrono::Duration::minutes(1),
    ));
    active.update(&app.db).await.unwrap();
    let (_, public_list) = call(&app, Method::GET, "/api/articles?size=50", None, None).await;
    assert!(
        public_list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["slug"] == "scheduled-post")
    );

    // Draft preview token works without publishing.
    let (status, draft) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin_token),
        Some(json!({
            "title": "Draft Preview",
            "slug": "draft-preview",
            "category_id": category_id,
            "markdown": "Only visible via preview token",
            "tags": [],
            "status": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let token = draft["data"]["preview_token"].as_str().unwrap();
    let (status, preview) = call(
        &app,
        Method::GET,
        &format!("/api/preview/{token}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["data"]["title"], "Draft Preview");
    let (status, _) = call(&app, Method::GET, "/api/articles/draft-preview", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // SSR, sitemap, RSS and robots.
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/share/article/my-first-post")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = String::from_utf8(
        to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("<meta property=\"og:title\" content=\"新 SEO 标题\">"));
    assert!(html.contains("<h2>二级标题</h2>"));
    assert!(html.contains("\"@graph\""));
    assert!(html.contains("BreadcrumbList"));
    assert!(html.contains("\"publisher\""));
    assert!(html.contains("property=\"og:site_name\""));
    assert!(html.contains("property=\"article:section\""));
    assert!(html.contains("max-image-preview:large"));
    let sitemap_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/sitemap.xml")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let sitemap = String::from_utf8(
        to_bytes(sitemap_response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(sitemap.contains("/article/my-first-post"));
    assert!(sitemap.contains("/author/1"));
    let rss_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/rss.xml")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let rss = String::from_utf8(
        to_bytes(rss_response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(rss.contains("<rss version=\"2.0\""));
    assert!(rss.contains("SEO 与 Slug 测试"));
    assert!(rss.contains("<atom:link"));
    assert!(rss.contains("<dc:creator>"));
    assert!(rss.contains("<lastBuildDate>"));
    assert!(rss.contains("<category>"));
    let robots_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/robots.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let robots = String::from_utf8(
        to_bytes(robots_response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(robots.contains("Sitemap: https://blog.test/sitemap.xml"));
    assert!(robots.contains("Disallow: /preview/"));
    assert!(robots.contains("Disallow: /api/"));

    // Soft delete / recycle bin / restore / permanent purge.
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, Method::GET, "/api/articles/my-first-post", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, trash) = call(
        &app,
        Method::GET,
        "/api/admin/articles/trash",
        Some(&admin_token),
        None,
    )
    .await;
    assert!(
        trash["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == article_id)
    );
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/admin/articles/{article_id}/restore"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, restored_meta) = call(
        &app,
        Method::GET,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(restored_meta["data"]["status"], 0);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/articles/{article_id}/purge"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn captcha_moderation_edit_withdraw_and_notifications_work() {
    let app = setup_with_options(true, true).await;
    let admin_token = login(&app, "hhzx", "Admin@123456").await;
    let user_token = login(&app, "user1", "User@123456").await;

    let (_, captcha) = call(&app, Method::GET, "/api/captcha", None, None).await;
    assert_eq!(captcha["data"]["required"], true);
    let captcha_id = captcha["data"]["captcha_id"].as_str().unwrap().to_string();
    let (status, bad) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        None,
        Some(json!({ "qq": "123456", "content": "没有验证码", "captcha_id": captcha_id, "captcha_answer": "999" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "wrong captcha should fail: {bad}"
    );

    // Turn on moderation.
    let (_, current) = call(&app, Method::GET, "/api/settings", None, None).await;
    let mut settings = current["data"].clone();
    settings["comment_require_approval"] = json!(true);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&admin_token),
        Some(settings),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, captcha) = call(&app, Method::GET, "/api/captcha", None, None).await;
    let (status, pending) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        Some(&user_token),
        Some(json!({
            "qq": "123456",
            "content": "需要审核的留言",
            "captcha_id": captcha["data"]["captcha_id"],
            "captcha_answer": solve_captcha(captcha["data"]["question"].as_str().unwrap())
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "pending comment failed: {pending}");
    assert_eq!(pending["data"]["status"], 0);
    let pending_id = pending["data"]["id"].as_i64().unwrap();
    let manage_token = pending["data"]["manage_token"]
        .as_str()
        .unwrap()
        .to_string();

    let (_, public_before) = call(&app, Method::GET, "/api/articles/1/comments", None, None).await;
    assert!(
        !public_before["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == pending_id)
    );
    let (_, admin_pending) = call(
        &app,
        Method::GET,
        "/api/admin/comments?status=0",
        Some(&admin_token),
        None,
    )
    .await;
    assert!(
        admin_pending["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == pending_id)
    );
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/admin/comments/{pending_id}/approve"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, public_after) = call(&app, Method::GET, "/api/articles/1/comments", None, None).await;
    assert!(
        public_after["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == pending_id)
    );

    // Guest-style management token allows editing and withdrawing.
    let (status, edited) = call_with_comment_token(
        &app,
        Method::PUT,
        &format!("/api/comments/{pending_id}"),
        Some(&manage_token),
        Some(json!({ "content": "编辑后的留言" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "edit failed: {edited}");
    assert_eq!(edited["data"]["content"], "编辑后的留言");
    let (status, _) = call_with_comment_token(
        &app,
        Method::PUT,
        &format!("/api/comments/{pending_id}"),
        Some("wrong-token"),
        Some(json!({ "content": "越权编辑" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call_with_comment_token(
        &app,
        Method::DELETE,
        &format!("/api/comments/{pending_id}"),
        Some(&manage_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, public_gone) = call(&app, Method::GET, "/api/articles/1/comments", None, None).await;
    assert!(
        !public_gone["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == pending_id)
    );

    // Reply notification for registered user (create + approve both comments).
    let (_, captcha) = call(&app, Method::GET, "/api/captcha", None, None).await;
    let (_, user_comment) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        Some(&user_token),
        Some(json!({
            "qq": "123456", "content": "用户的主留言",
            "captcha_id": captcha["data"]["captcha_id"],
            "captcha_answer": solve_captcha(captcha["data"]["question"].as_str().unwrap())
        })),
    )
    .await;
    let user_comment_id = user_comment["data"]["id"].as_i64().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/api/admin/comments/{user_comment_id}/approve"),
        Some(&admin_token),
        None,
    )
    .await;
    let (_, captcha) = call(&app, Method::GET, "/api/captcha", None, None).await;
    let (_, reply) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        Some(&admin_token),
        Some(json!({
            "qq": "654321", "content": "管理员回复通知", "parent_id": user_comment_id,
            "captcha_id": captcha["data"]["captcha_id"],
            "captcha_answer": solve_captcha(captcha["data"]["question"].as_str().unwrap())
        })),
    )
    .await;
    let reply_id = reply["data"]["id"].as_i64().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/api/admin/comments/{reply_id}/approve"),
        Some(&admin_token),
        None,
    )
    .await;
    // Comment notifications are created asynchronously after the comment response is committed.
    let mut notifications = json!({});
    for _ in 0..80 {
        let _ = jobs::run_worker_tick(&app.state).await.unwrap();
        let (status, current) = call(
            &app,
            Method::GET,
            "/api/notifications",
            Some(&user_token),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        notifications = current;
        if notifications["data"]["unread"].as_u64().unwrap_or(0) >= 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(notifications["data"]["unread"].as_u64().unwrap() >= 1);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/notifications/read-all",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, after_read) = call(
        &app,
        Method::GET,
        "/api/notifications",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(after_read["data"]["unread"], 0);
}

#[tokio::test]
async fn email_flows_newsletter_backup_and_audit_work() {
    let app = setup().await;
    let admin_token = login(&app, "hhzx", "Admin@123456").await;

    let (status, registered) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({
            "username": "mailuser", "email": "mailuser@example.com",
            "password": "MailUser@123456", "nickname": "邮件用户"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "register failed: {registered}");
    let mail_token = registered["data"]["token"].as_str().unwrap().to_string();
    assert_eq!(registered["data"]["user"]["email_verified"], false);

    let outbox = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq("mailuser@example.com"))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let verify_token = token_after(&outbox.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/verify-email",
        None,
        Some(json!({ "token": verify_token })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, me) = call(&app, Method::GET, "/api/auth/me", Some(&mail_token), None).await;
    assert_eq!(me["data"]["user"]["email_verified"], true);

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/forgot-password",
        None,
        Some(json!({ "email": "mailuser@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let reset_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq("mailuser@example.com"))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let reset_token = token_after(&reset_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/reset-password",
        None,
        Some(json!({ "token": reset_token, "new_password": "ResetPass@123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let _ = login(&app, "mailuser", "ResetPass@123456").await;

    // Newsletter double opt-in + new article notification.
    let (status, subscribed) = call(
        &app,
        Method::POST,
        "/api/subscriptions",
        None,
        Some(json!({ "email": "reader@example.com", "name": "读者" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "subscribe failed: {subscribed}");
    assert_eq!(subscribed["data"]["status"], "pending");
    let confirm_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq("reader@example.com"))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let confirm_token = token_after(&confirm_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions/confirm",
        None,
        Some(json!({ "token": confirm_token })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();
    let (status, article_created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin_token),
        Some(json!({
            "title": "订阅通知测试文章", "category_id": category_id,
            "markdown": "正文内容", "tags": [], "status": 1
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "article creation failed: {article_created}"
    );
    // Subscriber fan-out runs in the background; poll the outbox briefly instead of blocking publish.
    let mut delivered_new_article = false;
    for _ in 0..80 {
        let _ = jobs::run_worker_tick(&app.state).await.unwrap();
        let notified = email_outbox::Entity::find()
            .filter(email_outbox::Column::ToEmail.eq("reader@example.com"))
            .order_by_desc(email_outbox::Column::Id)
            .all(&app.db)
            .await
            .unwrap();
        if notified.iter().any(|mail| mail.subject.contains("新文章")) {
            delivered_new_article = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        delivered_new_article,
        "subscriber notification was not queued in time"
    );
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions/unsubscribe-request",
        None,
        Some(json!({ "email": "reader@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let unsub_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq("reader@example.com"))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let unsub_token = token_after(&unsub_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions/unsubscribe",
        None,
        Some(json!({ "token": unsub_token })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Admin mutation is automatically recorded in audit logs.
    let (status, audit) = call(
        &app,
        Method::GET,
        "/api/admin/audit-logs",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        audit["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["action"]
                .as_str()
                .unwrap_or_default()
                .contains("/api/admin/articles"))
    );
    let (status, emails) = call(
        &app,
        Method::GET,
        "/api/admin/emails",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(emails["data"]["total"].as_u64().unwrap() >= 3);

    // Backup export then import with a changed slug/title.
    let (status, backup) = call(
        &app,
        Method::GET,
        "/api/admin/backup/export",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut payload = backup["data"].clone();
    payload["articles"][0]["title"] = json!("从备份导入的新文章");
    payload["articles"][0]["slug"] = json!("backup-imported-post");
    payload["articles"][0]["tags"] = json!(["备份"]);
    payload["comments"] = json!([]);
    let (status, imported) = call(
        &app,
        Method::POST,
        "/api/admin/backup/import",
        Some(&admin_token),
        Some(payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "import failed: {imported}");
    assert_eq!(imported["data"]["articles_created"], 1);
    let (status, imported_article) = call(
        &app,
        Method::GET,
        "/api/articles/backup-imported-post",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(imported_article["data"]["title"], "从备份导入的新文章");
}

#[tokio::test]
async fn legacy_v02_sqlite_database_is_migrated_in_place() {
    use hhzx_blog_api::entity::{article_tags, comment as comment_entity, permissions, tags};

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base =
        std::env::temp_dir().join(format!("hhzx_blog_legacy_{}_{}", std::process::id(), stamp));
    std::fs::create_dir_all(&base).unwrap();
    let db_path = base.join("legacy.db");
    let db_url = format!(
        "sqlite://{}?mode=rwc",
        db_path.to_string_lossy().replace('\\', "/")
    );
    let db = database::connect(&db_url).await.unwrap();
    for statement in [
        "CREATE TABLE user (id INTEGER PRIMARY KEY AUTOINCREMENT, username VARCHAR(50) NOT NULL UNIQUE, password VARCHAR(255) NOT NULL, email VARCHAR(100), nickname VARCHAR(50), avatar VARCHAR(255), create_time DATETIME, update_time DATETIME)",
        "CREATE TABLE article (id INTEGER PRIMARY KEY AUTOINCREMENT, user_id BIGINT, category_id BIGINT, article_tags VARCHAR(255), title VARCHAR(255) NOT NULL, cover VARCHAR(255), router VARCHAR(255), markdown TEXT, html TEXT, publish_time DATETIME, update_time DATETIME, status TINYINT NOT NULL DEFAULT 0, views BIGINT DEFAULT 0, likes BIGINT DEFAULT 0)",
        "CREATE TABLE comment (id INTEGER PRIMARY KEY AUTOINCREMENT, comment_id BIGINT, article_id BIGINT NOT NULL, user_id BIGINT, qq VARCHAR(50) NOT NULL, web_url VARCHAR(255), content TEXT NOT NULL, create_time DATETIME, update_time DATETIME)",
        "CREATE TABLE k_v (id INTEGER PRIMARY KEY AUTOINCREMENT, key VARCHAR(255), value VARCHAR(255))",
        "INSERT INTO user (id, username, password, email, nickname) VALUES (1, 'legacy', 'plain-old-password', 'legacy@example.com', '老用户')",
        "INSERT INTO article (id, user_id, category_id, article_tags, title, markdown, status, publish_time) VALUES (1, 1, 1, '旧标签, 兼容', '旧版文章', '# 旧正文', 1, '2025-01-02 03:04:05')",
        "INSERT INTO comment (id, article_id, qq, content) VALUES (1, 1, '123456', '旧评论')",
        "INSERT INTO k_v (key, value) VALUES ('site_name', '旧站点')",
    ] {
        db.execute_unprepared(statement).await.unwrap();
    }

    database::bootstrap(&db, &db_url).await.unwrap();
    let migrated_article = article::Entity::find_by_id(1)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    assert!(
        migrated_article
            .slug
            .as_deref()
            .is_some_and(|slug| slug.starts_with("post-") && slug.len() > 10)
    );
    assert!(
        migrated_article
            .preview_token
            .as_deref()
            .is_some_and(|token| token.len() >= 16)
    );
    assert!(migrated_article.deleted_at.is_none());
    let links = article_tags::Entity::find().all(&db).await.unwrap();
    assert_eq!(links.len(), 2);
    let tag_rows = tags::Entity::find().all(&db).await.unwrap();
    assert!(tag_rows.iter().any(|tag| tag.tag_name == "旧标签"));
    assert!(tag_rows.iter().any(|tag| tag.tag_name == "兼容"));
    let migrated_user = user::Entity::find_by_id(1).one(&db).await.unwrap().unwrap();
    assert!(migrated_user.email_verified);
    let migrated_comment = comment_entity::Entity::find_by_id(1)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(migrated_comment.status, 1);
    let audit_permission = permissions::Entity::find()
        .filter(permissions::Column::PermissionName.eq("audit:view"))
        .one(&db)
        .await
        .unwrap();
    assert!(audit_permission.is_some());
    let _ = std::fs::remove_dir_all(base);
}

#[tokio::test]
async fn theme_color_setting_is_validated_and_persisted() {
    let app = setup().await;
    let admin_token = login(&app, "hhzx", "Admin@123456").await;

    let (status, defaults) = call(&app, Method::GET, "/api/settings", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(defaults["data"]["theme_color"], "#d6a01c");

    let mut payload = defaults["data"].clone();
    payload["theme_color"] = json!("#3D7FB8");
    // Theme color is an administrator-only setting: anonymous and normal users are denied.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        None,
        Some(payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let user_token = login(&app, "user1", "User@123456").await;
    let (status, denied) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&user_token),
        Some(payload.clone()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "non-admin theme update must be rejected: {denied}"
    );
    let (_, after_denied) = call(&app, Method::GET, "/api/settings", None, None).await;
    assert_eq!(after_denied["data"]["theme_color"], "#d6a01c");
    let (status, updated) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&admin_token),
        Some(payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "theme update failed: {updated}");
    assert_eq!(updated["data"]["theme_color"], "#3d7fb8");

    let (_, public_settings) = call(&app, Method::GET, "/api/settings", None, None).await;
    assert_eq!(public_settings["data"]["theme_color"], "#3d7fb8");

    for invalid in ["red", "#12345", "#12345g", "rgb(1,2,3)", ""] {
        let mut bad = payload.clone();
        bad["theme_color"] = json!(invalid);
        let (status, _) = call(
            &app,
            Method::PUT,
            "/api/admin/settings",
            Some(&admin_token),
            Some(bad),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "invalid theme color should be rejected: {invalid}"
        );
    }

    // Older clients that omit the new field still validate with the default color.
    let mut legacy_payload = payload;
    legacy_payload
        .as_object_mut()
        .unwrap()
        .remove("theme_color");
    let (status, updated) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&admin_token),
        Some(legacy_payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["data"]["theme_color"], "#d6a01c");

    // Share/prerender output uses the saved theme color.
    let mut blue = updated["data"].clone();
    blue["theme_color"] = json!("#3678b5");
    call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&admin_token),
        Some(blue),
    )
    .await;
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/share/article/1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = String::from_utf8(
        to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("--accent:#3678b5"));

    // Missing/empty stored values fall back to the default yellow, including SSR output.
    app.db
        .execute_unprepared("UPDATE k_v SET value = '' WHERE key = 'theme_color'")
        .await
        .unwrap();
    let (_, fallback) = call(&app, Method::GET, "/api/settings", None, None).await;
    assert_eq!(fallback["data"]["theme_color"], "#d6a01c");
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/share/article/1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let html = String::from_utf8(
        to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("--accent:#d6a01c"));
}

#[tokio::test]
async fn performance_caches_invalidate_and_dashboard_aggregates_work() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;

    // Aggregate dashboard must match the seeded dataset exactly.
    let (status, dash) = call(
        &app,
        Method::GET,
        "/api/admin/dashboard",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "dashboard failed: {dash}");
    let stats = &dash["data"]["stats"];
    assert_eq!(stats["articles_total"], 4);
    assert_eq!(stats["articles_published"], 3);
    assert_eq!(stats["articles_draft"], 1);
    assert_eq!(stats["articles_scheduled"], 0);
    assert_eq!(stats["articles_trash"], 0);
    assert_eq!(stats["comments_total"], 2);
    assert_eq!(stats["comments_pending"], 0);
    assert_eq!(stats["categories_total"], 3);
    assert_eq!(stats["tags_total"], 4);
    assert_eq!(stats["users_total"], 2);
    assert_eq!(stats["views_total"], 218);
    assert_eq!(stats["likes_total"], 11);
    assert_eq!(stats["subscribers_total"], 0);
    assert_eq!(dash["data"]["trends"].as_array().unwrap().len(), 14);

    // Warm the caches for categories, public list, related and RSS.
    let (_, categories_before) = call(&app, Method::GET, "/api/categories", None, None).await;
    let code = categories_before["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "代码")
        .unwrap()
        .clone();
    let code_id = code["id"].as_i64().unwrap();
    let code_count_before = code["article_count"].as_u64().unwrap();
    let (_, list_before) = call(&app, Method::GET, "/api/articles?size=50", None, None).await;
    assert_eq!(list_before["data"]["total"], 3);
    let (_, related_before) = call(
        &app,
        Method::GET,
        "/api/articles/welcome-to-hhzx-blog/related?limit=12",
        None,
        None,
    )
    .await;
    assert!(
        related_before["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["slug"] != "cache-invalidation-probe")
    );
    let rss = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/rss.xml")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let rss_before = String::from_utf8(
        to_bytes(rss.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!rss_before.contains("缓存失效测试文章"));

    // Writing an article invalidates article list/related, category counts and RSS caches.
    let (status, created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({
            "title": "缓存失效测试文章", "slug": "cache-invalidation-probe", "category_id": code_id,
            "markdown": "用于验证读缓存失效与仪表盘聚合。", "tags": ["Rust"], "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create failed: {created}");
    let probe_id = created["data"]["id"].as_i64().unwrap();

    let (_, list_after) = call(&app, Method::GET, "/api/articles?size=50", None, None).await;
    assert_eq!(list_after["data"]["total"], 4);
    assert!(
        list_after["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["slug"] == "cache-invalidation-probe")
    );
    let (_, related_after) = call(
        &app,
        Method::GET,
        "/api/articles/welcome-to-hhzx-blog/related?limit=12",
        None,
        None,
    )
    .await;
    assert!(
        related_after["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["slug"] == "cache-invalidation-probe")
    );
    let (_, categories_after) = call(&app, Method::GET, "/api/categories", None, None).await;
    let code_after = categories_after["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == code_id)
        .unwrap();
    assert_eq!(
        code_after["article_count"].as_u64().unwrap(),
        code_count_before + 1
    );
    let rss_after_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/rss.xml")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let rss_after = String::from_utf8(
        to_bytes(rss_after_response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(rss_after.contains("缓存失效测试文章"));

    let (_, dash_after) = call(
        &app,
        Method::GET,
        "/api/admin/dashboard",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(dash_after["data"]["stats"]["articles_total"], 5);
    assert_eq!(dash_after["data"]["stats"]["articles_published"], 4);
    assert_eq!(dash_after["data"]["stats"]["articles_trash"], 0);
    assert_eq!(dash_after["data"]["stats"]["views_total"], 218);
    assert_eq!(dash_after["data"]["stats"]["likes_total"], 11);
    assert_eq!(dash_after["data"]["stats"]["comments_total"], 2);

    // Timeline cache is invalidated on create and delete.
    let (_, timeline_before) = call(&app, Method::GET, "/api/timeline", None, None).await;
    let timeline_len = timeline_before["data"].as_array().unwrap().len();
    let (status, created_event) = call(
        &app,
        Method::POST,
        "/api/admin/timeline",
        Some(&admin),
        Some(json!({ "type": "info", "title": "缓存失效测试事件", "content": "timeline cache probe", "time": "2026-12-23T12:00:00" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "timeline create failed: {created_event}"
    );
    let event_id = created_event["data"]["id"].as_i64().unwrap();
    let (_, timeline_after) = call(&app, Method::GET, "/api/timeline", None, None).await;
    assert_eq!(
        timeline_after["data"].as_array().unwrap().len(),
        timeline_len + 1
    );
    assert!(
        timeline_after["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == event_id)
    );
    call(
        &app,
        Method::DELETE,
        &format!("/api/admin/timeline/{event_id}"),
        Some(&admin),
        None,
    )
    .await;
    let (_, timeline_final) = call(&app, Method::GET, "/api/timeline", None, None).await;
    assert_eq!(
        timeline_final["data"].as_array().unwrap().len(),
        timeline_len
    );

    // Soft-deleting moves the article to trash and removes it from public/category caches.
    call(
        &app,
        Method::DELETE,
        &format!("/api/admin/articles/{probe_id}"),
        Some(&admin),
        None,
    )
    .await;
    let (_, list_final) = call(&app, Method::GET, "/api/articles?size=50", None, None).await;
    assert_eq!(list_final["data"]["total"], 3);
    let (_, categories_final) = call(&app, Method::GET, "/api/categories", None, None).await;
    let code_final = categories_final["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == code_id)
        .unwrap();
    assert_eq!(
        code_final["article_count"].as_u64().unwrap(),
        code_count_before
    );
    let (_, dash_final) = call(
        &app,
        Method::GET,
        "/api/admin/dashboard",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(dash_final["data"]["stats"]["articles_total"], 5);
    assert_eq!(dash_final["data"]["stats"]["articles_published"], 3);
    assert_eq!(dash_final["data"]["stats"]["articles_trash"], 1);
}

#[derive(Clone, Default)]
struct MockSeoLog {
    indexnow: Arc<Mutex<Vec<Value>>>,
    baidu: Arc<Mutex<Vec<Value>>>,
}

async fn mock_indexnow(
    State(log): State<MockSeoLog>,
    axum::Json(payload): axum::Json<Value>,
) -> AxumResponse {
    log.indexnow.lock().unwrap().push(payload);
    (StatusCode::OK, "ok").into_response()
}

async fn mock_baidu(
    State(log): State<MockSeoLog>,
    Query(query): Query<std::collections::HashMap<String, String>>,
    body: String,
) -> AxumResponse {
    log.baidu
        .lock()
        .unwrap()
        .push(json!({ "query": query, "body": body }));
    axum::Json(json!({ "success": 1, "remain": 499 })).into_response()
}

async fn wait_for_push_logs(
    app: &TestApp,
    article_id: i64,
    expected: usize,
) -> Vec<seo_push_logs::Model> {
    for _ in 0..80 {
        let rows = seo_push_logs::Entity::find()
            .filter(seo_push_logs::Column::ArticleId.eq(article_id))
            .order_by_asc(seo_push_logs::Column::Id)
            .all(&app.db)
            .await
            .unwrap();
        if rows.len() >= expected {
            return rows;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("SEO push logs for article {article_id} did not reach {expected} entries in time");
}

#[tokio::test]
async fn publishing_article_auto_pushes_to_indexnow_and_baidu_with_logs() {
    let log = MockSeoLog::default();
    let index_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let index_addr = index_listener.local_addr().unwrap();
    let index_app = Router::new()
        .route("/indexnow", post(mock_indexnow))
        .with_state(log.clone());
    tokio::spawn(async move {
        let _ = axum::serve(index_listener, index_app).await;
    });
    let baidu_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let baidu_addr = baidu_listener.local_addr().unwrap();
    let baidu_app = Router::new()
        .route("/baidu", post(mock_baidu))
        .with_state(log.clone());
    tokio::spawn(async move {
        let _ = axum::serve(baidu_listener, baidu_app).await;
    });

    let seo = SeoPushConfig {
        auto_submit: true,
        timeout_secs: 3,
        indexnow_enabled: true,
        indexnow_key: "e2e-indexnow-key-123456".to_string(),
        indexnow_endpoint: format!("http://{index_addr}/indexnow"),
        indexnow_key_location: "https://blog.test/indexnow-key.txt".to_string(),
        baidu_token: Some("baidu-test-token".to_string()),
        baidu_site: "https://blog.test".to_string(),
        baidu_endpoint: format!("http://{baidu_addr}/baidu"),
        ..SeoPushConfig::disabled("https://blog.test")
    };
    let app = setup_with_seo_options(true, false, Some(seo)).await;
    let admin = login(&app, "hhzx", "Admin@123456").await;

    // Public IndexNow ownership file and admin configuration view.
    let key_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/indexnow-key.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_response.status(), StatusCode::OK);
    let key_body = String::from_utf8(
        to_bytes(key_response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert_eq!(key_body, "e2e-indexnow-key-123456");
    let (status, push_config) = call(
        &app,
        Method::GET,
        "/api/admin/seo/push-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "push config failed: {push_config}");
    assert_eq!(push_config["data"]["auto_submit"], true);
    assert_eq!(
        push_config["data"]["active_channels"],
        json!(["indexnow", "baidu"])
    );
    assert_eq!(push_config["data"]["baidu_configured"], true);
    assert_eq!(push_config["data"]["google"]["enabled"], false);
    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();

    // Normal users cannot inspect SEO push configuration/logs or trigger pushes.
    let user_token = login(&app, "user1", "User@123456").await;
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/seo/push-config",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Publishing triggers asynchronous IndexNow + Baidu submissions with the right payloads.
    let (status, published) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({
            "title": "自动推送测试文章", "slug": "auto-push-published", "category_id": category_id,
            "markdown": "发布后自动推送 IndexNow 与百度。", "tags": ["SEO"], "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "publish failed: {published}");
    let article_id = published["data"]["id"].as_i64().unwrap();
    let rows = wait_for_push_logs(&app, article_id, 2).await;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.status == "success"));
    assert!(
        rows.iter()
            .any(|row| row.channel == "indexnow" && row.http_status == Some(200))
    );
    assert!(
        rows.iter()
            .any(|row| row.channel == "baidu" && row.http_status == Some(200))
    );
    let index_payloads = log.indexnow.lock().unwrap().clone();
    assert_eq!(index_payloads.len(), 1);
    assert_eq!(index_payloads[0]["host"], "blog.test");
    assert_eq!(index_payloads[0]["key"], "e2e-indexnow-key-123456");
    assert_eq!(
        index_payloads[0]["keyLocation"],
        "https://blog.test/indexnow-key.txt"
    );
    assert_eq!(
        index_payloads[0]["urlList"],
        json!(["https://blog.test/article/auto-push-published"])
    );
    let baidu_payloads = log.baidu.lock().unwrap().clone();
    assert_eq!(baidu_payloads.len(), 1);
    assert_eq!(baidu_payloads[0]["query"]["site"], "https://blog.test");
    assert_eq!(baidu_payloads[0]["query"]["token"], "baidu-test-token");
    assert_eq!(
        baidu_payloads[0]["body"],
        "https://blog.test/article/auto-push-published\n"
    );

    // Drafts stay private and are not submitted until they are actually published.
    let (status, draft) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({
            "title": "尚未发布的草稿", "slug": "auto-push-draft", "category_id": category_id,
            "markdown": "草稿不应推送。", "tags": [], "status": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let draft_id = draft["data"]["id"].as_i64().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    let draft_logs = seo_push_logs::Entity::find()
        .filter(seo_push_logs::Column::ArticleId.eq(draft_id))
        .all(&app.db)
        .await
        .unwrap();
    assert!(draft_logs.is_empty(), "draft must not be pushed");
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/admin/seo/push/{draft_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Publishing the draft later auto-submits it too.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/articles/{draft_id}"),
        Some(&admin),
        Some(json!({
            "title": "自动推送测试文章（已发布草稿）", "slug": "auto-push-draft", "category_id": category_id,
            "markdown": "从草稿变为已发布后触发推送。", "tags": ["SEO"], "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let draft_rows = wait_for_push_logs(&app, draft_id, 2).await;
    assert_eq!(draft_rows.len(), 2);
    assert!(draft_rows.iter().all(|row| row.status == "success"));

    // Manual re-push endpoint queues another pair of submissions and logs them.
    let (status, queued) = call(
        &app,
        Method::POST,
        &format!("/api/admin/seo/push/{article_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "manual push failed: {queued}");
    assert_eq!(queued["data"]["queued"], true);
    assert_eq!(queued["data"]["channels"], json!(["indexnow", "baidu"]));
    let rows_after = wait_for_push_logs(&app, article_id, 4).await;
    assert_eq!(rows_after.len(), 4);
    assert_eq!(
        rows_after
            .iter()
            .filter(|row| row.channel == "indexnow")
            .count(),
        2
    );
    assert_eq!(
        rows_after
            .iter()
            .filter(|row| row.channel == "baidu")
            .count(),
        2
    );

    let (status, logs) = call(
        &app,
        Method::GET,
        "/api/admin/seo/push-logs?channel=indexnow&status=success",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "push logs failed: {logs}");
    assert_eq!(logs["data"]["total"], 3);
    assert!(
        logs["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["channel"] == "indexnow" && item["status"] == "success")
    );
}

#[tokio::test]
async fn changed_slug_returns_permanent_redirects_for_api_and_prerender() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();
    let (status, created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({
            "title": "Slug 重定向测试", "slug": "old-seo-slug", "category_id": category_id,
            "markdown": "修改 slug 后旧地址应永久重定向到新地址。", "tags": [], "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create failed: {created}");
    let article_id = created["data"]["id"].as_i64().unwrap();
    let (status, updated) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin),
        Some(json!({
            "title": "Slug 重定向测试", "slug": "new-seo-slug", "category_id": category_id,
            "markdown": "修改 slug 后旧地址应永久重定向到新地址。", "tags": [], "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "update failed: {updated}");
    assert_eq!(updated["data"]["slug"], "new-seo-slug");

    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/articles/old-seo-slug")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        response
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/api/articles/new-seo-slug"
    );
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/share/article/old-seo-slug")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        response
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "https://blog.test/article/new-seo-slug"
    );
    let (status, current) = call(&app, Method::GET, "/api/articles/new-seo-slug", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(current["data"]["slug"], "new-seo-slug");
    // An unknown slug is still a real 404 for the prerender endpoint.
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/share/article/does-not-exist")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

async fn fetch_page(app: &TestApp, uri: &str) -> (StatusCode, String) {
    let response = app
        .router
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = String::from_utf8(
        to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    (status, body)
}

#[tokio::test]
async fn public_listing_pages_have_server_rendered_html_and_real_404s() {
    let app = setup().await;
    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let code_id = categories["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "代码")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (_, tags) = call(&app, Method::GET, "/api/tags", None, None).await;
    let rust_id = tags["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "Rust")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let admin = user::Entity::find()
        .filter(user::Column::Username.eq("hhzx"))
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();

    let (status, home) = fetch_page(&app, "/share/home").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        home.contains("<title>Hhzx Blog</title>"),
        "home title: {home}"
    );
    assert!(home.contains("<link rel=\"canonical\" href=\"https://blog.test/\">"));
    assert!(home.contains("<meta property=\"og:type\" content=\"website\">"));
    assert!(home.contains("CollectionPage") && home.contains("ItemList"));
    assert!(home.contains("欢迎来到 Hhzx Blog"));
    assert!(home.contains("https://blog.test/article/welcome-to-hhzx-blog"));
    assert!(home.contains("--accent:#d6a01c"));
    assert!(
        !home.contains("未完待续：下一阶段计划"),
        "unpublished drafts must never leak into prerendered listings"
    );

    let (status, category) = fetch_page(&app, &format!("/share/category/{code_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(category.contains("分类：代码"));
    assert!(category.contains(&format!(
        "<link rel=\"canonical\" href=\"https://blog.test/category/{code_id}\">"
    )));
    assert!(category.contains("Axum 2 + SeaORM 实战笔记"));
    assert!(category.contains("https://blog.test/article/axum-seaorm-notes"));

    let (status, tag) = fetch_page(&app, &format!("/share/tag/{rust_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(tag.contains("标签：Rust"));
    assert!(tag.contains("https://blog.test/article/"));
    assert!(tag.contains(&format!(
        "<link rel=\"canonical\" href=\"https://blog.test/tag/{rust_id}\">"
    )));

    let (status, author) = fetch_page(&app, &format!("/share/author/{}", admin.id)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(author.contains("欢迎来到 Hhzx Blog"));
    assert!(author.contains(&format!("https://blog.test/author/{}", admin.id)));
    assert!(
        !author.contains("@hhzx.local"),
        "author profile must not expose the private e-mail address"
    );

    let (status, archive) = fetch_page(&app, "/share/archive").await;
    assert_eq!(status, StatusCode::OK);
    assert!(archive.contains("<title>文章归档 - Hhzx Blog</title>"));
    assert!(archive.contains("Axum 2 + SeaORM 实战笔记"));
    assert!(!archive.contains("下一阶段计划"));

    let (status, timeline) = fetch_page(&app, "/share/timeline").await;
    assert_eq!(status, StatusCode::OK);
    assert!(timeline.contains("<title>时间线 - Hhzx Blog</title>"));
    assert!(timeline.contains("CollectionPage"));

    for uri in [
        "/share/category/999999",
        "/share/tag/999999",
        "/share/author/999999",
    ] {
        let (status, missing) = fetch_page(&app, uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri} should be a real 404");
        assert!(missing.contains("noindex"));
    }
}

#[tokio::test]
async fn outbox_retry_validates_state_permissions_and_smtp_configuration() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let normal_user = login(&app, "user1", "User@123456").await;
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions",
        None,
        Some(json!({ "email": "retry-target@example.com", "name": "重试测试" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq("retry-target@example.com"))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .expect("subscription confirmation should be written to the outbox");
    assert_eq!(row.status, "outbox");
    let row_id = row.id;

    let (status, forbidden) = call(
        &app,
        Method::POST,
        &format!("/api/admin/emails/{row_id}/retry"),
        Some(&normal_user),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "normal users must not retry mail: {forbidden}"
    );
    let (status, missing) = call(
        &app,
        Method::POST,
        "/api/admin/emails/999999/retry",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "missing outbox row: {missing}"
    );
    let (status, no_smtp) = call(
        &app,
        Method::POST,
        &format!("/api/admin/emails/{row_id}/retry"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "retry without SMTP should fail cleanly: {no_smtp}"
    );

    let mut active = row.into_active_model();
    active.status = Set("sent".to_string());
    active.update(&app.db).await.unwrap();
    let (status, already_sent) = call(
        &app,
        Method::POST,
        &format!("/api/admin/emails/{row_id}/retry"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "sent mail must not be sent again: {already_sent}"
    );
}

#[tokio::test]
async fn outbox_retry_records_smtp_failure_in_place() {
    // Reserve and immediately release a local port so the configured SMTP endpoint refuses connections.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let smtp = SmtpConfig {
        host: "127.0.0.1".to_string(),
        port,
        username: None,
        password: None,
        from: "Hhzx Blog <noreply@example.com>".to_string(),
        starttls: true,
    };
    let app = setup_with_full_options(true, false, None, Some(smtp)).await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let failed = email_outbox::ActiveModel {
        id: sea_orm::NotSet,
        to_email: Set("retry-target@example.com".to_string()),
        subject: Set("Manual retry test".to_string()),
        body_text: Set("Retry body from the outbox.".to_string()),
        body_html: Set(None),
        status: Set("failed".to_string()),
        error: Set(Some("previous connection error".to_string())),
        created_at: Set(Some(chrono::Utc::now().naive_utc())),
        attempts: Set(0),
        max_attempts: Set(2),
        next_attempt_at: Set(None),
        last_attempt_at: Set(None),
        bounced_at: Set(None),
    }
    .insert(&app.db)
    .await
    .unwrap();

    let (status, retried) = call(
        &app,
        Method::POST,
        &format!("/api/admin/emails/{}/retry", failed.id),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "retry should return the updated outbox record: {retried}"
    );
    assert_eq!(retried["data"]["id"], failed.id);
    assert_eq!(
        retried["data"]["status"], "failed",
        "unreachable SMTP should remain failed: {retried}"
    );
    assert_ne!(
        retried["data"]["error"], "previous connection error",
        "the newest SMTP error should be recorded"
    );
    let stored = email_outbox::Entity::find_by_id(failed.id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.status, "failed");
    assert!(
        stored
            .error
            .as_deref()
            .is_some_and(|error| error != "previous connection error")
    );
    assert_eq!(
        stored.created_at, failed.created_at,
        "retry must preserve the original outbox row"
    );
    assert_eq!(
        email_outbox::Entity::find()
            .all(&app.db)
            .await
            .unwrap()
            .len(),
        1,
        "retry must update in place, not create a duplicate"
    );
}

#[tokio::test]
async fn runtime_seo_push_settings_update_without_restart() {
    let log = MockSeoLog::default();
    let index_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let index_addr = index_listener.local_addr().unwrap();
    let index_app = Router::new()
        .route("/indexnow", post(mock_indexnow))
        .with_state(log.clone());
    tokio::spawn(async move {
        let _ = axum::serve(index_listener, index_app).await;
    });
    let baidu_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let baidu_addr = baidu_listener.local_addr().unwrap();
    let baidu_app = Router::new()
        .route("/baidu", post(mock_baidu))
        .with_state(log.clone());
    tokio::spawn(async move {
        let _ = axum::serve(baidu_listener, baidu_app).await;
    });

    // Default test config starts with push disabled; everything below is changed at runtime via API.
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (_, initial) = call(
        &app,
        Method::GET,
        "/api/admin/seo/push-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(initial["data"]["auto_submit"], false);
    assert_eq!(initial["data"]["active_channels"], json!([]));
    assert_eq!(initial["data"]["public_url"], "https://blog.test");
    let key_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/indexnow-key.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_response.status(), StatusCode::NOT_FOUND);

    let base_payload = json!({
        "auto_submit": true,
        "indexnow_enabled": true,
        "indexnow_key": "runtime-key-123456",
        "indexnow_endpoint": format!("http://{index_addr}/indexnow"),
        "indexnow_key_location": "https://blog.test/indexnow-key.txt",
        "baidu_token": "runtime-baidu-token",
        "clear_baidu_token": false,
        "baidu_site": "https://blog.test",
        "baidu_endpoint": format!("http://{baidu_addr}/baidu"),
        "timeout_secs": 4
    });
    // Non-admin users cannot change runtime settings.
    let user_token = login(&app, "user1", "User@123456").await;
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/seo/push-config",
        Some(&user_token),
        Some(base_payload.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Validation failures are rejected before touching the stored row.
    for (field, value) in [
        ("timeout_secs", json!(1)),
        ("indexnow_endpoint", json!("ftp://invalid")),
        ("indexnow_key", json!("bad key")),
        (
            "indexnow_key_location",
            json!("https://evil.example/indexnow-key.txt"),
        ),
        ("baidu_site", json!("not a url")),
        ("baidu_endpoint", json!("file:///tmp/push")),
    ] {
        let mut bad = base_payload.clone();
        bad[field] = value;
        let (status, _) = call(
            &app,
            Method::PUT,
            "/api/admin/seo/push-config",
            Some(&admin),
            Some(bad),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "invalid runtime field should fail: {field}"
        );
    }
    let (_, still_initial) = call(
        &app,
        Method::GET,
        "/api/admin/seo/push-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(still_initial["data"]["auto_submit"], false);
    assert_eq!(still_initial["data"]["indexnow_key"], "disabled-test-key");

    let (status, updated) = call(
        &app,
        Method::PUT,
        "/api/admin/seo/push-config",
        Some(&admin),
        Some(base_payload.clone()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "runtime config update failed: {updated}"
    );
    assert_eq!(updated["data"]["auto_submit"], true);
    assert_eq!(
        updated["data"]["active_channels"],
        json!(["indexnow", "baidu"])
    );
    assert_eq!(updated["data"]["indexnow_key"], "runtime-key-123456");
    assert_eq!(updated["data"]["baidu_configured"], true);
    assert_eq!(updated["data"]["timeout_secs"], 4);
    assert!(
        updated["data"].get("baidu_token").is_none(),
        "Baidu token must never be returned"
    );
    let key_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/indexnow-key.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_response.status(), StatusCode::OK);
    let key_body = String::from_utf8(
        to_bytes(key_response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert_eq!(key_body, "runtime-key-123456");

    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();
    let (status, first) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({ "title": "运行时配置推送", "slug": "runtime-push-one", "category_id": category_id, "markdown": "热更新配置验证。", "tags": [], "status": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let first_id = first["data"]["id"].as_i64().unwrap();
    let first_logs = wait_for_push_logs(&app, first_id, 2).await;
    assert_eq!(first_logs.len(), 2);
    assert!(first_logs.iter().all(|row| row.status == "success"));
    let first_index = log.indexnow.lock().unwrap().clone();
    assert_eq!(first_index[0]["key"], "runtime-key-123456");
    assert_eq!(
        first_index[0]["urlList"],
        json!(["https://blog.test/article/runtime-push-one"])
    );
    assert_eq!(
        log.baidu.lock().unwrap()[0]["query"]["token"],
        "runtime-baidu-token"
    );

    // Disable auto-submit and both channels at runtime: the very next publish must not push.
    let mut off = base_payload.clone();
    off["auto_submit"] = json!(false);
    off["indexnow_enabled"] = json!(false);
    off["clear_baidu_token"] = json!(true);
    off["baidu_token"] = Value::Null;
    let (status, disabled) = call(
        &app,
        Method::PUT,
        "/api/admin/seo/push-config",
        Some(&admin),
        Some(off),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "disable config failed: {disabled}");
    assert_eq!(disabled["data"]["auto_submit"], false);
    assert_eq!(disabled["data"]["active_channels"], json!([]));
    assert_eq!(disabled["data"]["baidu_configured"], false);
    let key_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/indexnow-key.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(key_response.status(), StatusCode::NOT_FOUND);
    let (_, second) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({ "title": "关闭推送后发布", "slug": "runtime-push-two", "category_id": category_id, "markdown": "不应推送。", "tags": [], "status": 1 })),
    )
    .await;
    let second_id = second["data"]["id"].as_i64().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(
        seo_push_logs::Entity::find()
            .filter(seo_push_logs::Column::ArticleId.eq(second_id))
            .all(&app.db)
            .await
            .unwrap()
            .is_empty()
    );
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/admin/seo/push/{second_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Re-enable only IndexNow with a new key; no restart, next publish uses it immediately.
    let mut reenabled = base_payload.clone();
    reenabled["indexnow_key"] = json!("runtime-key-654321");
    reenabled["baidu_token"] = Value::Null;
    reenabled["clear_baidu_token"] = json!(false);
    let (status, reenabled_view) = call(
        &app,
        Method::PUT,
        "/api/admin/seo/push-config",
        Some(&admin),
        Some(reenabled),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "re-enable failed: {reenabled_view}");
    assert_eq!(
        reenabled_view["data"]["active_channels"],
        json!(["indexnow"])
    );
    assert_eq!(reenabled_view["data"]["baidu_configured"], false);
    let (status, third) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({ "title": "热更新后再次发布", "slug": "runtime-push-three", "category_id": category_id, "markdown": "只推 IndexNow。", "tags": [], "status": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let third_id = third["data"]["id"].as_i64().unwrap();
    let third_logs = wait_for_push_logs(&app, third_id, 1).await;
    assert_eq!(third_logs.len(), 1);
    assert_eq!(third_logs[0].channel, "indexnow");
    assert_eq!(third_logs[0].status, "success");
    let all_index = log.indexnow.lock().unwrap().clone();
    assert_eq!(all_index.last().unwrap()["key"], "runtime-key-654321");
    let key_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/indexnow-key.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let key_body = String::from_utf8(
        to_bytes(key_response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert_eq!(key_body, "runtime-key-654321");
}

#[derive(Clone, Default)]
struct MockIndexLog {
    bing: Arc<Mutex<Vec<Value>>>,
    google_token: Arc<Mutex<Vec<String>>>,
    google_inspect: Arc<Mutex<Vec<Value>>>,
}

async fn mock_bing_info(
    State(log): State<MockIndexLog>,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> AxumResponse {
    let url = query.get("url").cloned().unwrap_or_default();
    log.bing.lock().unwrap().push(json!(query));
    if url.contains("axum-seaorm-notes") {
        axum::Json(json!({ "DocumentSize": 0, "HttpStatus": 404 })).into_response()
    } else {
        axum::Json(json!({
            "DocumentSize": 20480,
            "HttpStatus": 200,
            "LastCrawledDate": "/Date(1766550000000)/",
            "DiscoveryDate": "/Date(1766460000000)/"
        }))
        .into_response()
    }
}

async fn mock_google_token(State(log): State<MockIndexLog>, body: String) -> AxumResponse {
    log.google_token.lock().unwrap().push(body);
    axum::Json(json!({ "access_token": "mock-google-access-token", "expires_in": 3600, "token_type": "Bearer" })).into_response()
}

async fn mock_google_inspect(
    State(log): State<MockIndexLog>,
    axum::Json(payload): axum::Json<Value>,
) -> AxumResponse {
    log.google_inspect.lock().unwrap().push(payload.clone());
    let url = payload
        .get("inspectionUrl")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if url.contains("axum-seaorm-notes") {
        axum::Json(json!({
            "inspectionResult": {
                "indexStatusResult": {
                    "verdict": "FAIL",
                    "coverageState": "URL is unknown to Google",
                    "robotsTxtState": "ALLOWED",
                    "indexingState": "INDEXING_ALLOWED"
                }
            }
        }))
        .into_response()
    } else {
        axum::Json(json!({
            "inspectionResult": {
                "indexStatusResult": {
                    "verdict": "PASS",
                    "coverageState": "Submitted and indexed",
                    "robotsTxtState": "ALLOWED",
                    "indexingState": "INDEXING_ALLOWED",
                    "lastCrawlTime": "2026-12-24T10:00:00Z"
                }
            }
        }))
        .into_response()
    }
}

#[tokio::test]
async fn article_index_checks_use_google_and_bing_apis_and_mark_baidu_manual() {
    let log = MockIndexLog::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mock_app = Router::new()
        .route("/GetUrlInfo", axum::routing::get(mock_bing_info))
        .route("/token", post(mock_google_token))
        .route("/inspect", post(mock_google_inspect))
        .with_state(log.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let private_key = "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC1yusc+SKnWzTd\nQDs/KSFHm+ocjQN8hinhTqRlJNvTKCTs3oAYgi9ynV5Yqz4vlfM/M/d/SoOnrMfW\nhqGRW8Lq3lSA+2q0+On9zd+FGY6y/Ac94perCJJhDDe3i3meWXeefPlpjmTmYffo\nZkNWS8j/nnDItUTuYgF+BU+wuwv0AE/iP04YbVP1HBqC5IsWgWgR2BPWTTOLsjE6\nxaAc1eVg/fAwqKPrzmWGNPCrshs0nGTtCJ/kJzS0Yhlof5BBgTRwQrKIHSqGt79+\nwhdbNoTl8zNA7sjqderuFn0GoUAWS52Evg0rIzZzph6UBIx7UnesGLEmDBeYhSnJ\nIxfxJmrZAgMBAAECggEAJ63dSIsmYbH6JWquI9iV33vsCwRKZQUhogBYyIzVgE7M\nVHkyK2dK9PDdVWw3HArWN47fsARzHQeM7Mmg/UmyjzIs7qQxw8Nqy0+CwJn1+CIj\ncIIDSb0Kui0BAkpqpsHvZoPvqnb+lfx/MFYVz4GmIwkRo/VQ0NlKaxe8r537+2sw\nzoyiUPvQHzVJ55haxg7DPGU1nOSyMonmf1yjaVRf7KfL7OLX8abhy2xiAHCCCYty\nOGOevFvk2ZBerWSDACVF0cs3e20AXQQCB+ygZN8qBOCLyEBn0I3aWVwrRo6b44Yf\ny9bwpCj2QIC1O6oPvclwrNaB9h+ZeQ6T0gfVPWAqmwKBgQD6M2djjGYY8lMLj8FX\ni7LCl5OR5SLv3qjirCnChjMO5JmLJQe+aK6i6cVr0TlxaszEUY0Ta33Iezty3hcn\nfp8zH/5Lfflk7Vo3xP8rJPgDYTntCdvVn21v4VWL3crXQBUg9snRvOPOpp9Ghdhx\ncFSDDtqcfcZTF6UCwsZtoufjTwKBgQC6AZtP7aj8X3RzaeTRDPMdOFQ9Ce/t4EWu\nENkTV03n1gOCwBLh1aXVIOJaXIZYcqxnArHDigTg/5nYhVJmAucNdIHDuQ0XhRT+\ntiS9NPRfLKUll+9vAxhkcVlxwCLmZWAZWuQkwQjuIeR6gP2hVO/c3FMDoqt6/aqw\nXo2SSzZlVwKBgQDepQWY2WQ1SNZLkIYdcIwHi7je+EdJqxsgctHKb39Z/mUAJFiq\nwR6+jEaI9ism2UIUZPmkUWAiGj9BrY5vL8ddSFgTN6vJe0lwHVZwPzqQT2GrpL1C\ncNeC2sM0bo7FUxo6NkJL6MnTqAROTmbYM3yRD5PL9ESaxoypU0geYfv2EwKBgDoT\n7Fm9nEkIyQSMaOy5PWO/RdY1NxwwLbGXAyCd3u5njXsS3BJ1sizk8qhCQZR2Ycxc\nNAMZIkLarD/GCR9fAqPZ3/ar3iGc5RxO5RPK6A6bkwk08obYEZKzLbltw7fqqWHh\nVmD/gPlRzdROWGM6cRamGKmG7kId2GDvdQbbwyVLAoGAX5pbXZiDgcmNhnYtNwFk\nFij8Wumz+QXVtYHEjQG4y+nJaW2dSsg8zQ0H+LeEYUYkmcTNnSNOwUdSVvLQlcsD\nKDdjS3mH65lX72MFCr8MLPiB/9yGb/gFCSIZtH78rrfLoYLXBhvJpdOThjHAK4NJ\nwzfO6AxTuFkSLLPHtqQj2rY=\n-----END PRIVATE KEY-----\n";
    let service_account = json!({
        "type": "service_account",
        "client_email": "index-check@test-project.iam.gserviceaccount.com",
        "private_key": private_key,
        "token_uri": "https://oauth2.googleapis.com/token"
    })
    .to_string();
    let seo = SeoPushConfig {
        bing_api_key: Some("bing-test-api-key".to_string()),
        bing_site_url: Some("https://blog.test".to_string()),
        google_service_account_json: Some(service_account),
        google_site_url: Some("sc-domain:blog.test".to_string()),
        bing_api_endpoint: format!("http://{addr}/GetUrlInfo"),
        google_token_endpoint: Some(format!("http://{addr}/token")),
        google_inspection_endpoint: format!("http://{addr}/inspect"),
        ..SeoPushConfig::disabled("https://blog.test")
    };
    let app = setup_with_seo_options(true, false, Some(seo)).await;
    let admin = login(&app, "hhzx", "Admin@123456").await;

    let (status, config) = call(
        &app,
        Method::GET,
        "/api/admin/seo/push-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(config["data"]["bing_configured"], true);
    assert_eq!(config["data"]["google_configured"], true);
    assert_eq!(config["data"]["bing_site_url"], "https://blog.test");
    assert_eq!(config["data"]["google_site_url"], "sc-domain:blog.test");
    assert!(config["data"].get("bing_api_key").is_none());
    assert!(config["data"].get("google_service_account_json").is_none());

    let (status, list) = call(
        &app,
        Method::GET,
        "/api/admin/seo/article-index",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "index list failed: {list}");
    assert_eq!(list["data"]["total"], 3);
    assert!(
        list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["google"]["status"] == "unchecked"
                && item["bing"]["status"] == "unchecked"
                && item["baidu"]["status"] == "unchecked")
    );

    // Article 1 is reported as indexed by both Google and Bing.
    let indexed_id = list["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["slug"] == "welcome-to-hhzx-blog")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (status, checked) = call(
        &app,
        Method::POST,
        &format!("/api/admin/seo/index-check/{indexed_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "index check failed: {checked}");
    assert_eq!(checked["data"]["google"]["status"], "indexed");
    assert_eq!(checked["data"]["bing"]["status"], "indexed");
    assert_eq!(checked["data"]["baidu"]["status"], "unsupported");
    assert!(
        checked["data"]["baidu"]["detail"]
            .as_str()
            .unwrap()
            .contains("百度未提供公开的 URL 收录状态查询 API")
    );
    assert!(
        checked["data"]["google"]["detail"]
            .as_str()
            .unwrap()
            .contains("Submitted and indexed")
    );
    assert!(
        checked["data"]["bing"]["detail"]
            .as_str()
            .unwrap()
            .contains("20480")
    );
    assert!(checked["data"]["last_checked_at"].is_string());
    let bing_queries = log.bing.lock().unwrap().clone();
    assert_eq!(bing_queries[0]["apikey"], "bing-test-api-key");
    assert_eq!(bing_queries[0]["siteUrl"], "https://blog.test");
    assert_eq!(
        bing_queries[0]["url"],
        "https://blog.test/article/welcome-to-hhzx-blog"
    );
    let token_requests = log.google_token.lock().unwrap().clone();
    assert!(
        token_requests[0]
            .contains("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer")
    );
    assert!(token_requests[0].contains("&assertion="));
    let inspect_requests = log.google_inspect.lock().unwrap().clone();
    assert_eq!(
        inspect_requests[0]["inspectionUrl"],
        "https://blog.test/article/welcome-to-hhzx-blog"
    );
    assert_eq!(inspect_requests[0]["siteUrl"], "sc-domain:blog.test");

    // Article 2 is reported as not indexed by both engines.
    let axum_id = list["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["slug"] == "axum-seaorm-notes")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (status, missing) = call(
        &app,
        Method::POST,
        &format!("/api/admin/seo/index-check/{axum_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "second index check failed: {missing}"
    );
    assert_eq!(missing["data"]["google"]["status"], "not_indexed");
    assert_eq!(missing["data"]["bing"]["status"], "not_indexed");
    assert!(
        missing["data"]["google"]["detail"]
            .as_str()
            .unwrap()
            .contains("URL is unknown to Google")
    );
    // Google OAuth token is cached across checks.
    assert_eq!(log.google_token.lock().unwrap().len(), 1);
    assert_eq!(log.google_inspect.lock().unwrap().len(), 2);

    let (_, persisted) = call(
        &app,
        Method::GET,
        "/api/admin/seo/article-index?keyword=axum",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(persisted["data"]["total"], 1);
    assert_eq!(
        persisted["data"]["items"][0]["google"]["status"],
        "not_indexed"
    );
    assert_eq!(
        persisted["data"]["items"][0]["bing"]["status"],
        "not_indexed"
    );

    // Permissions: non-admin users cannot list or trigger index checks.
    let user = login(&app, "user1", "User@123456").await;
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/seo/article-index",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/admin/seo/index-check/{indexed_id}"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Drafts cannot be checked.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/seo/index-check/4",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Invalid credentials payloads are rejected, and clearing credentials disables automated checks.
    let base_update = json!({
        "auto_submit": false, "indexnow_enabled": false, "timeout_secs": 8,
        "bing_site_url": "https://blog.test", "google_site_url": "sc-domain:blog.test"
    });
    let mut bad_google = base_update.clone();
    bad_google["google_service_account_json"] = json!("{\"type\":\"service_account\"}");
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/seo/push-config",
        Some(&admin),
        Some(bad_google),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let mut cleared = base_update;
    cleared["clear_bing_api_key"] = json!(true);
    cleared["clear_google_service_account"] = json!(true);
    let (status, cleared_view) = call(
        &app,
        Method::PUT,
        "/api/admin/seo/push-config",
        Some(&admin),
        Some(cleared),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "clear credentials failed: {cleared_view}"
    );
    assert_eq!(cleared_view["data"]["bing_configured"], false);
    assert_eq!(cleared_view["data"]["google_configured"], false);
    let (_, unconfigured) = call(
        &app,
        Method::POST,
        &format!("/api/admin/seo/index-check/{indexed_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(unconfigured["data"]["google"]["status"], "unconfigured");
    assert_eq!(unconfigured["data"]["bing"]["status"], "unconfigured");
    assert_eq!(unconfigured["data"]["baidu"]["status"], "unsupported");
}

#[tokio::test]
async fn unified_public_ssr_is_paginated_injects_spa_takeover_and_returns_real_404s() {
    let spa_path = std::env::temp_dir().join(format!(
        "hhzx_spa_shell_test_{}_{}.html",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::write(
        &spa_path,
        "<!doctype html><html><head><link rel=\"stylesheet\" href=\"/assets/app-test.css\"><script type=\"module\" src=\"/assets/app-test.js\"></script></head><body><div id=\"app\"></div></body></html>",
    )
    .unwrap();
    let spa_for_config = spa_path.clone();
    let app = setup_with_config(true, false, None, None, move |config| {
        config.spa_index_file = Some(spa_for_config);
    })
    .await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();
    for index in 1..=8 {
        let (status, created) = call(
            &app,
            Method::POST,
            "/api/admin/articles",
            Some(&admin),
            Some(json!({
                "title": format!("分页测试文章 {index:02}"),
                "slug": format!("pagination-ssr-{index:02}"),
                "category_id": category_id,
                "markdown": "分页与统一 SSR 验证正文。",
                "tags": [],
                "status": 1
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "create pagination article: {created}"
        );
    }

    let (status, first) = fetch_page(&app, "/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(first.contains("<div id=\"ssr-shell\">"));
    assert!(first.contains("<div id=\"app\"></div>"));
    assert!(first.contains("/assets/app-test.js"));
    assert!(first.contains("/assets/app-test.css"));
    assert!(first.contains("分页测试文章 08"));
    assert!(first.contains("rel=\"next\" href=\"https://blog.test/?page=2\""));
    assert!(first.contains("href=\"/?page=2\""));
    assert!(
        !first.contains("欢迎来到 Hhzx Blog</a>"),
        "oldest seeded article belongs on page 2"
    );

    let (status, second) = fetch_page(&app, "/?page=2").await;
    assert_eq!(status, StatusCode::OK);
    assert!(second.contains("<title>Hhzx Blog - 第 2 页</title>"));
    assert!(second.contains("欢迎来到 Hhzx Blog"));
    assert!(second.contains("<link rel=\"canonical\" href=\"https://blog.test/?page=2\">"));
    assert!(second.contains("<link rel=\"prev\" href=\"https://blog.test/\">"));
    assert!(second.contains("第 2 / 2 页 · 共 11 条"));
    assert!(second.contains("href=\"/\">上一页</a>"));

    let (status, article_page) = fetch_page(&app, "/article/welcome-to-hhzx-blog").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        article_page.contains("<div id=\"ssr-shell\">")
            && article_page.contains("/assets/app-test.js")
    );
    assert!(article_page.contains("欢迎来到 Hhzx Blog"));
    assert!(article_page.contains("<article>"));

    for uri in [
        "/article/no-such-article",
        "/category/999999",
        "/tag/999999",
        "/author/999999",
        "/?page=99",
    ] {
        let (status, body) = fetch_page(&app, uri).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "{uri} must be a real HTTP 404 for every visitor"
        );
        assert!(body.contains("noindex"));
        assert!(
            body.contains("<div id=\"app\"></div>") && body.contains("/assets/app-test.js"),
            "404 must still allow SPA takeover"
        );
    }

    let (status, archive) = fetch_page(&app, "/archive").await;
    assert_eq!(status, StatusCode::OK);
    assert!(archive.contains("分页测试文章 01") && archive.contains("id=\"ssr-shell\""));
    let (status, timeline) = fetch_page(&app, "/timeline").await;
    assert_eq!(status, StatusCode::OK);
    assert!(timeline.contains("<title>时间线 - Hhzx Blog</title>"));
    let _ = std::fs::remove_file(&spa_path);
}

#[tokio::test]
async fn notification_jobs_are_durable_deduplicated_and_reclaimed_after_stale_processing() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions",
        None,
        Some(json!({ "email": "reader@example.com", "name": "队列读者" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let confirm_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq("reader@example.com"))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let token = token_after(&confirm_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions/confirm",
        None,
        Some(json!({ "token": token })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();
    let (status, created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({
            "title": "持久化通知测试", "slug": "durable-notification-job", "category_id": category_id,
            "markdown": "发布后应只写入持久化任务队列。", "tags": [], "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create failed: {created}");
    let article_id = created["data"]["id"].as_i64().unwrap();
    let jobs_before = notification_jobs::Entity::find()
        .all(&app.db)
        .await
        .unwrap();
    assert!(
        jobs_before
            .iter()
            .any(|job| job.kind == "subscriber_article" && job.status == "pending")
    );
    let outbox_before = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq("reader@example.com"))
        .all(&app.db)
        .await
        .unwrap();
    assert!(
        !outbox_before
            .iter()
            .any(|mail| mail.subject.contains("新文章")),
        "SMTP work must wait for the worker, not run in the request"
    );

    let (processed, emails) = jobs::run_worker_tick(&app.state).await.unwrap();
    assert_eq!(processed, 1);
    assert_eq!(emails, 0);
    let done = notification_jobs::Entity::find()
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.status, "done");
    assert_eq!(done.attempts, 1);
    let outbox_after = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq("reader@example.com"))
        .all(&app.db)
        .await
        .unwrap();
    assert!(
        outbox_after
            .iter()
            .any(|mail| mail.subject.contains("新文章"))
    );

    // Enqueueing the same article revision again is deduplicated.
    let article_row = article::Entity::find_by_id(article_id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    jobs::enqueue_subscriber_article(&app.state, &article_row)
        .await
        .unwrap();
    jobs::enqueue_subscriber_article(&app.state, &article_row)
        .await
        .unwrap();
    assert_eq!(
        notification_jobs::Entity::find()
            .all(&app.db)
            .await
            .unwrap()
            .len(),
        1
    );

    // Simulate a crash while processing: stale processing jobs are reclaimed and executed.
    let mut stale: notification_jobs::ActiveModel = done.into_active_model();
    stale.status = Set("processing".to_string());
    stale.attempts = Set(0);
    stale.updated_at = Set(Some(
        chrono::Utc::now().naive_utc() - chrono::Duration::minutes(30),
    ));
    stale.update(&app.db).await.unwrap();
    let (processed, _) = jobs::run_worker_tick(&app.state).await.unwrap();
    assert_eq!(processed, 1);
    let reclaimed = notification_jobs::Entity::find()
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reclaimed.status, "done");
}

#[tokio::test]
async fn due_email_retry_backs_off_and_respects_max_attempts() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let smtp = SmtpConfig {
        host: "127.0.0.1".to_string(),
        port,
        username: None,
        password: None,
        from: "Hhzx Blog <noreply@example.com>".to_string(),
        starttls: true,
    };
    let app = setup_with_full_options(true, false, None, Some(smtp)).await;
    let failed = email_outbox::ActiveModel {
        id: sea_orm::NotSet,
        to_email: Set("retry-loop@example.com".to_string()),
        subject: Set("Automatic retry test".to_string()),
        body_text: Set("body".to_string()),
        body_html: Set(None),
        status: Set("failed".to_string()),
        error: Set(Some("initial failure".to_string())),
        created_at: Set(Some(chrono::Utc::now().naive_utc())),
        attempts: Set(0),
        max_attempts: Set(2),
        next_attempt_at: Set(None),
        last_attempt_at: Set(None),
        bounced_at: Set(None),
    }
    .insert(&app.db)
    .await
    .unwrap();

    assert_eq!(mail::retry_due_emails(&app.state, 10).await.unwrap(), 1);
    let first = email_outbox::Entity::find_by_id(failed.id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.status, "failed");
    assert_eq!(first.attempts, 1);
    assert!(
        first.next_attempt_at.is_some(),
        "backoff should schedule the next attempt in the future"
    );
    assert_eq!(
        mail::retry_due_emails(&app.state, 10).await.unwrap(),
        0,
        "row is not due yet"
    );

    let mut due = first.into_active_model();
    due.next_attempt_at = Set(Some(
        chrono::Utc::now().naive_utc() - chrono::Duration::minutes(1),
    ));
    due.update(&app.db).await.unwrap();
    assert_eq!(mail::retry_due_emails(&app.state, 10).await.unwrap(), 1);
    let exhausted = email_outbox::Entity::find_by_id(failed.id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(exhausted.attempts, 2);
    assert_eq!(exhausted.status, "failed");
    assert!(
        exhausted.next_attempt_at.is_none(),
        "max attempts reached; no further backoff"
    );
    assert_eq!(mail::retry_due_emails(&app.state, 10).await.unwrap(), 0);
}

#[derive(Clone, Default)]
struct MockBackupLog {
    requests: Arc<Mutex<Vec<Value>>>,
}

async fn mock_backup_put(
    State(log): State<MockBackupLog>,
    uri: axum::http::Uri,
    headers: axum::http::HeaderMap,
    body: String,
) -> AxumResponse {
    let payload: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    log.requests.lock().unwrap().push(json!({
        "path": uri.path(),
        "authorization": headers.get("authorization").and_then(|value| value.to_str().ok()),
        "payload": payload,
    }));
    StatusCode::CREATED.into_response()
}

#[tokio::test]
async fn offsite_backup_uploads_versioned_json_and_respects_schedule() {
    let log = MockBackupLog::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let mock = Router::new()
        .route("/backup/{filename}", put(mock_backup_put))
        .with_state(log.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock).await;
    });
    let url = format!("http://{address}/backup/{{filename}}");
    let app = setup_with_config(true, false, None, None, move |config| {
        config.backup_remote_url = Some(url);
        config.backup_remote_token = Some("offsite-secret".to_string());
        config.backup_interval_hours = 24;
    })
    .await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (status, result) = call(
        &app,
        Method::POST,
        "/api/admin/backup/offsite",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "offsite backup failed: {result}");
    assert!(result["data"]["bytes"].as_u64().unwrap() > 100);
    assert!(
        result["data"]["url"]
            .as_str()
            .unwrap()
            .contains("hhzx-blog-backup-")
    );
    let requests = log.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]["path"]
            .as_str()
            .unwrap()
            .starts_with("/backup/hhzx-blog-backup-")
    );
    assert_eq!(requests[0]["authorization"], "Bearer offsite-secret");
    assert_eq!(requests[0]["payload"]["version"], 1);
    assert_eq!(
        requests[0]["payload"]["articles"].as_array().unwrap().len(),
        4
    );
    assert!(requests[0]["payload"]["settings"]["site_name"].is_string());
    assert!(
        offsite_backup::run_if_due(&app.state)
            .await
            .unwrap()
            .is_none(),
        "recently uploaded backup should not repeat"
    );
}

#[tokio::test]
async fn prometheus_metrics_are_exposed_and_optional_token_is_enforced() {
    let app = setup().await;
    let (status, body) = fetch_page(&app, "/metrics").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("hhzx_http_requests_total"));
    assert!(body.contains("hhzx_published_articles 3"));
    assert!(body.contains("hhzx_email_outbox_failed 0"));
    assert!(body.contains("hhzx_notification_jobs_pending 0"));

    let protected = setup_with_config(true, false, None, None, |config| {
        config.metrics_token = Some("metrics-secret".to_string());
    })
    .await;
    let response = protected
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = protected
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .header("authorization", "Bearer metrics-secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

async fn public_search(app: &TestApp, keyword: &str) -> Vec<String> {
    let encoded = keyword
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect::<String>();
    let (status, response) = call(
        app,
        Method::GET,
        &format!("/api/articles?size=50&keyword={encoded}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "search failed: {response}");
    response["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["title"].as_str().map(ToOwned::to_owned))
        .collect()
}

#[tokio::test]
async fn fts5_search_index_tracks_article_updates_deletes_and_falls_back_gracefully() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();
    let title = "全文索引测试：星云量子";
    let (status, created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({
            "title": title,
            "slug": "fts5-search-index-test",
            "category_id": category_id,
            "markdown": "这里包含独特关键词：紫色闪电与星河索引。另有英文 NebulaQuantumToken。",
            "tags": ["检索标签"],
            "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create article failed: {created}");
    let article_id = created["data"]["id"].as_i64().unwrap();

    // Three+ character Chinese and ASCII queries use the FTS5 index.
    let indexed = search::search_article_ids(&app.db, "紫色闪电")
        .await
        .unwrap();
    assert!(
        indexed
            .as_ref()
            .is_some_and(|ids| ids.contains(&article_id)),
        "FTS5 should return the new article: {indexed:?}"
    );
    assert!(
        public_search(&app, "紫色闪电")
            .await
            .contains(&title.to_string())
    );
    assert!(
        public_search(&app, "NebulaQuantumToken")
            .await
            .contains(&title.to_string())
    );
    // Two-character CJK terms are below trigram length and intentionally use the LIKE fallback.
    assert_eq!(
        search::search_article_ids(&app.db, "星云").await.unwrap(),
        None
    );
    assert!(
        public_search(&app, "星云")
            .await
            .contains(&title.to_string())
    );
    // Quotes are valid content for the quoted FTS5 query and must not cause a syntax error/500.
    assert!(search::search_article_ids(&app.db, "\"紫色").await.is_ok());

    // Updating indexed columns refreshes FTS5 through the trigger.
    let (status, updated) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin),
        Some(json!({
            "title": title,
            "slug": "fts5-search-index-test",
            "category_id": category_id,
            "markdown": "更新后的独特关键词：翡翠彗星与蓝色潮汐。",
            "tags": ["检索标签"],
            "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "update article failed: {updated}");
    let old_ids = search::search_article_ids(&app.db, "紫色闪电")
        .await
        .unwrap()
        .unwrap_or_default();
    assert!(
        !old_ids.contains(&article_id),
        "old content must be removed from FTS5"
    );
    let new_ids = search::search_article_ids(&app.db, "翡翠彗星")
        .await
        .unwrap()
        .unwrap_or_default();
    assert!(new_ids.contains(&article_id));
    assert!(
        !public_search(&app, "紫色闪电")
            .await
            .contains(&title.to_string())
    );
    assert!(
        public_search(&app, "翡翠彗星")
            .await
            .contains(&title.to_string())
    );

    // Soft delete is filtered by the public query; a physical delete removes the FTS row via trigger.
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !public_search(&app, "翡翠彗星")
            .await
            .contains(&title.to_string())
    );
    article::Entity::delete_by_id(article_id)
        .exec(&app.db)
        .await
        .unwrap();
    let after_delete = search::search_article_ids(&app.db, "翡翠彗星")
        .await
        .unwrap()
        .unwrap_or_default();
    assert!(
        !after_delete.contains(&article_id),
        "delete trigger must remove the FTS5 row"
    );

    // If the FTS table is unavailable, the service reports None and public search still works via LIKE.
    app.db
        .execute_unprepared("DROP TRIGGER IF EXISTS article_fts_ai; DROP TRIGGER IF EXISTS article_fts_ad; DROP TRIGGER IF EXISTS article_fts_au; DROP TABLE IF EXISTS article_fts;")
        .await
        .unwrap();
    assert_eq!(
        search::search_article_ids(&app.db, "紫色闪电")
            .await
            .unwrap(),
        None
    );
    assert!(
        public_search(&app, "Axum")
            .await
            .iter()
            .any(|item| item.contains("Axum"))
    );
}

#[derive(Clone, Default)]
struct MockSyncLog {
    requests: Arc<Mutex<Vec<Value>>>,
}

async fn sync_mock_token(
    State(log): State<MockSyncLog>,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> AxumResponse {
    log.requests
        .lock()
        .unwrap()
        .push(json!({ "kind": "token", "query": query }));
    axum::Json(json!({ "access_token": "mock-access-token", "expires_in": 7200 })).into_response()
}

async fn sync_mock_material(
    State(log): State<MockSyncLog>,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> AxumResponse {
    log.requests
        .lock()
        .unwrap()
        .push(json!({ "kind": "material", "query": query }));
    axum::Json(json!({ "media_id": "uploaded-cover-media", "url": "http://mock/cover" }))
        .into_response()
}

async fn sync_mock_draft_add(
    State(log): State<MockSyncLog>,
    axum::Json(body): axum::Json<Value>,
) -> AxumResponse {
    log.requests
        .lock()
        .unwrap()
        .push(json!({ "kind": "draft_add", "body": body }));
    axum::Json(json!({ "media_id": "draft-media-123" })).into_response()
}

async fn sync_mock_draft_update(
    State(log): State<MockSyncLog>,
    axum::Json(body): axum::Json<Value>,
) -> AxumResponse {
    log.requests
        .lock()
        .unwrap()
        .push(json!({ "kind": "draft_update", "body": body }));
    axum::Json(json!({ "errcode": 0, "errmsg": "ok" })).into_response()
}

async fn sync_mock_webhook(
    State(log): State<MockSyncLog>,
    headers: axum::http::HeaderMap,
    axum::Json(body): axum::Json<Value>,
) -> AxumResponse {
    log.requests.lock().unwrap().push(json!({
        "kind": "webhook",
        "authorization": headers.get("authorization").and_then(|value| value.to_str().ok()),
        "signature": headers.get("x-hhzx-signature").and_then(|value| value.to_str().ok()),
        "event": headers.get("x-hhzx-event").and_then(|value| value.to_str().ok()),
        "body": body,
    }));
    axum::Json(json!({ "id": "remote-42", "url": "https://remote.example/p/42" })).into_response()
}

async fn wait_for_sync_status(app: &TestApp, admin: &str, article_id: i64, total: usize) -> Value {
    let mut logs = json!({});
    for _ in 0..30 {
        jobs::run_worker_tick(&app.state).await.unwrap();
        let (_, current) = call(
            app,
            Method::GET,
            &format!("/api/admin/sync/logs?article_id={article_id}"),
            Some(admin),
            None,
        )
        .await;
        logs = current;
        let items = logs["data"]["items"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if items.len() >= total
            && items
                .iter()
                .take(total)
                .all(|item| item["status"] == "success")
        {
            return logs;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("sync logs did not reach {total} successful entries: {logs}");
}

#[tokio::test]
async fn content_sync_wechat_draft_and_signed_webhook_are_automatic_retryable_and_masked() {
    let log = MockSyncLog::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let mock = Router::new()
        .route("/cgi-bin/token", get(sync_mock_token))
        .route("/cgi-bin/material/add_material", post(sync_mock_material))
        .route("/cgi-bin/draft/add", post(sync_mock_draft_add))
        .route("/cgi-bin/draft/update", post(sync_mock_draft_update))
        .route("/hook", post(sync_mock_webhook))
        .with_state(log.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock).await;
    });
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let user_token = login(&app, "user1", "User@123456").await;
    let (status, forbidden) = call(
        &app,
        Method::GET,
        "/api/admin/sync/targets",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "normal user must not manage sync targets: {forbidden}"
    );

    let (status, wechat) = call(
        &app,
        Method::POST,
        "/api/admin/sync/targets",
        Some(&admin),
        Some(json!({
            "name": "测试公众号", "platform": "wechat_mp", "enabled": true,
            "app_id": "wx-test-appid", "app_secret": "wx-test-secret-value",
            "default_thumb_media_id": "default-thumb-001", "author": "测试作者",
            "api_base": format!("http://{address}"), "timeout_secs": 5
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create wechat target failed: {wechat}"
    );
    let wechat_id = wechat["data"]["id"].as_i64().unwrap();
    assert_eq!(wechat["data"]["app_secret_configured"], true);
    assert!(wechat["data"].get("app_secret").is_none());
    assert!(!wechat.to_string().contains("wx-test-secret-value"));

    let (status, webhook) = call(
        &app,
        Method::POST,
        "/api/admin/sync/targets",
        Some(&admin),
        Some(json!({
            "name": "测试 Webhook", "platform": "webhook", "enabled": true,
            "url": format!("http://{address}/hook"), "token": "hook-token-value",
            "secret": "hook-secret-value", "timeout_secs": 5
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create webhook target failed: {webhook}"
    );
    let webhook_id = webhook["data"]["id"].as_i64().unwrap();
    assert_eq!(webhook["data"]["token_configured"], true);
    assert_eq!(webhook["data"]["secret_configured"], true);
    assert!(
        !webhook.to_string().contains("hook-token-value")
            && !webhook.to_string().contains("hook-secret-value")
    );

    let (status, tested) = call(
        &app,
        Method::POST,
        &format!("/api/admin/sync/targets/{wechat_id}/test"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "wechat test failed: {tested}");
    let (status, tested) = call(
        &app,
        Method::POST,
        &format!("/api/admin/sync/targets/{webhook_id}/test"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "webhook test failed: {tested}");

    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();
    let (status, created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&admin),
        Some(json!({
            "title": "自动同步测试：公众号与 Webhook", "slug": "content-sync-test",
            "category_id": category_id,
            "markdown": "正文包含**格式**和图片：\n\n![封面](/uploads/demo.png)",
            "tags": ["同步"], "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create article failed: {created}");
    let article_id = created["data"]["id"].as_i64().unwrap();
    let (status, pending) = call(
        &app,
        Method::GET,
        &format!("/api/admin/sync/logs?article_id={article_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pending["data"]["total"], 2);
    assert!(
        pending["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["status"] == "pending")
    );

    let logs = wait_for_sync_status(&app, &admin, article_id, 2).await;
    let items = logs["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let wechat_log = items
        .iter()
        .find(|item| item["platform"] == "wechat_mp")
        .unwrap();
    assert_eq!(wechat_log["remote_id"], "draft-media-123");
    let webhook_log = items
        .iter()
        .find(|item| item["platform"] == "webhook")
        .unwrap();
    assert_eq!(webhook_log["remote_id"], "remote-42");
    assert_eq!(webhook_log["remote_url"], "https://remote.example/p/42");

    let requests = log.requests.lock().unwrap().clone();
    assert!(
        requests
            .iter()
            .any(|item| item["kind"] == "token" && item["query"]["appid"] == "wx-test-appid")
    );
    let draft = requests
        .iter()
        .find(|item| item["kind"] == "draft_add")
        .unwrap();
    let article_payload = &draft["body"]["articles"][0];
    assert_eq!(article_payload["title"], "自动同步测试：公众号与 Webhook");
    assert_eq!(article_payload["author"], "测试作者");
    assert_eq!(article_payload["thumb_media_id"], "default-thumb-001");
    assert!(
        article_payload["content"]
            .as_str()
            .unwrap()
            .contains("https://blog.test/uploads/demo.png")
    );
    assert_eq!(
        article_payload["content_source_url"],
        "https://blog.test/article/content-sync-test"
    );
    let hook = requests
        .iter()
        .find(|item| item["kind"] == "webhook" && item["event"] == "article.published")
        .unwrap();
    assert_eq!(hook["authorization"], "Bearer hook-token-value");
    assert!(hook["signature"].as_str().unwrap().starts_with("sha256="));
    assert_eq!(hook["body"]["event"], "article.published");
    assert_eq!(
        hook["body"]["article"]["title"],
        "自动同步测试：公众号与 Webhook"
    );
    assert!(
        hook["body"]["article"]["html"]
            .as_str()
            .unwrap()
            .contains("https://blog.test/uploads/demo.png")
    );

    let (status, updated) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/articles/{article_id}"),
        Some(&admin),
        Some(json!({
            "title": "自动同步测试：更新后的标题", "slug": "content-sync-test",
            "category_id": category_id, "markdown": "更新后的正文内容。",
            "tags": ["同步"], "status": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "update failed: {updated}");
    let updated_logs = wait_for_sync_status(&app, &admin, article_id, 4).await;
    assert_eq!(updated_logs["data"]["total"], 4);
    let requests = log.requests.lock().unwrap().clone();
    assert!(requests.iter().any(
        |item| item["kind"] == "draft_update" && item["body"]["media_id"] == "draft-media-123"
    ));
    assert_eq!(
        requests
            .iter()
            .filter(|item| item["kind"] == "draft_add")
            .count(),
        1,
        "must reuse existing draft"
    );

    let (status, manual) = call(
        &app,
        Method::POST,
        &format!("/api/admin/sync/articles/{article_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "manual sync failed: {manual}");
    assert_eq!(manual["data"]["queued"], 2);
    let final_logs = wait_for_sync_status(&app, &admin, article_id, 6).await;
    assert!(final_logs["data"]["total"].as_u64().unwrap() >= 6);
    let (status, edited) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/sync/targets/{webhook_id}"),
        Some(&admin),
        Some(json!({ "name": "测试 Webhook（改名）", "enabled": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "edit target failed: {edited}");
    assert_eq!(edited["data"]["token_configured"], true);
    assert_eq!(edited["data"]["secret_configured"], true);
    assert_eq!(edited["data"]["url"], format!("http://{address}/hook"));
}

#[tokio::test]
async fn managed_mailboxes_support_auto_assignment_and_admin_lifecycle() {
    use hhzx_blog_api::entity::mailboxes;

    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;

    // Fresh deployments default to auto-assignment, and demo users already have their mailbox.
    let (status, policy_body) = call(&app, Method::GET, "/api/mailboxes/policy", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(policy_body["data"]["domain"], "hhzx.local");
    assert_eq!(policy_body["data"]["auto_assign"], true);
    let (status, admin_me) = call(&app, Method::GET, "/api/auth/me", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(admin_me["data"]["mailbox"]["address"], "hhzx@hhzx.local");
    assert_eq!(admin_me["data"]["mailbox"]["source"], "auto");
    assert!(admin_me["data"]["mailbox"].get("notes").is_none());
    let (status, own_mailbox) =
        call(&app, Method::GET, "/api/mailboxes/me", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(own_mailbox["data"]["address"], "hhzx@hhzx.local");

    // Ordinary users can see their own address but cannot use the admin mailbox API.
    let user_token = login(&app, "user1", "User@123456").await;
    for (method, uri) in [
        (Method::GET, "/api/admin/mailboxes"),
        (Method::GET, "/api/admin/mailboxes/stats"),
        (Method::GET, "/api/admin/mailboxes/config"),
    ] {
        let (status, _) = call(&app, method, uri, Some(&user_token), None).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "{uri} should require mailbox:manage"
        );
    }
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&user_token),
        Some(json!({ "local_part": "forbidden" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/config",
        Some(&user_token),
        Some(json!({ "domain": "evil.example", "auto_assign": true })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, Method::GET, "/api/admin/mailboxes", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Runtime policy updates are normalized, persisted and immediately visible to registration.
    let (status, configured) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/config",
        Some(&admin),
        Some(json!({ "domain": " Mail.Example.Test ", "auto_assign": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "config update failed: {configured}");
    assert_eq!(configured["data"]["domain"], "mail.example.test");
    assert_eq!(configured["data"]["auto_assign"], false);
    let (_, public_policy) = call(&app, Method::GET, "/api/mailboxes/policy", None, None).await;
    assert_eq!(public_policy["data"]["domain"], "mail.example.test");
    assert_eq!(public_policy["data"]["auto_assign"], false);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/config",
        Some(&admin),
        Some(json!({ "domain": "not a domain", "auto_assign": true })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, unchanged_policy) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(unchanged_policy["data"]["domain"], "mail.example.test");

    // With auto-assignment disabled a contact email is required and no mailbox is allocated.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({ "username": "nomail", "password": "NoMail@123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, legacy) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({
            "username": "legacy", "email": "legacy@example.com",
            "password": "Legacy@123456", "nickname": "旧用户"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "legacy registration failed: {legacy}"
    );
    assert!(legacy["data"]["mailbox"].is_null());
    let legacy_id = legacy["data"]["user"]["id"].as_i64().unwrap();
    assert!(
        mailboxes::Entity::find()
            .filter(mailboxes::Column::UserId.eq(legacy_id))
            .one(&app.db)
            .await
            .unwrap()
            .is_none()
    );
    // The contact email keeps working for login when no managed mailbox is involved.
    let _ = login(&app, "legacy@example.com", "Legacy@123456").await;

    // Admins can create a fully custom address that is not bound to any user.
    let (status, ops) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({
            "address": "Ops@Other.Test", "display_name": "运维团队", "notes": "共享邮箱"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create mailbox failed: {ops}");
    assert_eq!(ops["data"]["address"], "ops@other.test");
    assert_eq!(ops["data"]["local_part"], "ops");
    assert_eq!(ops["data"]["domain"], "other.test");
    assert!(ops["data"]["user_id"].is_null());
    assert!(ops["data"]["owner_username"].is_null());
    assert_eq!(ops["data"]["display_name"], "运维团队");
    assert_eq!(ops["data"]["notes"], "共享邮箱");
    assert_eq!(ops["data"]["status"], "active");
    assert_eq!(ops["data"]["source"], "admin");
    let ops_id = ops["data"]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "ops@other.test" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    // A managed mailbox address also cannot be claimed as a new account's contact email.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({
            "username": "intruder", "email": "ops@other.test", "password": "Intruder@123456"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/users/{legacy_id}"),
        Some(&admin),
        Some(json!({ "nickname": "旧用户", "email": "ops@other.test" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    // A plain local part uses the currently configured default domain.
    let (status, support) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "local_part": "Support" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create support failed: {support}");
    assert_eq!(support["data"]["address"], "support@mail.example.test");
    assert!(support["data"]["user_id"].is_null());
    let support_id = support["data"]["id"].as_i64().unwrap();

    // Omitting the address derives one from the bound user's username and fills in the nickname.
    let (status, generated) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "user_id": legacy_id })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create bound mailbox failed: {generated}"
    );
    assert_eq!(generated["data"]["address"], "legacy@mail.example.test");
    assert_eq!(generated["data"]["user_id"], legacy_id);
    assert_eq!(generated["data"]["owner_username"], "legacy");
    assert_eq!(generated["data"]["display_name"], "旧用户");
    let generated_id = generated["data"]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "legacy-extra", "user_id": legacy_id })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "one user may own only one managed mailbox"
    );

    // Updating only status keeps the binding; disabling the mailbox blocks mailbox-address login
    // but never locks the user out of username/contact-email login.
    let (status, disabled) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{generated_id}"),
        Some(&admin),
        Some(json!({ "status": "disabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "disable mailbox failed: {disabled}");
    assert_eq!(disabled["data"]["status"], "disabled");
    assert_eq!(disabled["data"]["user_id"], legacy_id);
    assert_eq!(disabled["data"]["address"], "legacy@mail.example.test");
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "legacy@mail.example.test", "password": "Legacy@123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let _ = login(&app, "legacy", "Legacy@123456").await;

    // Explicit null unbinds. A mailbox cannot be bound to a user who already owns another one.
    let (status, ops_conflict) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{ops_id}"),
        Some(&admin),
        Some(json!({ "user_id": legacy_id })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "double binding should fail: {ops_conflict}"
    );
    let (status, generated_unbound) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{generated_id}"),
        Some(&admin),
        Some(json!({ "user_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "unbind failed: {generated_unbound}");
    assert!(generated_unbound["data"]["user_id"].is_null());
    assert_eq!(generated_unbound["data"]["status"], "disabled");
    assert_eq!(
        generated_unbound["data"]["address"],
        "legacy@mail.example.test"
    );
    let (status, support_bound) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{support_id}"),
        Some(&admin),
        Some(json!({ "user_id": legacy_id, "display_name": "客服邮箱" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bind failed: {support_bound}");
    assert_eq!(
        support_bound["data"]["address"],
        "support@mail.example.test"
    );
    assert_eq!(support_bound["data"]["user_id"], legacy_id);
    assert_eq!(support_bound["data"]["display_name"], "客服邮箱");

    // A mailbox cannot shadow a different account's contact email.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "legacy@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Turn auto-assignment back on with another domain. Existing addresses stay unchanged.
    let (status, configured) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/config",
        Some(&admin),
        Some(json!({ "domain": "NEW.Example.Test", "auto_assign": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(configured["data"]["domain"], "new.example.test");
    assert_eq!(configured["data"]["auto_assign"], true);

    // Registration without a contact email succeeds because a mailbox is allocated atomically.
    let (status, alice) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({ "username": "alice", "password": "Alice@123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "alice registration failed: {alice}");
    assert!(alice["data"]["user"]["email"].is_null());
    assert_eq!(
        alice["data"]["mailbox"]["address"],
        "alice@new.example.test"
    );
    assert_eq!(alice["data"]["mailbox"]["source"], "auto");
    assert_eq!(alice["data"]["mailbox"]["status"], "active");
    assert_eq!(alice["data"]["mailbox"]["domain"], "new.example.test");
    assert_eq!(alice["data"]["mailbox"]["display_name"], "新朋友");
    assert!(alice["data"]["mailbox"].get("notes").is_none());
    let alice_id = alice["data"]["user"]["id"].as_i64().unwrap();
    let alice_mailbox_id = alice["data"]["mailbox"]["id"].as_i64().unwrap();
    let alice_token = alice["data"]["token"].as_str().unwrap().to_string();
    // Alice has no contact email, so her only mailbox cannot be unbound or deleted.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{alice_mailbox_id}"),
        Some(&admin),
        Some(json!({ "user_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/mailboxes/{alice_mailbox_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, alice_me) = call(&app, Method::GET, "/api/auth/me", Some(&alice_token), None).await;
    assert_eq!(
        alice_me["data"]["mailbox"]["address"],
        "alice@new.example.test"
    );
    let (_, alice_mailbox) = call(
        &app,
        Method::GET,
        "/api/mailboxes/me",
        Some(&alice_token),
        None,
    )
    .await;
    assert_eq!(alice_mailbox["data"]["address"], "alice@new.example.test");
    // The assigned address is a real login identifier; its case is normalized.
    let _ = login(&app, "Alice@NEW.example.test", "Alice@123456").await;
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "alice@new.example.test", "password": "WrongPass@123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // No verification message is sent to a mailbox address that has no external delivery channel.
    assert!(
        email_outbox::Entity::find()
            .filter(email_outbox::Column::ToEmail.eq("alice@new.example.test"))
            .one(&app.db)
            .await
            .unwrap()
            .is_none()
    );

    // Existing addresses are collisions for new registrations, which get a numeric suffix.
    let (status, reserved) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "alice2" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "reserve mailbox failed: {reserved}");
    assert_eq!(reserved["data"]["address"], "alice2@new.example.test");
    let (status, alice2) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({ "username": "alice2", "email": "", "password": "AliceTwo@123456" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "alice2 registration failed: {alice2}"
    );
    assert_eq!(
        alice2["data"]["mailbox"]["address"],
        "alice2-2@new.example.test"
    );
    assert!(alice2["data"]["user"]["email"].is_null());
    // A contact email stays the verification destination; the managed mailbox is additional.
    let (status, bob) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({
            "username": "bob", "email": "bob@example.com", "password": "Bob@123456"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bob registration failed: {bob}");
    assert_eq!(bob["data"]["user"]["email"], "bob@example.com");
    assert_eq!(bob["data"]["mailbox"]["address"], "bob@new.example.test");
    assert!(
        email_outbox::Entity::find()
            .filter(email_outbox::Column::ToEmail.eq("bob@example.com"))
            .one(&app.db)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        email_outbox::Entity::find()
            .filter(email_outbox::Column::ToEmail.eq("bob@new.example.test"))
            .one(&app.db)
            .await
            .unwrap()
            .is_none()
    );

    // Admin list supports pagination, keyword search (including owner fields) and filters.
    let (status, all) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?size=50",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all["data"]["total"], 9);
    let (_, by_address) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?keyword=alice",
        Some(&admin),
        None,
    )
    .await;
    assert!(
        by_address["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["address"] == "alice@new.example.test")
    );
    // Owner username matches even though the mailbox address itself does not contain "legacy".
    let (_, by_owner) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?keyword=legacy",
        Some(&admin),
        None,
    )
    .await;
    let owner_matches = by_owner["data"]["items"].as_array().unwrap();
    assert!(
        owner_matches
            .iter()
            .any(|item| item["address"] == "support@mail.example.test")
    );
    assert!(
        owner_matches
            .iter()
            .any(|item| item["address"] == "legacy@mail.example.test")
    );
    let (_, unbound) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?binding=unbound&size=100",
        Some(&admin),
        None,
    )
    .await;
    let unbound_items = unbound["data"]["items"].as_array().unwrap();
    assert_eq!(unbound["data"]["total"], 3);
    assert!(unbound_items.iter().all(|item| item["user_id"].is_null()));
    assert!(
        unbound_items
            .iter()
            .any(|item| item["address"] == "ops@other.test")
    );
    assert!(
        unbound_items
            .iter()
            .any(|item| item["address"] == "alice2@new.example.test")
    );
    assert!(
        unbound_items
            .iter()
            .any(|item| item["address"] == "legacy@mail.example.test"
                && item["status"] == "disabled")
    );
    let (_, bound) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?binding=bound&size=100",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(bound["data"]["total"], 6);
    assert!(
        bound["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| !item["user_id"].is_null())
    );
    let (_, disabled_list) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?status=disabled&size=100",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(disabled_list["data"]["total"], 1);
    assert_eq!(
        disabled_list["data"]["items"][0]["address"],
        "legacy@mail.example.test"
    );
    let (_, domain_list) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?domain=mail.example.test&size=100",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(domain_list["data"]["total"], 2);
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?binding=invalid",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // User options for the binding picker include the current owner and note existing bindings.
    let (status, options) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/user-options?keyword=alice",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let alice_option = options["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == alice_id)
        .expect("alice should be in the user options");
    assert_eq!(alice_option["mailbox_id"], alice["data"]["mailbox"]["id"]);
    assert_eq!(alice_option["mailbox_address"], "alice@new.example.test");

    let (status, stats_body) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/stats",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stats_body["data"]["total"], 9);
    assert_eq!(stats_body["data"]["bound"], 6);
    assert_eq!(stats_body["data"]["unbound"], 3);
    assert_eq!(stats_body["data"]["active"], 8);
    assert_eq!(stats_body["data"]["disabled"], 1);
    assert_eq!(stats_body["data"]["auto_assigned"], 5);

    // Reassign an address, clear the previous owner, and edit metadata in a single update.
    let (status, support_unbound) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{support_id}"),
        Some(&admin),
        Some(json!({ "user_id": null })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "unbind support failed: {support_unbound}"
    );
    assert!(support_unbound["data"]["user_id"].is_null());
    let (status, ops_updated) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{ops_id}"),
        Some(&admin),
        Some(json!({
            "address": "Ops-Team@Other.Test",
            "display_name": "运维组",
            "status": "active",
            "user_id": legacy_id,
            "notes": "已转交"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "update ops failed: {ops_updated}");
    assert_eq!(ops_updated["data"]["address"], "ops-team@other.test");
    assert_eq!(ops_updated["data"]["local_part"], "ops-team");
    assert_eq!(ops_updated["data"]["user_id"], legacy_id);
    assert_eq!(ops_updated["data"]["owner_username"], "legacy");
    assert_eq!(ops_updated["data"]["owner_nickname"], "旧用户");
    assert_eq!(ops_updated["data"]["display_name"], "运维组");
    assert_eq!(ops_updated["data"]["notes"], "已转交");
    // A disabled mailbox cannot be used to log in, while the account remains accessible.
    let (status, ops_disabled) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{ops_id}"),
        Some(&admin),
        Some(json!({ "status": "disabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ops_disabled["data"]["user_id"], legacy_id);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "ops-team@other.test", "password": "Legacy@123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let _ = login(&app, "legacy", "Legacy@123456").await;
    let (status, ops_enabled) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{ops_id}"),
        Some(&admin),
        Some(json!({ "status": "active" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ops_enabled["data"]["user_id"], legacy_id);
    let _ = login(&app, "ops-team@other.test", "Legacy@123456").await;

    // Validation: invalid addresses, statuses and unknown users are rejected; missing rows are 404.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "bad address" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "x@localhost" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "valid@other.test", "status": "deleted" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "valid@other.test", "user_id": 999999 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/999999",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Deleting a user keeps their mailbox in the directory and turns it into an unbound address.
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/users/{legacy_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, preserved) = call(
        &app,
        Method::GET,
        &format!("/api/admin/mailboxes/{ops_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(preserved["data"]["user_id"].is_null());
    assert!(preserved["data"]["owner_username"].is_null());
    assert_eq!(preserved["data"]["address"], "ops-team@other.test");
    let (status, preferred) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes?binding=unbound&size=100",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preferred["data"]["total"], 4);

    // Unbound mailboxes can be deleted; explicit clearing of optional metadata is supported.
    let (status, cleared) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{ops_id}"),
        Some(&admin),
        Some(json!({ "display_name": null, "notes": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(cleared["data"]["display_name"].is_null());
    assert!(cleared["data"]["notes"].is_null());
    let (status, deleted) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/mailboxes/{generated_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(deleted["data"], true);
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/admin/mailboxes/{generated_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Mutations are audited automatically under the existing admin audit middleware.
    let (status, audit) = call(
        &app,
        Method::GET,
        "/api/admin/audit-logs?keyword=/api/admin/mailboxes",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        audit["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| {
                item["action"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("/api/admin/mailboxes")
            })
    );
}

type TestSmtpReader = tokio::io::BufReader<tokio::io::ReadHalf<tokio::net::TcpStream>>;
type TestSmtpWriter = tokio::io::WriteHalf<tokio::net::TcpStream>;

async fn smtp_read_response<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> (u16, Vec<String>) {
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await.unwrap();
        assert!(read > 0, "SMTP server closed the connection unexpectedly");
        let code = line
            .get(..3)
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or_else(|| panic!("unexpected SMTP response line: {line:?}"));
        lines.push(line.get(3..).unwrap_or("").trim().to_string());
        if line.as_bytes().get(3) != Some(&b'-') {
            return (code, lines);
        }
    }
}

async fn smtp_write<W: tokio::io::AsyncWrite + Unpin>(writer: &mut W, text: &str) {
    writer.write_all(text.as_bytes()).await.unwrap();
    writer.flush().await.unwrap();
}

async fn smtp_connect(port: u16) -> (TestSmtpReader, TestSmtpWriter) {
    let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let (read_half, write_half) = tokio::io::split(stream);
    let mut reader = tokio::io::BufReader::new(read_half);
    let (code, _) = smtp_read_response(&mut reader).await;
    assert_eq!(code, 220);
    (reader, write_half)
}

async fn smtp_command<R: tokio::io::AsyncBufRead + Unpin, W: tokio::io::AsyncWrite + Unpin>(
    reader: &mut R,
    writer: &mut W,
    command: &str,
) -> (u16, Vec<String>) {
    smtp_write(writer, &format!("{command}\r\n")).await;
    smtp_read_response(reader).await
}

#[tokio::test]
async fn inbound_smtp_receives_external_mail_and_inbox_flow_works() {
    use hhzx_blog_api::{
        entity::mail_messages,
        services::{inbound_mail, mta_settings::InboundRuntimeConfig},
    };

    let app = setup_with_config(true, false, None, None, |config| {
        config.inbound_smtp.enabled = true;
        config.inbound_smtp.hostname = "mx.hhzx.test".to_string();
        config.inbound_smtp.max_message_bytes = 4096;
        config.inbound_smtp.timeout_secs = 10;
    })
    .await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server_state = app.state.clone();
    let runtime = Arc::new(InboundRuntimeConfig {
        hostname: app.state.config.inbound_smtp.hostname.clone(),
        max_message_bytes: app.state.config.inbound_smtp.max_message_bytes,
        max_recipients: app.state.config.inbound_smtp.max_recipients,
        timeout_secs: app.state.config.inbound_smtp.timeout_secs,
    });
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        inbound_mail::serve_with_config(listener, server_state, runtime, shutdown_rx).await;
    });

    let admin = login(&app, "hhzx", "Admin@123456").await;
    let user_token = login(&app, "user1", "User@123456").await;
    let (status, admin_mailbox) =
        call(&app, Method::GET, "/api/mailboxes/me", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK);
    let admin_mailbox_id = admin_mailbox["data"]["id"].as_i64().unwrap();
    assert_eq!(admin_mailbox["data"]["address"], "hhzx@hhzx.local");

    // Create one active unbound mailbox and one disabled mailbox for delivery policy checks.
    let (status, ops) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "ops@hhzx.local", "display_name": "运维收件箱" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create ops failed: {ops}");
    let ops_id = ops["data"]["id"].as_i64().unwrap();
    assert!(ops["data"]["user_id"].is_null());
    let (status, closed) = call(
        &app,
        Method::POST,
        "/api/admin/mailboxes",
        Some(&admin),
        Some(json!({ "address": "closed@hhzx.local" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create closed failed: {closed}");
    let closed_id = closed["data"]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/mailboxes/{closed_id}"),
        Some(&admin),
        Some(json!({ "status": "disabled" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A real SMTP conversation over TCP, including EHLO, envelope commands, DATA and dot-stuffing.
    let (mut reader, mut writer) = smtp_connect(port).await;
    let (code, greeting) = smtp_command(&mut reader, &mut writer, "EHLO sender.example.test").await;
    assert_eq!(code, 250, "EHLO failed: {greeting:?}");
    assert!(greeting.iter().any(|line| line.contains("mx.hhzx.test")));
    assert!(greeting.iter().any(|line| line.contains("SIZE 4096")));
    assert!(greeting.iter().any(|line| line.contains("8BITMIME")));

    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<hhzx@hhzx.local>").await;
    assert_eq!(code, 503, "RCPT before MAIL must be rejected");
    let (code, _) = smtp_command(
        &mut reader,
        &mut writer,
        "MAIL FROM:<sender@example.com> SIZE=2048",
    )
    .await;
    assert_eq!(code, 250);
    for rejected in [
        "RCPT TO:<nobody@hhzx.local>",
        "RCPT TO:<closed@hhzx.local>",
        "RCPT TO:<someone@example.com>",
    ] {
        let (code, lines) = smtp_command(&mut reader, &mut writer, rejected).await;
        assert_eq!(code, 550, "{rejected} should not be accepted: {lines:?}");
    }
    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<HHZX@HHZX.LOCAL>").await;
    assert_eq!(code, 250, "recipient matching must be case-insensitive");
    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<user1@hhzx.local>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<user1@hhzx.local>").await;
    assert_eq!(code, 250, "duplicate RCPT should be accepted idempotently");
    let (code, _) = smtp_command(&mut reader, &mut writer, "DATA").await;
    assert_eq!(code, 354);
    let message_one = concat!(
        "From: =?UTF-8?B?5byg5LiJ?= <zhangsan@example.com>\r\n",
        "To: hhzx@hhzx.local\r\n",
        "Subject: =?UTF-8?B?6aqM6K+B56CB?=\r\n",
        "Message-ID: <inbound-test-1@example.com>\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: text/plain; charset=utf-8\r\n",
        "Content-Transfer-Encoding: 8bit\r\n",
        "\r\n",
        "你好，这是第一封真实收信测试。\r\n",
        "..leading dot should stay intact\r\n",
        ".\r\n"
    );
    smtp_write(&mut writer, message_one).await;
    let (code, lines) = smtp_read_response(&mut reader).await;
    assert_eq!(code, 250, "first message should be accepted: {lines:?}");

    // Oversized messages are drained, rejected with 552 and never stored.
    let (code, _) = smtp_command(&mut reader, &mut writer, "MAIL FROM:<big@example.com>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<hhzx@hhzx.local>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "DATA").await;
    assert_eq!(code, 354);
    smtp_write(
        &mut writer,
        &format!(
            "From: big@example.com\r\nSubject: Too large\r\n\r\n{}\r\n.\r\n",
            "A".repeat(5000)
        ),
    )
    .await;
    let (code, lines) = smtp_read_response(&mut reader).await;
    assert_eq!(code, 552, "oversized message should get 552: {lines:?}");

    // An HTML-only message to an unbound mailbox: the mailbox exists without a user and receives mail.
    let (code, _) = smtp_command(&mut reader, &mut writer, "MAIL FROM:<robot@example.com>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<ops@hhzx.local>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "DATA").await;
    assert_eq!(code, 354);
    smtp_write(
        &mut writer,
        concat!(
            "From: Robot <robot@example.com>\r\n",
            "To: ops@hhzx.local\r\n",
            "Subject: HTML notice\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "\r\n",
            "<html><body><p>Unbound <b>mailbox</b> works.</p><script>alert(1)</script></body></html>\r\n",
            ".\r\n"
        ),
    )
    .await;
    let (code, _) = smtp_read_response(&mut reader).await;
    assert_eq!(code, 250);

    // A second message for user1 to exercise unread counters and mark-all-read.
    let (code, _) = smtp_command(&mut reader, &mut writer, "MAIL FROM:<two@example.com>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<user1@hhzx.local>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "DATA").await;
    assert_eq!(code, 354);
    smtp_write(
        &mut writer,
        "From: two@example.com\r\nSubject: Second message\r\n\r\nSecond unread body\r\n.\r\n",
    )
    .await;
    let (code, _) = smtp_read_response(&mut reader).await;
    assert_eq!(code, 250);

    // One more message to ops that will be removed by the mailbox-deletion cascade.
    let (code, _) = smtp_command(&mut reader, &mut writer, "MAIL FROM:<three@example.com>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<ops@hhzx.local>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "DATA").await;
    assert_eq!(code, 354);
    smtp_write(
        &mut writer,
        "From: three@example.com\r\nSubject: Cascade check\r\n\r\nStored until its mailbox is deleted\r\n.\r\n",
    )
    .await;
    let (code, _) = smtp_read_response(&mut reader).await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "QUIT").await;
    assert_eq!(code, 221);

    // Admin reads the copy delivered to hhzx@hhzx.local. Listing must not expose bodies, and
    // opening a message marks only this mailbox's copy as read.
    let (status, admin_inbox) = call(
        &app,
        Method::GET,
        "/api/inbox/messages?size=20",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "admin inbox failed: {admin_inbox}");
    assert_eq!(admin_inbox["data"]["mailbox"]["address"], "hhzx@hhzx.local");
    assert_eq!(admin_inbox["data"]["total"], 1);
    assert_eq!(admin_inbox["data"]["unread"], 1);
    let admin_summary = &admin_inbox["data"]["items"][0];
    assert_eq!(admin_summary["subject"], "验证码");
    assert_eq!(admin_summary["from_name"], "张三");
    assert_eq!(admin_summary["from_email"], "zhangsan@example.com");
    assert_eq!(admin_summary["sender"], "sender@example.com");
    assert_eq!(admin_summary["mailbox_id"], admin_mailbox_id);
    assert_eq!(admin_summary["is_read"], false);
    assert!(admin_summary.get("body_text").is_none());
    let admin_message_id = admin_summary["id"].as_i64().unwrap();

    let (status, admin_detail) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/messages/{admin_message_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "admin detail failed: {admin_detail}"
    );
    assert_eq!(admin_detail["data"]["is_read"], true);
    assert_eq!(admin_detail["data"]["to_email"], "hhzx@hhzx.local");
    assert!(admin_detail["data"]["read_at"].is_string());
    assert!(
        admin_detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("第一封真实收信测试")
    );
    assert!(
        admin_detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("\n.leading dot should stay intact")
    );
    assert_eq!(
        admin_detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .matches("\n.leading")
            .count(),
        1
    );
    assert!(admin_detail["data"]["body_html"].is_null());
    let (_, admin_inbox_after) =
        call(&app, Method::GET, "/api/inbox/messages", Some(&admin), None).await;
    assert_eq!(admin_inbox_after["data"]["total"], 1);
    assert_eq!(admin_inbox_after["data"]["unread"], 0);

    // The other recipient has an independent copy and unread state; ownership prevents cross-reads.
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/messages/{admin_message_id}"),
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, user_inbox) = call(
        &app,
        Method::GET,
        "/api/inbox/messages?size=20",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "user inbox failed: {user_inbox}");
    assert_eq!(user_inbox["data"]["mailbox"]["address"], "user1@hhzx.local");
    assert_eq!(user_inbox["data"]["total"], 2);
    assert_eq!(user_inbox["data"]["unread"], 2);
    let user_first = user_inbox["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["subject"] == "验证码")
        .expect("user1 should have its own copy of the first message");
    assert_ne!(user_first["id"], admin_message_id);
    let user_first_id = user_first["id"].as_i64().unwrap();
    // Keyword and unread filters.
    let (_, filtered) = call(
        &app,
        Method::GET,
        "/api/inbox/messages?keyword=Second&unread_only=true",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(filtered["data"]["total"], 1);
    assert_eq!(filtered["data"]["items"][0]["subject"], "Second message");
    let (status, user_detail) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/messages/{user_first_id}"),
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user_detail["data"]["to_email"], "user1@hhzx.local");
    assert!(
        user_detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains(".leading dot should stay intact")
    );
    assert_eq!(user_detail["data"]["is_read"], true);
    let (_, user_inbox_after) = call(
        &app,
        Method::GET,
        "/api/inbox/messages",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(user_inbox_after["data"]["unread"], 1);
    let (status, read_all) = call(
        &app,
        Method::POST,
        "/api/inbox/messages/read-all",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(read_all["data"], 1);
    let (_, user_inbox_all_read) = call(
        &app,
        Method::GET,
        "/api/inbox/messages",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(user_inbox_all_read["data"]["unread"], 0);
    assert_eq!(user_inbox_all_read["data"]["total"], 2);

    // Unbound mailboxes are readable by administrators only. HTML is stored raw for client-side
    // sanitization, while plain text is derived for previews and text-only clients.
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/admin/mailboxes/{ops_id}/messages"),
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, Method::GET, "/api/inbox/messages", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, ops_inbox) = call(
        &app,
        Method::GET,
        &format!("/api/admin/mailboxes/{ops_id}/messages?size=10"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "ops inbox failed: {ops_inbox}");
    assert_eq!(ops_inbox["data"]["mailbox"]["address"], "ops@hhzx.local");
    assert!(ops_inbox["data"]["mailbox"]["user_id"].is_null());
    assert_eq!(ops_inbox["data"]["total"], 2);
    assert_eq!(ops_inbox["data"]["unread"], 2);
    let html_summary = ops_inbox["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["subject"] == "HTML notice")
        .expect("HTML notice should be in ops inbox");
    assert_eq!(html_summary["from_name"], "Robot");
    assert_eq!(html_summary["from_email"], "robot@example.com");
    assert!(
        html_summary["preview"]
            .as_str()
            .unwrap()
            .contains("Unbound mailbox works.")
    );
    let html_id = html_summary["id"].as_i64().unwrap();
    let (status, html_detail) = call(
        &app,
        Method::GET,
        &format!("/api/admin/mailboxes/{ops_id}/messages/{html_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "HTML detail failed: {html_detail}");
    assert!(
        html_detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("Unbound mailbox works.")
    );
    assert!(
        !html_detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("alert")
    );
    assert!(
        html_detail["data"]["body_html"]
            .as_str()
            .unwrap()
            .contains("<b>mailbox</b>")
    );
    assert_eq!(html_detail["data"]["is_read"], true);

    // Deleting a single message only affects the specified mailbox.
    let (status, deleted) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/mailboxes/{ops_id}/messages/{html_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(deleted["data"], true);
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/admin/mailboxes/{ops_id}/messages/{html_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The disabled mailbox never received anything, and oversize mail was not persisted anywhere.
    let (status, closed_inbox) = call(
        &app,
        Method::GET,
        &format!("/api/admin/mailboxes/{closed_id}/messages"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(closed_inbox["data"]["total"], 0);
    let all_messages = mail_messages::Entity::find().all(&app.db).await.unwrap();
    assert_eq!(
        all_messages.len(),
        4,
        "one for admin, two for user1, one remaining for ops"
    );
    assert!(
        all_messages
            .iter()
            .all(|message| message.subject != "Too large")
    );

    // Deleting the unbound mailbox cascades its remaining stored messages.
    let (status, deleted_mailbox) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/mailboxes/{ops_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "delete mailbox failed: {deleted_mailbox}"
    );
    let remaining_ops = mail_messages::Entity::find()
        .filter(mail_messages::Column::MailboxId.eq(ops_id))
        .all(&app.db)
        .await
        .unwrap();
    assert!(
        remaining_ops.is_empty(),
        "messages must be removed with their mailbox"
    );

    let _ = shutdown_tx.send(());
    let _ = server.await;
}

#[tokio::test]
async fn inbound_gateway_settings_are_admin_editable_and_hot_applied() {
    use hhzx_blog_api::services::inbound_mail;

    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let inbound_port = probe.local_addr().unwrap().port();
    drop(probe);
    let app = setup_with_config(true, false, None, None, move |config| {
        config.inbound_smtp.enabled = true;
        config.inbound_smtp.bind = "127.0.0.1".to_string();
        config.inbound_smtp.port = inbound_port;
        config.mta_runtime_file = Some(config.upload_dir.join("mta-runtime.json"));
    })
    .await;
    let runtime_file = app.state.config.mta_runtime_file.clone().unwrap();
    let supervisor_state = app.state.clone();
    let supervisor = tokio::spawn(async move {
        inbound_mail::run_supervised(supervisor_state).await;
    });

    async fn read_runtime(path: &std::path::Path) -> Value {
        let bytes = tokio::fs::read(path).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    // Wait until the supervisor has published defaults and bound its listener.
    let mut initial = Value::Null;
    for _ in 0..100 {
        if let Ok(bytes) = tokio::fs::read(&runtime_file).await
            && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
            && tokio::net::TcpStream::connect(("127.0.0.1", inbound_port))
                .await
                .is_ok()
        {
            initial = value;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(initial["version"], 1);
    assert_eq!(initial["enabled"], true);
    assert_eq!(initial["hostname"], "hhzx.local");
    assert_eq!(initial["relay_port"], inbound_port);
    assert!(initial["tls_cert_pem"].is_null());
    assert!(initial["tls_key_pem"].is_null());

    let admin = login(&app, "hhzx", "Admin@123456").await;
    let user_token = login(&app, "user1", "User@123456").await;

    // Runtime defaults are visible in the admin API; ordinary users cannot read or change them.
    let (status, initial_view) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "initial inbound config failed: {initial_view}"
    );
    assert_eq!(initial_view["data"]["enabled"], true);
    assert_eq!(initial_view["data"]["hostname"], "hhzx.local");
    assert_eq!(initial_view["data"]["max_message_mb"], 2);
    assert_eq!(initial_view["data"]["max_recipients"], 25);
    assert_eq!(initial_view["data"]["timeout_secs"], 10);
    assert_eq!(initial_view["data"]["tls_mode"], "opportunistic");
    assert_eq!(initial_view["data"]["tls_cert_configured"], false);
    assert_eq!(initial_view["data"]["tls_key_configured"], false);
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/inbound-config",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/inbound-config",
        Some(&user_token),
        Some(json!({ "enabled": false, "hostname": "evil.example" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Changing the managed mailbox domain in the backend also updates the fallback MTA hostname.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/config",
        Some(&admin),
        Some(json!({ "domain": "tenant.example", "auto_assign": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut fallback_synced = false;
    for _ in 0..60 {
        if runtime_file.exists() {
            let runtime = read_runtime(&runtime_file).await;
            if runtime["hostname"] == "tenant.example" {
                fallback_synced = true;
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        fallback_synced,
        "MTA fallback hostname did not follow mailbox policy domain"
    );
    let (_, after_domain) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(after_domain["data"]["hostname"], "tenant.example");

    // Save every mail-facing parameter through the admin API, including TLS material.
    let cert_pem = "-----BEGIN CERTIFICATE-----\nZmFrZS1jZXJ0aWZpY2F0ZS1mb3ItdGVzdA==\n-----END CERTIFICATE-----";
    let key_pem =
        "-----BEGIN PRIVATE KEY-----\nZmFrZS1rZXktZm9yLXRlc3Q=\n-----END PRIVATE KEY-----";
    let update_payload = json!({
        "enabled": true,
        "hostname": " Mail.Example.COM ",
        "max_message_mb": 5,
        "max_recipients": 40,
        "timeout_secs": 45,
        "tls_mode": "mandatory",
        "tls_cert_pem": cert_pem,
        "tls_key_pem": key_pem
    });
    let (status, updated) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        Some(update_payload),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "update inbound settings failed: {updated}"
    );
    assert_eq!(updated["data"]["hostname"], "mail.example.com");
    assert_eq!(updated["data"]["max_message_mb"], 5);
    assert_eq!(updated["data"]["max_recipients"], 40);
    assert_eq!(updated["data"]["timeout_secs"], 45);
    assert_eq!(updated["data"]["tls_mode"], "mandatory");
    assert_eq!(updated["data"]["tls_cert_configured"], true);
    assert_eq!(updated["data"]["tls_key_configured"], true);
    // TLS material is write-only and must never be echoed back by the admin API.
    assert!(updated["data"].get("tls_cert_pem").is_none());
    assert!(updated["data"].get("tls_key_pem").is_none());
    assert!(!updated.to_string().contains("PRIVATE KEY"));

    // The supervisor writes the runtime file and reconfigures the live Rust listener without restart.
    let mut synced = Value::Null;
    for _ in 0..80 {
        if runtime_file.exists() {
            let runtime = read_runtime(&runtime_file).await;
            if runtime["hostname"] == "mail.example.com"
                && runtime["tls_mode"] == "mandatory"
                && runtime["updated_at"].is_string()
            {
                synced = runtime;
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(synced["enabled"], true);
    assert_eq!(synced["max_message_mb"], 5);
    assert_eq!(synced["max_recipients"], 40);
    assert_eq!(synced["timeout_secs"], 45);
    assert_eq!(synced["tls_mode"], "mandatory");
    assert!(
        synced["tls_cert_pem"]
            .as_str()
            .unwrap()
            .contains("BEGIN CERTIFICATE")
    );
    assert!(
        synced["tls_key_pem"]
            .as_str()
            .unwrap()
            .contains("PRIVATE KEY")
    );
    assert_eq!(synced["relay_port"], inbound_port);

    // New SMTP connections observe the new banner/hostname and SIZE limit from the same listener.
    let mut live_banner = String::new();
    for _ in 0..80 {
        if let Ok(stream) = tokio::net::TcpStream::connect(("127.0.0.1", inbound_port)).await {
            let (read_half, mut write_half) = tokio::io::split(stream);
            let mut reader = tokio::io::BufReader::new(read_half);
            let mut greeting = String::new();
            reader.read_line(&mut greeting).await.unwrap();
            if greeting.contains("mail.example.com") {
                smtp_write(&mut write_half, "EHLO settings.example\r\n").await;
                let (code, lines) = smtp_read_response(&mut reader).await;
                assert_eq!(code, 250);
                assert!(
                    lines.iter().any(|line| line.contains("SIZE 5242880")),
                    "{lines:?}"
                );
                live_banner = greeting;
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        live_banner.contains("220 mail.example.com ESMTP"),
        "{live_banner:?}"
    );

    // Blank TLS fields keep the saved pair; explicit null/clear removes it; invalid settings are rejected.
    let (status, kept) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        Some(json!({
            "enabled": true,
            "hostname": "mail.example.com",
            "max_message_mb": 8,
            "max_recipients": 30,
            "timeout_secs": 50,
            "tls_mode": "opportunistic",
            "tls_cert_pem": "",
            "tls_key_pem": null
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "partial TLS keep failed: {kept}");
    assert_eq!(kept["data"]["tls_cert_configured"], true);
    assert_eq!(kept["data"]["tls_key_configured"], true);
    assert_eq!(kept["data"]["max_message_mb"], 8);

    for invalid in [
        json!({
            "enabled": true, "hostname": "not a host", "max_message_mb": 8,
            "max_recipients": 30, "timeout_secs": 50, "tls_mode": "opportunistic"
        }),
        json!({
            "enabled": true, "hostname": "mail.example.com", "max_message_mb": 0,
            "max_recipients": 30, "timeout_secs": 50, "tls_mode": "opportunistic"
        }),
        json!({
            "enabled": true, "hostname": "mail.example.com", "max_message_mb": 8,
            "max_recipients": 0, "timeout_secs": 500, "tls_mode": "sometimes"
        }),
        json!({
            "enabled": true, "hostname": "mail.example.com", "max_message_mb": 8,
            "max_recipients": 30, "timeout_secs": 50, "tls_mode": "opportunistic",
            "tls_cert_pem": "not a certificate"
        }),
        json!({
            "enabled": true, "hostname": "mail.example.com", "max_message_mb": 8,
            "max_recipients": 30, "timeout_secs": 50, "tls_mode": "opportunistic",
            "clear_tls": true, "tls_cert_pem": cert_pem
        }),
    ] {
        let (status, _) = call(
            &app,
            Method::PUT,
            "/api/admin/mailboxes/inbound-config",
            Some(&admin),
            Some(invalid),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (_, unchanged) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(unchanged["data"]["max_message_mb"], 8);
    assert_eq!(unchanged["data"]["tls_cert_configured"], true);

    // Disabling inbound mail stops the listener and publishes enabled=false; enabling starts it again.
    let (status, disabled_view) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        Some(json!({
            "enabled": false,
            "hostname": "mail.example.com",
            "max_message_mb": 8,
            "max_recipients": 30,
            "timeout_secs": 50,
            "tls_mode": "opportunistic",
            "clear_tls": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "disable failed: {disabled_view}");
    assert_eq!(disabled_view["data"]["enabled"], false);
    assert_eq!(disabled_view["data"]["tls_cert_configured"], false);
    assert_eq!(disabled_view["data"]["tls_key_configured"], false);
    let mut stopped = false;
    for _ in 0..80 {
        let runtime = read_runtime(&runtime_file).await;
        if runtime["enabled"] == false
            && runtime["tls_cert_pem"].is_null()
            && runtime["tls_key_pem"].is_null()
            && tokio::net::TcpStream::connect(("127.0.0.1", inbound_port))
                .await
                .is_err()
        {
            stopped = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        stopped,
        "disabling inbound settings should stop the listener and clear TLS files"
    );

    let (status, enabled_view) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        Some(json!({
            "enabled": true,
            "hostname": "mail.example.com",
            "max_message_mb": 8,
            "max_recipients": 30,
            "timeout_secs": 50,
            "tls_mode": "disabled"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "re-enable failed: {enabled_view}");
    let mut restarted = false;
    for _ in 0..80 {
        let runtime = read_runtime(&runtime_file).await;
        if runtime["enabled"] == true
            && runtime["tls_mode"] == "disabled"
            && tokio::net::TcpStream::connect(("127.0.0.1", inbound_port))
                .await
                .is_ok()
        {
            restarted = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        restarted,
        "re-enabling inbound settings should restart the listener"
    );
    supervisor.abort();
}

#[tokio::test]
async fn control_api_adjusts_all_features_configuration_and_runs_actions() {
    use hhzx_blog_api::entity::mailboxes;

    let app = setup_with_options(true, false).await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let user_token = login(&app, "user1", "User@123456").await;

    // The control plane is privileged; anonymous and ordinary users are rejected.
    for (method, uri, body) in [
        (Method::GET, "/api/admin/control/overview", None),
        (Method::GET, "/api/admin/control/features", None),
        (
            Method::PATCH,
            "/api/admin/control/features",
            Some(json!({ "comments_enabled": false })),
        ),
        (
            Method::POST,
            "/api/admin/control/actions/cache.clear",
            Some(json!({})),
        ),
    ] {
        let (status, _) = call(&app, method.clone(), uri, None, body.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "anonymous {uri}");
        let (status, _) = call(&app, method, uri, Some(&user_token), body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "ordinary user {uri}");
    }

    // Public capabilities expose initial defaults (test config disables captcha, like the old API).
    let (status, capabilities) = call(&app, Method::GET, "/api/capabilities", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(capabilities["data"]["maintenance_mode"], false);
    assert_eq!(capabilities["data"]["registration_enabled"], true);
    assert_eq!(capabilities["data"]["comments_enabled"], true);
    assert_eq!(capabilities["data"]["comment_captcha_enabled"], false);
    assert_eq!(capabilities["data"]["likes_enabled"], true);
    assert_eq!(capabilities["data"]["subscriptions_enabled"], true);
    assert_eq!(capabilities["data"]["search_enabled"], true);
    assert_eq!(capabilities["data"]["uploads_enabled"], true);
    assert_eq!(capabilities["data"]["rss_enabled"], true);
    assert_eq!(capabilities["data"]["sitemap_enabled"], true);

    // One call returns every global configuration area, runtime facts, stats and a REST endpoint index.
    let (status, overview) = call(
        &app,
        Method::GET,
        "/api/admin/control/overview",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "overview failed: {overview}");
    let data = &overview["data"];
    assert_eq!(data["site"]["site_name"], "Hhzx Blog");
    assert_eq!(data["mailbox_policy"]["domain"], "hhzx.local");
    assert_eq!(data["mailbox_policy"]["auto_assign"], true);
    assert_eq!(data["mta"]["hostname"], "hhzx.local");
    assert_eq!(data["mta"]["tls_mode"], "opportunistic");
    assert_eq!(data["seo_push"]["public_url"], "https://blog.test");
    assert!(data["sync_targets"].is_array());
    assert!(data["stats"]["articles_published"].as_u64().unwrap() >= 3);
    assert_eq!(data["runtime"]["public_url"], "https://blog.test");
    assert_eq!(data["runtime"]["outbound_smtp_configured"], false);
    assert_eq!(data["endpoints"].as_array().unwrap().len(), 27);
    assert!(
        data["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["path"] == "/api/admin/control/actions/{action}")
    );
    assert!(data["seo_push"].get("baidu_token").is_none());
    assert!(
        data["endpoints"]
            .to_string()
            .contains("/api/admin/articles")
    );

    // Unified site settings update (same validation/cache invalidation as /api/admin/settings).
    let mut site_payload = data["site"].clone();
    site_payload["site_name"] = json!("统一控制中心测试");
    site_payload["site_description"] = json!("通过 control/site 修改");
    let (status, updated_site) = call(
        &app,
        Method::PUT,
        "/api/admin/control/site",
        Some(&admin),
        Some(site_payload.clone()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "control site update failed: {updated_site}"
    );
    assert_eq!(updated_site["data"]["site_name"], "统一控制中心测试");
    let (_, public_settings) = call(&app, Method::GET, "/api/settings", None, None).await;
    assert_eq!(public_settings["data"]["site_name"], "统一控制中心测试");
    let mut invalid_site = site_payload;
    invalid_site["site_name"] = json!("");
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/control/site",
        Some(&admin),
        Some(invalid_site),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Unified mailbox policy -> registration without mailbox -> maintenance action assigns it.
    let (status, policy) = call(
        &app,
        Method::PUT,
        "/api/admin/control/mailbox-policy",
        Some(&admin),
        Some(json!({ "domain": " Control.Example.Test ", "auto_assign": false })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "control mailbox policy failed: {policy}"
    );
    assert_eq!(policy["data"]["domain"], "control.example.test");
    assert_eq!(policy["data"]["auto_assign"], false);
    let (status, new_user) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({
            "username": "controluser", "email": "controluser@example.com",
            "password": "ControlUser@123456", "nickname": "控制测试用户"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "registration failed: {new_user}");
    assert!(new_user["data"]["mailbox"].is_null());
    let control_user_id = new_user["data"]["user"]["id"].as_i64().unwrap();
    let control_user_token = new_user["data"]["token"].as_str().unwrap().to_string();
    let (status, assign_result) = call(
        &app,
        Method::POST,
        "/api/admin/control/actions/mailboxes.assign_missing",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "assign_missing failed: {assign_result}"
    );
    assert_eq!(assign_result["data"]["data"]["assigned"], 1);
    assert_eq!(
        assign_result["data"]["data"]["domain"],
        "control.example.test"
    );
    assert_eq!(
        assign_result["data"]["data"]["items"][0]["address"],
        "controluser@control.example.test"
    );
    let assigned = mailboxes::Entity::find()
        .filter(mailboxes::Column::UserId.eq(control_user_id))
        .one(&app.db)
        .await
        .unwrap()
        .expect("assign_missing should create a mailbox");
    assert_eq!(assigned.address, "controluser@control.example.test");
    let (_, control_me) = call(
        &app,
        Method::GET,
        "/api/mailboxes/me",
        Some(&control_user_token),
        None,
    )
    .await;
    assert_eq!(
        control_me["data"]["address"],
        "controluser@control.example.test"
    );
    // Running again is idempotent: every user now has a mailbox.
    let (_, assign_again) = call(
        &app,
        Method::POST,
        "/api/admin/control/actions/mailboxes.assign_missing",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(assign_again["data"]["data"]["assigned"], 0);

    // Unified MTA gateway update delegates to the same validated persistence/hot-sync path.
    let (status, gateway) = call(
        &app,
        Method::PUT,
        "/api/admin/control/mail-gateway",
        Some(&admin),
        Some(json!({
            "enabled": true, "hostname": "mx.control.test", "max_message_mb": 6,
            "max_recipients": 28, "timeout_secs": 65, "tls_mode": "opportunistic"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "control mail gateway failed: {gateway}"
    );
    assert_eq!(gateway["data"]["hostname"], "mx.control.test");
    assert_eq!(gateway["data"]["max_message_mb"], 6);
    assert_eq!(gateway["data"]["max_recipients"], 28);
    assert_eq!(gateway["data"]["timeout_secs"], 65);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/control/mail-gateway",
        Some(&admin),
        Some(json!({
            "enabled": true, "hostname": "bad host", "max_message_mb": 6,
            "max_recipients": 28, "timeout_secs": 65, "tls_mode": "opportunistic"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Unified SEO push config uses the existing validator and returns the masked view.
    let (status, seo) = call(
        &app,
        Method::PUT,
        "/api/admin/control/seo-push",
        Some(&admin),
        Some(json!({
            "auto_submit": false,
            "indexnow_enabled": false,
            "indexnow_key": "control-key-123456",
            "indexnow_endpoint": "https://api.indexnow.org/indexnow",
            "indexnow_key_location": "https://blog.test/indexnow-key.txt",
            "baidu_site": "https://blog.test",
            "baidu_endpoint": "http://data.zz.baidu.com/urls",
            "bing_site_url": "https://blog.test",
            "google_site_url": "https://blog.test/",
            "timeout_secs": 5
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "control seo update failed: {seo}");
    assert_eq!(seo["data"]["auto_submit"], false);
    assert_eq!(seo["data"]["indexnow_enabled"], false);
    assert_eq!(seo["data"]["timeout_secs"], 5);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/admin/control/sync-targets/999999",
        Some(&admin),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Partial feature update: omitted keys stay at defaults, boolean/message validation applies.
    let (status, features) = call(
        &app,
        Method::PATCH,
        "/api/admin/control/features",
        Some(&admin),
        Some(json!({
            "registration_enabled": false,
            "comments_enabled": false,
            "comment_captcha_enabled": true,
            "likes_enabled": false,
            "subscriptions_enabled": false,
            "search_enabled": false,
            "uploads_enabled": false,
            "rss_enabled": false,
            "sitemap_enabled": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "feature update failed: {features}");
    assert_eq!(features["data"]["registration_enabled"], false);
    assert_eq!(features["data"]["comments_enabled"], false);
    assert_eq!(features["data"]["comment_captcha_enabled"], true);
    assert_eq!(features["data"]["likes_enabled"], false);
    assert_eq!(features["data"]["subscriptions_enabled"], false);
    assert_eq!(features["data"]["search_enabled"], false);
    assert_eq!(features["data"]["uploads_enabled"], false);
    assert_eq!(features["data"]["rss_enabled"], false);
    assert_eq!(features["data"]["sitemap_enabled"], false);
    assert_eq!(features["data"]["maintenance_mode"], false);
    let (_, capabilities) = call(&app, Method::GET, "/api/capabilities", None, None).await;
    assert_eq!(capabilities["data"]["comments_enabled"], false);
    assert_eq!(capabilities["data"]["likes_enabled"], false);
    let (status, _) = call(
        &app,
        Method::PATCH,
        "/api/admin/control/features",
        Some(&admin),
        Some(json!({ "maintenance_message": "字".repeat(301) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Every switch is enforced by the corresponding live endpoint.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({
            "username": "blockedreg", "email": "blockedreg@example.com",
            "password": "BlockedReg@123456"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "registration switch");
    let (_, articles) = call(&app, Method::GET, "/api/articles", None, None).await;
    let article_id = articles["data"]["items"][0]["id"].as_i64().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/articles/{article_id}/comments"),
        None,
        Some(json!({ "qq": "123456", "content": "被关闭的评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "comments switch");
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/articles/{article_id}/like"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "likes switch");
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/articles/{article_id}/like"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "likes switch (unlike)");
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions",
        None,
        Some(json!({ "email": "blockedsub@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "subscriptions switch");
    let (status, _) = call(&app, Method::GET, "/api/articles?keyword=Axum", None, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "search switch");
    let (status, _) = call(&app, Method::GET, "/api/articles?sort=latest", None, None).await;
    assert_eq!(status, StatusCode::OK, "listing without search still works");
    let (status, _) = upload_as(
        &app,
        &admin,
        "blocked.png",
        "image/png",
        b"\x89PNG\r\n\x1a\n",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "uploads switch");
    let (status, _) = call(&app, Method::GET, "/rss.xml", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "rss feed switch");
    let (status, _) = call(&app, Method::GET, "/sitemap.xml", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "sitemap switch");
    let (status, _) = call(&app, Method::GET, "/robots.txt", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, captcha) = call(&app, Method::GET, "/api/captcha", None, None).await;
    assert_eq!(captcha["data"]["required"], true);

    // Maintenance mode blocks public API + server-rendered pages but keeps admin control, login,
    // capabilities, health and metrics reachable.
    let (status, maintenance) = call(
        &app,
        Method::PUT,
        "/api/admin/control/features",
        Some(&admin),
        Some(json!({ "maintenance_mode": true, "maintenance_message": "系统升级维护测试" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "maintenance update failed: {maintenance}"
    );
    assert_eq!(maintenance["data"]["maintenance_mode"], true);
    assert_eq!(
        maintenance["data"]["maintenance_message"],
        "系统升级维护测试"
    );
    let (status, blocked) = call(&app, Method::GET, "/api/articles", None, None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(blocked["code"], 503);
    assert_eq!(blocked["message"], "系统升级维护测试");
    let (status, _) = call(&app, Method::GET, "/api/timeline", None, None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (status, capabilities) = call(&app, Method::GET, "/api/capabilities", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(capabilities["data"]["maintenance_mode"], true);
    let (status, _) = call(&app, Method::GET, "/api/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let _ = login(&app, "hhzx", "Admin@123456").await;
    let (status, page) = call(&app, Method::GET, "/", None, None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(page["raw"].as_str().unwrap().contains("系统升级维护测试"));
    assert!(page["raw"].as_str().unwrap().contains("noindex"));
    let (status, metrics) = call(&app, Method::GET, "/metrics", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        metrics["raw"]
            .as_str()
            .unwrap()
            .contains("hhzx_http_requests_total")
    );
    let (status, admin_during) = call(
        &app,
        Method::GET,
        "/api/admin/control/overview",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(admin_during["data"]["features"]["maintenance_mode"], true);

    // End maintenance and restore every feature switch for the shared test lifecycle.
    let (status, restored) = call(
        &app,
        Method::PUT,
        "/api/admin/control/features",
        Some(&admin),
        Some(json!({
            "maintenance_mode": false,
            "registration_enabled": true,
            "comments_enabled": true,
            "comment_captcha_enabled": false,
            "likes_enabled": true,
            "subscriptions_enabled": true,
            "search_enabled": true,
            "uploads_enabled": true,
            "rss_enabled": true,
            "sitemap_enabled": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(restored["data"]["maintenance_mode"], false);
    let (status, _) = call(&app, Method::GET, "/api/articles?keyword=Axum", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, Method::GET, "/", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, captcha) = call(&app, Method::GET, "/api/captcha", None, None).await;
    assert_eq!(captcha["data"]["required"], false);

    // Global maintenance actions invoke the same services as background workers/admin endpoints.
    for (action, payload) in [
        ("cache.clear", json!({})),
        ("articles.publish_due", json!({})),
        ("jobs.run_once", json!({})),
        ("emails.retry_due", json!({ "limit": 5 })),
        ("media.cleanup_orphans", json!({})),
        ("mta.resync", json!({})),
        (
            "seo.index_check_batch",
            json!({ "limit": 3, "stale_hours": 24 }),
        ),
    ] {
        let (status, result) = call(
            &app,
            Method::POST,
            &format!("/api/admin/control/actions/{action}"),
            Some(&admin),
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "action {action} failed: {result}");
        assert_eq!(result["data"]["action"], action);
        assert!(result["data"]["data"].is_object());
    }
    let (_, cleared) = call(
        &app,
        Method::POST,
        "/api/admin/control/actions/cache.clear",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(cleared["data"]["data"]["cleared"], true);
    let (_, media_cleanup) = call(
        &app,
        Method::POST,
        "/api/admin/control/actions/media.cleanup_orphans",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert!(media_cleanup["data"]["data"]["deleted_count"].is_number());
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/control/actions/backup.offsite.run",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "offsite backup is not configured in tests"
    );
    let (status, error) = call(
        &app,
        Method::POST,
        "/api/admin/control/actions/not.a.real.action",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error["message"].as_str().unwrap().contains("未知控制动作"));

    // Control API writes participate in automatic audit logging.
    let (_, audit) = call(
        &app,
        Method::GET,
        "/api/admin/audit-logs?keyword=/api/admin/control",
        Some(&admin),
        None,
    )
    .await;
    assert!(
        audit["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| {
                item["action"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("/api/admin/control/features")
            })
    );
}

async fn register_plain_account(app: &TestApp, username: &str, email: &str) -> (i64, String) {
    let (status, body) = call(
        app,
        Method::POST,
        "/api/auth/register",
        None,
        Some(json!({
            "username": username,
            "email": email,
            "password": "PlainUser@123456",
            "nickname": username
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "register {username} failed: {body}");
    (
        body["data"]["user"]["id"].as_i64().unwrap(),
        body["data"]["token"].as_str().unwrap().to_string(),
    )
}

async fn create_test_role(app: &TestApp, admin: &str, name: &str, permission_ids: Vec<i64>) -> i64 {
    let (status, body) = call(
        app,
        Method::POST,
        "/api/admin/roles",
        Some(admin),
        Some(json!({
            "name": name,
            "description": "integration test role",
            "permission_ids": permission_ids
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "create role {name} failed: {body}");
    body["data"]["id"].as_i64().unwrap()
}

async fn assign_test_role(
    app: &TestApp,
    admin: &str,
    user_id: i64,
    role_id: i64,
    nickname: &str,
    email: &str,
) {
    let (status, body) = call(
        app,
        Method::PUT,
        &format!("/api/admin/users/{user_id}"),
        Some(admin),
        Some(json!({
            "nickname": nickname,
            "email": email,
            "avatar": null,
            "role_id": role_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "assign role failed: {body}");
}

#[tokio::test]
async fn delegated_rbac_cannot_escalate_and_outbox_previews_are_redacted() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (_, roles) = call(&app, Method::GET, "/api/admin/roles", Some(&admin), None).await;
    let role_id = |name: &str| {
        roles["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|role| role["name"] == name)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let user_role_id = role_id("用户");
    let admin_role_id = role_id("管理员");
    let (_, permissions) = call(
        &app,
        Method::GET,
        "/api/admin/permissions",
        Some(&admin),
        None,
    )
    .await;
    let permission_id = |code: &str| {
        permissions["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|permission| permission["code"] == code)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (_, users) = call(
        &app,
        Method::GET,
        "/api/admin/users?keyword=hhzx",
        Some(&admin),
        None,
    )
    .await;
    let admin_id = users["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "hhzx")
        .unwrap()["id"]
        .as_i64()
        .unwrap();

    // A delegated user manager can edit ordinary users (same/lower permission subset) but cannot
    // reset a super-administrator's password or assign the wildcard role.
    let (operator_id, operator_token) = register_plain_account(
        &app,
        "delegated_user_mgr",
        "delegated_user_mgr@example.test",
    )
    .await;
    let operator_role = create_test_role(
        &app,
        &admin,
        "用户管理员测试",
        vec![
            permission_id("user:manage"),
            permission_id("dashboard:view"),
            permission_id("article:write"),
            permission_id("file:upload"),
        ],
    )
    .await;
    assign_test_role(
        &app,
        &admin,
        operator_id,
        operator_role,
        "delegated_user_mgr",
        "delegated_user_mgr@example.test",
    )
    .await;
    let (status, reset_attempt) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/users/{admin_id}"),
        Some(&operator_token),
        Some(json!({
            "nickname": "Hhzx",
            "email": "admin@hhzx.local",
            "avatar": null,
            "new_password": "Hijacked@123456"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "delegated user manager reset an administrator: {reset_attempt}"
    );
    let (victim_id, _victim_token) = register_plain_account(
        &app,
        "role_assign_target",
        "role_assign_target@example.test",
    )
    .await;
    let (status, assign_attempt) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/users/{victim_id}"),
        Some(&operator_token),
        Some(json!({
            "nickname": "role_assign_target",
            "email": "role_assign_target@example.test",
            "avatar": null,
            "role_id": admin_role_id
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "delegated user manager assigned administrator role: {assign_attempt}"
    );
    // The victim still has the default ordinary role.
    let (_, victim_row) = call(
        &app,
        Method::GET,
        "/api/admin/users?keyword=role_assign_target",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(victim_row["data"]["items"][0]["role_id"], user_role_id);

    // A role manager cannot modify the custom role they currently hold or grant permissions they
    // do not possess themselves.
    let (role_manager_id, role_manager_token) = register_plain_account(
        &app,
        "delegated_role_mgr",
        "delegated_role_mgr@example.test",
    )
    .await;
    let role_manager_role = create_test_role(
        &app,
        &admin,
        "角色管理员测试",
        vec![permission_id("role:manage")],
    )
    .await;
    assign_test_role(
        &app,
        &admin,
        role_manager_id,
        role_manager_role,
        "delegated_role_mgr",
        "delegated_role_mgr@example.test",
    )
    .await;
    let all_non_wildcard_ids: Vec<i64> = permissions["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|permission| permission["code"] != "*")
        .map(|permission| permission["id"].as_i64().unwrap())
        .collect();
    let (status, self_edit) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/roles/{role_manager_role}"),
        Some(&role_manager_token),
        Some(json!({
            "name": "角色管理员测试",
            "description": "attempted self escalation",
            "permission_ids": all_non_wildcard_ids
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "role manager modified their own role: {self_edit}"
    );
    let (status, grant_attempt) = call(
        &app,
        Method::POST,
        "/api/admin/roles",
        Some(&role_manager_token),
        Some(json!({
            "name": "不应创建的角色",
            "description": "attempted over-grant",
            "permission_ids": [permission_id("user:manage")]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "role manager granted a permission they do not own: {grant_attempt}"
    );

    // Site-settings delegates cannot inspect or retry the raw transactional mail outbox.
    let (settings_operator_id, settings_operator_token) = register_plain_account(
        &app,
        "delegated_settings_mgr",
        "delegated_settings_mgr@example.test",
    )
    .await;
    let settings_role = create_test_role(
        &app,
        &admin,
        "站点设置员测试",
        vec![permission_id("settings:manage")],
    )
    .await;
    assign_test_role(
        &app,
        &admin,
        settings_operator_id,
        settings_role,
        "delegated_settings_mgr",
        "delegated_settings_mgr@example.test",
    )
    .await;
    let (_, mut site_settings) =
        call(&app, Method::GET, "/api/admin/settings", Some(&admin), None).await;
    let original_settings = site_settings["data"].clone();
    site_settings["data"]["footer_html"] =
        json!("<script>window.__delegated_escalation=1</script>");
    let (status, footer_attempt) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&settings_operator_token),
        Some(site_settings["data"].clone()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "settings delegate modified executable footer HTML: {footer_attempt}"
    );
    let mut ordinary_settings = original_settings.clone();
    ordinary_settings["site_description"] = json!("Updated by delegated settings manager");
    let (status, ordinary_update) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&settings_operator_token),
        Some(ordinary_settings),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "settings delegate could not update ordinary fields: {ordinary_update}"
    );
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/forgot-password",
        None,
        Some(json!({ "email": "admin@hhzx.local" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/emails",
        Some(&settings_operator_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, outbox) = call(
        &app,
        Method::GET,
        "/api/admin/emails?size=100",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "admin outbox read failed: {outbox}");
    let previews: Vec<&str> = outbox["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["body_preview"].as_str())
        .collect();
    assert!(!previews.is_empty());
    assert!(
        previews
            .iter()
            .any(|preview| preview.contains("[REDACTED]"))
    );
    for preview in previews {
        for marker in [
            "reset-password?token=",
            "verify-email?token=",
            "newsletter/confirm?token=",
        ] {
            if let Some(position) = preview.find(marker) {
                assert!(
                    preview[position + marker.len()..].starts_with("[REDACTED]"),
                    "raw one-time token leaked in preview: {preview}"
                );
            }
        }
    }
}

#[tokio::test]
async fn recovery_requires_verified_current_email_and_password_change_revokes_jwt() {
    let app = setup().await;
    let (user_id, token) =
        register_plain_account(&app, "recovery_user", "recovery-old@example.test").await;
    let old_email = "recovery-old@example.test";
    let new_email = "recovery-new@example.test";
    let verify_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq(old_email))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let verify_token = token_after(&verify_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/verify-email",
        None,
        Some(json!({ "token": verify_token })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Obtain a legitimate reset link for the old verified address; changing the address below must
    // make that link unusable.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/forgot-password",
        None,
        Some(json!({ "email": old_email })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let old_reset_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq(old_email))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let old_reset_token = token_after(&old_reset_mail.body_text, "token", &['&', ' ', '\n', '\r']);

    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/auth/profile",
        Some(&token),
        Some(json!({
            "nickname": "recovery_user",
            "email": new_email,
            "avatar": null
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "e-mail change must require the current password"
    );
    let (status, changed) = call(
        &app,
        Method::PUT,
        "/api/auth/profile",
        Some(&token),
        Some(json!({
            "nickname": "recovery_user",
            "email": new_email,
            "avatar": null,
            "current_password": "PlainUser@123456"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "password-confirmed e-mail change failed: {changed}"
    );
    assert_eq!(changed["data"]["user"]["email"], new_email);
    assert_eq!(changed["data"]["user"]["email_verified"], false);

    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/reset-password",
        None,
        Some(json!({
            "token": old_reset_token,
            "new_password": "StaleReset@123456"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a reset token issued for the previous e-mail must be rejected"
    );

    // Direct DB count: an unverified new address must not cause a reset mail to be queued.
    let before_unverified_forgot = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq(new_email))
        .count(&app.db)
        .await
        .unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/forgot-password",
        None,
        Some(json!({ "email": new_email })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let after_unverified_forgot = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq(new_email))
        .count(&app.db)
        .await
        .unwrap();
    assert_eq!(before_unverified_forgot, after_unverified_forgot);

    // Verify the new address, then reset the password. The reset must revoke the previously issued
    // JWT because its password fingerprint no longer matches.
    let new_verify_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq(new_email))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let new_verify_token =
        token_after(&new_verify_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/verify-email",
        None,
        Some(json!({ "token": new_verify_token })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/auth/forgot-password",
        None,
        Some(json!({ "email": new_email })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let new_reset_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq(new_email))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let new_reset_token = token_after(&new_reset_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, reset) = call(
        &app,
        Method::POST,
        "/api/auth/reset-password",
        None,
        Some(json!({
            "token": new_reset_token,
            "new_password": "FreshReset@123456"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "verified reset failed: {reset}");
    let (status, _) = call(&app, Method::GET, "/api/auth/me", Some(&token), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "JWT issued before the password reset must be revoked"
    );
    let _ = login(&app, "recovery_user", "FreshReset@123456").await;
    let stored = user::Entity::find_by_id(user_id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.email.as_deref(), Some(new_email));
    assert!(stored.email_verified);
}

#[tokio::test]
async fn media_dashboard_moderation_and_sync_toggle_are_scoped() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let user_token = login(&app, "user1", "User@123456").await;
    let (_, me) = call(&app, Method::GET, "/api/auth/me", Some(&user_token), None).await;
    let user_id = me["data"]["user"]["id"].as_i64().unwrap();

    let mut png_cursor = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(8, 8)
        .write_to(&mut png_cursor, image::ImageFormat::Png)
        .unwrap();
    let png = png_cursor.into_inner();
    let (status, admin_upload) =
        upload_as(&app, &admin, "admin-owned.png", "image/png", &png).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "admin upload failed: {admin_upload}"
    );
    let admin_media_id = admin_upload["data"]["id"].as_i64().unwrap();
    let (status, user_upload) =
        upload_as(&app, &user_token, "user-owned.png", "image/png", &png).await;
    assert_eq!(status, StatusCode::OK, "user upload failed: {user_upload}");
    let user_media_id = user_upload["data"]["id"].as_i64().unwrap();
    let user_media_url = user_upload["data"]["url"].as_str().unwrap().to_string();

    let (status, user_media) = call(
        &app,
        Method::GET,
        "/api/admin/media?size=100",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "user media list failed: {user_media}"
    );
    let visible = user_media["data"]["items"].as_array().unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0]["id"], user_media_id);
    assert_eq!(visible[0]["uploaded_by"], user_id);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/media/{admin_media_id}"),
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/media/orphans",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/admin/media/cleanup",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, admin_media) = call(
        &app,
        Method::GET,
        "/api/admin/media?size=100",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(admin_media["data"]["items"].as_array().unwrap().len(), 2);

    // Replacing a cover keeps the old URL in a revision; cleanup/delete must respect that reference.
    let (_, categories) = call(&app, Method::GET, "/api/categories", None, None).await;
    let category_id = categories["data"][0]["id"].as_i64().unwrap();
    let (status, created) = call(
        &app,
        Method::POST,
        "/api/admin/articles",
        Some(&user_token),
        Some(json!({
            "title": "Revision cover retention",
            "category_id": category_id,
            "markdown": "body",
            "tags": [],
            "status": 0,
            "cover": user_media_url
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create cover article failed: {created}"
    );
    let article_id = created["data"]["id"].as_i64().unwrap();
    let (status, updated) = call(
        &app,
        Method::PUT,
        &format!("/api/admin/articles/{article_id}"),
        Some(&user_token),
        Some(json!({
            "title": "Revision cover retention",
            "category_id": category_id,
            "markdown": "body",
            "tags": [],
            "status": 0,
            "cover": null
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "update cover article failed: {updated}"
    );
    let (status, protected) = call(
        &app,
        Method::DELETE,
        &format!("/api/admin/media/{user_media_id}"),
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "revision-referenced media was not protected: {protected}"
    );

    // Enable moderation, create a pending comment, and verify dashboards expose it only to
    // comment moderators.
    let (_, mut settings) =
        call(&app, Method::GET, "/api/admin/settings", Some(&admin), None).await;
    settings["data"]["comment_require_approval"] = json!(true);
    let (status, settings_saved) = call(
        &app,
        Method::PUT,
        "/api/admin/settings",
        Some(&admin),
        Some(settings["data"].clone()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "enable moderation failed: {settings_saved}"
    );
    let (status, pending) = call(
        &app,
        Method::POST,
        "/api/articles/1/comments",
        None,
        Some(json!({
            "qq": "123456",
            "content": "pending-private-marker"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create pending comment failed: {pending}"
    );
    assert_eq!(pending["data"]["status"], 0);
    let comment_id = pending["data"]["id"].as_i64().unwrap();
    let manage_token = pending["data"]["manage_token"]
        .as_str()
        .unwrap()
        .to_string();
    let pending_comment_marker = format!("\"comment_id\":{comment_id}");
    let queued_before_approval = notification_jobs::Entity::find()
        .filter(notification_jobs::Column::Kind.eq("comment"))
        .all(&app.db)
        .await
        .unwrap();
    assert!(
        queued_before_approval
            .iter()
            .all(|job| !job.payload.contains(&pending_comment_marker)),
        "pending comment must not be announced before approval"
    );
    let (_, user_dashboard) = call(
        &app,
        Method::GET,
        "/api/admin/dashboard",
        Some(&user_token),
        None,
    )
    .await;
    assert!(
        user_dashboard["data"]["recent_comments"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(user_dashboard["data"]["stats"]["comments_total"], 0);
    assert_eq!(user_dashboard["data"]["stats"]["comments_pending"], 0);
    let (_, admin_dashboard) = call(
        &app,
        Method::GET,
        "/api/admin/dashboard",
        Some(&admin),
        None,
    )
    .await;
    assert!(
        admin_dashboard["data"]["recent_comments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == comment_id && row["qq"] == "123456")
    );
    assert!(
        admin_dashboard["data"]["stats"]["comments_pending"]
            .as_u64()
            .unwrap()
            >= 1
    );

    // An approved comment edited by its guest author goes back to pending moderation.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/api/admin/comments/{comment_id}/approve"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let queued_after_approval = notification_jobs::Entity::find()
        .filter(notification_jobs::Column::Kind.eq("comment"))
        .all(&app.db)
        .await
        .unwrap();
    assert!(
        queued_after_approval
            .iter()
            .any(|job| job.payload.contains(&pending_comment_marker)),
        "approval must enqueue the comment notification"
    );
    let (status, edited) = call_with_comment_token(
        &app,
        Method::PUT,
        &format!("/api/comments/{comment_id}"),
        Some(&manage_token),
        Some(json!({ "content": "edited-after-approval" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "guest edit failed: {edited}");
    assert_eq!(edited["data"]["status"], 0);
    let (_, public_comments) =
        call(&app, Method::GET, "/api/articles/1/comments", None, None).await;
    assert!(
        public_comments["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != comment_id)
    );

    // Creating a sync target with enabled=false must persist false rather than silently enabling it.
    let (status, disabled_target) = call(
        &app,
        Method::POST,
        "/api/admin/sync/targets",
        Some(&admin),
        Some(json!({
            "name": "disabled-webhook-test",
            "platform": "webhook",
            "enabled": false,
            "url": "http://127.0.0.1:9/hook",
            "timeout_secs": 2
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create disabled target failed: {disabled_target}"
    );
    assert_eq!(disabled_target["data"]["enabled"], false);
}

#[tokio::test]
async fn setup_token_is_required_and_concurrent_installs_create_exactly_one_admin() {
    let app = setup_with_config(false, false, None, None, |config| {
        config.setup_token = Some("One-Time-Setup-Token-For-Test".to_string());
    })
    .await;
    let payload = |username: &str, email: &str, token: Option<&str>| {
        let mut body = json!({
            "site_name": "Secure setup test",
            "admin_username": username,
            "admin_email": email,
            "admin_password": "SetupAdmin@123456",
            "admin_nickname": "Installer"
        });
        if let Some(token) = token {
            body["setup_token"] = json!(token);
        }
        body
    };
    let (status, denied) = call(
        &app,
        Method::POST,
        "/api/setup/install",
        None,
        Some(payload("first_installer", "first@example.test", None)),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "install without token: {denied}"
    );
    let token = "One-Time-Setup-Token-For-Test";
    let (first, second) = tokio::join!(
        call(
            &app,
            Method::POST,
            "/api/setup/install",
            None,
            Some(payload(
                "first_installer",
                "first@example.test",
                Some(token)
            ))
        ),
        call(
            &app,
            Method::POST,
            "/api/setup/install",
            None,
            Some(payload(
                "second_installer",
                "second@example.test",
                Some(token)
            ))
        )
    );
    let statuses = [first.0, second.0];
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::OK)
            .count(),
        1,
        "exactly one concurrent installer must succeed: {first:?} {second:?}"
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::CONFLICT)
            .count(),
        1,
        "the losing concurrent installer must receive conflict: {first:?} {second:?}"
    );
}

#[tokio::test]
async fn newsletter_confirmation_tokens_expire_after_24_hours_and_can_be_reissued() {
    let app = setup().await;
    let email = "expiring-subscriber@example.test";
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions",
        None,
        Some(json!({ "email": email })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = subscribers::Entity::find()
        .filter(subscribers::Column::Email.eq(email))
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let mut active: subscribers::ActiveModel = row.into_active_model();
    active.created_at = Set(Some(
        chrono::Utc::now().naive_utc() - chrono::Duration::hours(25),
    ));
    active.update(&app.db).await.unwrap();
    let expired_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq(email))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let expired_token = token_after(&expired_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    let (status, expired_confirm) = call(
        &app,
        Method::POST,
        "/api/subscriptions/confirm",
        None,
        Some(json!({ "token": expired_token })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "expired confirmation was accepted: {expired_confirm}"
    );
    // A new subscribe request restarts the window and issues a fresh token.
    let (status, _) = call(
        &app,
        Method::POST,
        "/api/subscriptions",
        None,
        Some(json!({ "email": email })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let fresh_mail = email_outbox::Entity::find()
        .filter(email_outbox::Column::ToEmail.eq(email))
        .order_by_desc(email_outbox::Column::Id)
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let fresh_token = token_after(&fresh_mail.body_text, "token", &['&', ' ', '\n', '\r']);
    assert_ne!(expired_token, fresh_token);
    let (status, fresh_confirm) = call(
        &app,
        Method::POST,
        "/api/subscriptions/confirm",
        None,
        Some(json!({ "token": fresh_token })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "fresh confirmation failed: {fresh_confirm}"
    );
    let stored = subscribers::Entity::find()
        .filter(subscribers::Column::Email.eq(email))
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.status, "confirmed");
}

#[tokio::test]
async fn webmail_sends_to_local_mailboxes_and_records_sent_folder() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let user = login(&app, "user1", "User@123456").await;

    let (status, sent) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["hhzx@hhzx.local"],
            "cc": ["user1@hhzx.local"],
            "bcc": [],
            "subject": "Local mailbox delivery from webmail",
            "body_text": "Hello from the Rust mail system.\nSecond line."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "webmail send failed: {sent}");
    assert_eq!(sent["data"]["status"], "sent");
    assert_eq!(sent["data"]["from_email"], "user1@hhzx.local");
    assert_eq!(sent["data"]["to_emails"][0], "hhzx@hhzx.local");
    assert_eq!(sent["data"]["cc_emails"][0], "user1@hhzx.local");
    assert!(sent["data"]["sent_at"].is_string());
    assert!(
        sent["data"]["message_id"]
            .as_str()
            .unwrap()
            .contains("@mail.test>")
    );
    let sent_id = sent["data"]["id"].as_i64().unwrap();

    // Both local To and Cc recipients receive independent copies in their real inbox.
    let (_, admin_inbox) = call(
        &app,
        Method::GET,
        "/api/inbox/messages?size=50",
        Some(&admin),
        None,
    )
    .await;
    let admin_copy = admin_inbox["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["subject"] == "Local mailbox delivery from webmail")
        .cloned()
        .expect("administrator mailbox did not receive the local message");
    assert_eq!(admin_copy["from_email"], "user1@hhzx.local");
    let (_, admin_detail) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/messages/{}", admin_copy["id"]),
        Some(&admin),
        None,
    )
    .await;
    assert!(
        admin_detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("Hello from the Rust mail system.")
    );
    let (_, user_inbox) = call(
        &app,
        Method::GET,
        "/api/inbox/messages?size=50",
        Some(&user),
        None,
    )
    .await;
    assert!(
        user_inbox["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["subject"] == "Local mailbox delivery from webmail")
    );

    // Sent folder belongs to the sender. Another account cannot read or delete it.
    let (status, sent_list) = call(
        &app,
        Method::GET,
        "/api/inbox/sent?size=50",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "sent list failed: {sent_list}");
    assert_eq!(sent_list["data"]["delivery_mode"], "outbox");
    assert_eq!(sent_list["data"]["delivery_available"], false);
    assert!(
        sent_list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == sent_id && item["status"] == "sent")
    );
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/sent/{sent_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/inbox/sent/{sent_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Without relay or direct delivery configured, external mail is recorded as outbox only.
    let (status, queued) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["external@example.test"],
            "subject": "Queued external mail",
            "body_text": "Waiting for an outbound transport."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "external queue failed: {queued}");
    assert_eq!(queued["data"]["status"], "outbox");
    let queued_id = queued["data"]["id"].as_i64().unwrap();
    let (status, retry_error) = call(
        &app,
        Method::POST,
        &format!("/api/inbox/sent/{queued_id}/retry"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        retry_error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("尚未配置")
    );

    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/inbox/sent/{sent_id}"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn webmail_direct_mx_delivery_uses_lettre_and_retry_records_failures() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_port = listener.local_addr().unwrap().port();
    let mock_server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read_half, mut write_half) = tokio::io::split(stream);
        let mut reader = tokio::io::BufReader::new(read_half);
        write_half
            .write_all(b"220 mock-mx ESMTP\r\n")
            .await
            .unwrap();
        let mut commands = Vec::new();
        let mut data = String::new();
        let mut in_data = false;
        loop {
            let mut line = String::new();
            let read = reader.read_line(&mut line).await.unwrap();
            if read == 0 {
                break;
            }
            if in_data {
                if line == ".\r\n" || line == ".\n" {
                    in_data = false;
                    write_half.write_all(b"250 2.0.0 queued\r\n").await.unwrap();
                } else {
                    data.push_str(&line);
                }
                continue;
            }
            let upper = line.trim().to_ascii_uppercase();
            commands.push(line.trim().to_string());
            if upper.starts_with("EHLO") {
                write_half
                    .write_all(b"250-mock-mx\r\n250 SIZE 10485760\r\n")
                    .await
                    .unwrap();
            } else if upper.starts_with("HELO") {
                write_half.write_all(b"250 mock-mx\r\n").await.unwrap();
            } else if upper.starts_with("MAIL FROM") || upper.starts_with("RCPT TO") {
                write_half.write_all(b"250 2.1.0 OK\r\n").await.unwrap();
            } else if upper == "DATA" {
                write_half
                    .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                    .await
                    .unwrap();
                in_data = true;
            } else if upper.starts_with("QUIT") {
                write_half.write_all(b"221 Bye\r\n").await.unwrap();
                break;
            } else {
                write_half.write_all(b"250 OK\r\n").await.unwrap();
            }
        }
        (commands, data)
    });

    let app = setup_with_config(true, false, None, None, move |config| {
        config.mail_direct_delivery = true;
        config.mail_direct_smtp_port = mock_port;
        config.mail_direct_mx_override = Some("127.0.0.1".to_string());
        config.mail_hostname = "mail.test".to_string();
    })
    .await;
    let user = login(&app, "user1", "User@123456").await;
    let (status, sent) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["external@example.test"],
            "subject": "Direct MX delivery through Lettre",
            "body_text": "Hello via direct MX transport.",
            "body_html": "<p style=\"color: #234567\"><b>Hello</b> via Lettre rich HTML.</p><script>steal()</script>",
            "attachments": [{
                "filename": "data.bin",
                "content_type": "application/octet-stream",
                "data_base64": "AAECAwQ="
            }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "direct send failed: {sent}");
    assert_eq!(sent["data"]["status"], "sent");
    assert_eq!(sent["data"]["attempts"], 1);
    assert!(sent["data"]["sent_at"].is_string());
    let (commands, data) = mock_server.await.unwrap();
    let joined = commands.join("\n");
    assert!(
        joined.contains("MAIL FROM:<user1@hhzx.local>"),
        "unexpected MAIL FROM: {joined}"
    );
    assert!(
        joined.contains("RCPT TO:<external@example.test>"),
        "unexpected RCPT TO: {joined}"
    );
    assert!(data.contains("Subject: Direct MX delivery through Lettre"));
    assert!(data.contains("Hello via direct MX transport."));
    let lowered = data.to_ascii_lowercase();
    assert!(lowered.contains("content-type: multipart/mixed"));
    assert!(lowered.contains("content-type: multipart/alternative"));
    assert!(lowered.contains("content-type: text/html"));
    assert!(lowered.contains("content-disposition: attachment"));
    assert!(lowered.contains("filename=\"data.bin\""));
    assert!(lowered.contains("content-type: application/octet-stream"));
    assert!(lowered.contains("content-transfer-encoding: base64"));
    assert!(data.contains("AAECAwQ="));
    assert!(!data.contains("steal()"));

    // The mock MX has stopped listening. A second external send must fail transiently, be kept in
    // the Sent folder with failure details, and a manual retry must increment attempts.
    let (status, failed) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["external2@example.test"],
            "subject": "Direct MX failure path",
            "body_text": "This one should be retried."
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "failed send request broke: {failed}"
    );
    assert_eq!(failed["data"]["status"], "failed", "{failed}");
    assert!(failed["data"]["error"].as_str().unwrap().contains("直投"));
    let failed_id = failed["data"]["id"].as_i64().unwrap();
    let (status, retried) = call(
        &app,
        Method::POST,
        &format!("/api/inbox/sent/{failed_id}/retry"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "retry failed: {retried}");
    assert_eq!(retried["data"]["status"], "failed");
    assert!(retried["data"]["attempts"].as_i64().unwrap() >= 2);
}

fn count_files_recursively(path: &std::path::Path) -> usize {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                count_files_recursively(&path)
            } else {
                1
            }
        })
        .sum()
}

#[tokio::test]
async fn webmail_rich_html_and_attachments_are_delivered_downloadable_and_cleaned_up() {
    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let user = login(&app, "user1", "User@123456").await;

    let (status, invalid) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["hhzx@hhzx.local"],
            "subject": "Invalid attachment encoding",
            "body_text": "body",
            "attachments": [{"filename": "bad.bin", "data_base64": "!!not-base64!!"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "invalid base64: {invalid}");
    assert!(invalid["message"].as_str().unwrap().contains("Base64"));

    let subject = "富文本与附件：Rust 邮局完整发件";
    let (status, sent) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["hhzx@hhzx.local"],
            "subject": subject,
            "body_text": "",
            "body_html": "<p style=\"text-align: center; color: #345678\"><b>加粗内容</b> 与普通文本</p><ul><li>列表一</li><li>列表二</li></ul><script>alert('xss')</script><a href=\"javascript:alert(1)\" onclick=\"bad()\">坏链接</a>",
            "attachments": [
                {"filename": "报告.txt", "content_type": "text/plain", "data_base64": "aGVsbG8gYXR0YWNobWVudA=="},
                {"filename": "../../数据.bin", "content_type": "application/octet-stream", "data_base64": "AAECAwQ="}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rich send failed: {sent}");
    assert_eq!(sent["data"]["status"], "sent");
    let sent_attachments = sent["data"]["attachments"].as_array().unwrap();
    assert_eq!(sent_attachments.len(), 2);
    assert_eq!(sent_attachments[0]["filename"], "报告.txt");
    assert_eq!(sent_attachments[0]["size_bytes"], 16);
    assert_eq!(sent_attachments[1]["filename"], "数据.bin");
    assert_eq!(
        sent_attachments[1]["content_type"],
        "application/octet-stream"
    );
    let sent_id = sent["data"]["id"].as_i64().unwrap();
    let sent_attachment_id = sent_attachments[0]["id"].as_i64().unwrap();
    let html = sent["data"]["body_html"].as_str().unwrap();
    assert!(html.contains("font-family:system-ui"));
    assert!(html.contains("<b>加粗内容</b>"));
    assert!(html.contains("<ul>"));
    assert!(html.contains("color:#345678") || html.contains("color: #345678"));
    assert!(html.contains("text-align:center") || html.contains("text-align: center"));
    assert!(!html.contains("script"));
    assert!(!html.contains("javascript:"));
    assert!(!html.contains("onclick"));
    // Plain fallback was derived from sanitized HTML when omitted by the rich-text client.
    assert!(
        sent["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("加粗内容")
    );
    assert!(
        !sent["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("alert")
    );

    let (status, sent_detail) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/sent/{sent_id}"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        sent_detail["data"]["attachments"].as_array().unwrap().len(),
        2
    );

    let (_, admin_inbox) = call(
        &app,
        Method::GET,
        "/api/inbox/messages?size=50",
        Some(&admin),
        None,
    )
    .await;
    let inbox_id = admin_inbox["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["subject"] == subject)
        .expect("rich local message missing from recipient inbox")["id"]
        .as_i64()
        .unwrap();
    let (_, detail) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/messages/{inbox_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(detail["data"]["attachments"].as_array().unwrap().len(), 2);
    assert_eq!(detail["data"]["attachments"][0]["filename"], "报告.txt");
    assert!(
        detail["data"]["body_html"]
            .as_str()
            .unwrap()
            .contains("<b>加粗内容</b>")
    );
    assert!(
        !detail["data"]["body_html"]
            .as_str()
            .unwrap()
            .contains("<script")
    );

    let folder = app.upload_dir.join("mail-attachments");
    assert_eq!(
        count_files_recursively(&folder),
        2,
        "one immutable blob per unique content"
    );
    let download = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!(
                    "/api/inbox/messages/{inbox_id}/attachments/{}",
                    detail["data"]["attachments"][0]["id"]
                ))
                .header("authorization", format!("Bearer {admin}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(download.status(), StatusCode::OK);
    let headers = download.headers().clone();
    assert_eq!(headers.get("content-type").unwrap(), "text/plain");
    assert_eq!(headers.get("cache-control").unwrap(), "private, no-store");
    assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    let disposition = headers
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(disposition.starts_with("attachment; filename="));
    assert!(disposition.contains("filename*=UTF-8''%E6%8A%A5%E5%91%8A.txt"));
    let bytes = to_bytes(download.into_body(), usize::MAX).await.unwrap();
    assert_eq!(bytes.as_ref(), b"hello attachment");

    // A different signed-in user cannot read attachments from this inbox copy.
    let forbidden = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!(
                    "/api/inbox/messages/{inbox_id}/attachments/{}",
                    detail["data"]["attachments"][0]["id"]
                ))
                .header("authorization", format!("Bearer {user}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::NOT_FOUND);

    // The sender can download from the Sent copy; deletion is reference-aware.
    let sent_download = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!(
                    "/api/inbox/sent/{sent_id}/attachments/{sent_attachment_id}"
                ))
                .header("authorization", format!("Bearer {user}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sent_download.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(sent_download.into_body(), usize::MAX)
            .await
            .unwrap()
            .as_ref(),
        b"hello attachment"
    );

    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/inbox/messages/{inbox_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        count_files_recursively(&folder),
        2,
        "Sent copy still references blobs"
    );
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/api/inbox/sent/{sent_id}"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        count_files_recursively(&folder),
        0,
        "unreferenced blobs are removed"
    );
}

#[tokio::test]
async fn mail_diagnostics_runs_real_smtp_roundtrip_and_reports_each_layer() {
    use hhzx_blog_api::services::{inbound_mail, mta_settings::InboundRuntimeConfig};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = setup_with_config(true, false, None, None, move |config| {
        config.inbound_smtp.enabled = true;
        config.inbound_smtp.bind = "127.0.0.1".to_string();
        config.inbound_smtp.port = port;
        config.inbound_smtp.hostname = "mx.hhzx.test".to_string();
        config.mail_direct_delivery = true;
        config.mail_direct_smtp_port = port;
        config.mail_direct_mx_override = Some("127.0.0.1".to_string());
        config.mail_hostname = "mail.hhzx.test".to_string();
        config.mail_public_ip = Some("191.124.153.54".to_string());
    })
    .await;
    let server_state = app.state.clone();
    let runtime = Arc::new(InboundRuntimeConfig {
        hostname: app.state.config.inbound_smtp.hostname.clone(),
        max_message_bytes: app.state.config.inbound_smtp.max_message_bytes,
        max_recipients: app.state.config.inbound_smtp.max_recipients,
        timeout_secs: app.state.config.inbound_smtp.timeout_secs,
    });
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        inbound_mail::serve_with_config(listener, server_state, runtime, shutdown_rx).await;
    });

    let user = login(&app, "user1", "User@123456").await;
    let (status, report) = call(
        &app,
        Method::POST,
        "/api/inbox/diagnostics",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "diagnostics failed: {report}");
    let data = &report["data"];
    assert_eq!(
        data["status"], "ok",
        "unexpected diagnostics report: {report}"
    );
    assert_eq!(data["mailbox"]["address"], "user1@hhzx.local");
    assert_eq!(data["delivery_mode"], "direct");
    assert!(data["duration_ms"].is_number());
    let checks = data["checks"].as_array().unwrap();
    let status_of = |id: &str| {
        checks
            .iter()
            .find(|item| item["id"] == id)
            .unwrap_or_else(|| panic!("missing check {id}: {report}"))["status"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(status_of("mailbox"), "pass");
    assert_eq!(status_of("inbound"), "pass");
    assert_eq!(status_of("outbound_channel"), "pass");
    assert_eq!(status_of("external_route"), "skip");
    assert_eq!(status_of("roundtrip"), "pass");
    let subject = data["test_subject"].as_str().unwrap().to_string();
    assert!(subject.starts_with("[收发信自检] "));
    let message_id = data["test_message_id"].as_i64().unwrap();

    let (status, detail) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/messages/{message_id}"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "diagnostic mail not readable: {detail}"
    );
    assert_eq!(detail["data"]["subject"], subject);
    assert_eq!(detail["data"]["from_email"], "user1@hhzx.local");
    assert!(
        detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("真实 SMTP 网络投递")
    );
    assert!(
        detail["data"]["body_html"]
            .as_str()
            .unwrap()
            .contains("font-family")
    );

    let _ = shutdown_tx.send(());
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), server).await;
}

#[tokio::test]
async fn admin_inbound_config_exposes_concrete_dns_records() {
    let app = setup_with_config(true, false, None, None, |config| {
        config.mail_public_ip = Some("191.124.153.54".to_string());
    })
    .await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (status, policy) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/config",
        Some(&admin),
        Some(json!({"domain": "hhzx.top", "auto_assign": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "policy update failed: {policy}");
    let (status, updated) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        Some(json!({
            "enabled": true,
            "hostname": "mail.hhzx.top",
            "max_message_mb": 10,
            "max_recipients": 25,
            "timeout_secs": 60,
            "tls_mode": "opportunistic"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "inbound update failed: {updated}");
    assert_eq!(updated["data"]["public_ip"], "191.124.153.54");
    let records = updated["data"]["dns_guide"].as_array().unwrap();
    let find = |record_type: &str, host: &str| {
        records
            .iter()
            .find(|item| item["record_type"] == record_type && item["host"] == host)
            .unwrap_or_else(|| panic!("missing {record_type} {host}: {updated}"))
            .clone()
    };
    assert_eq!(find("MX", "@")["value"], "mail.hhzx.top");
    assert!(
        find("MX", "@")["note"]
            .as_str()
            .unwrap()
            .contains("优先级 10")
    );
    assert_eq!(find("A", "mail")["value"], "191.124.153.54");
    assert_eq!(find("TXT", "@")["value"], "v=spf1 ip4:191.124.153.54 ~all");
    assert_eq!(
        find("TXT", "_dmarc")["value"],
        "v=DMARC1; p=none; rua=mailto:admin@hhzx.top"
    );
    assert_eq!(find("PTR", "191.124.153.54")["value"], "mail.hhzx.top");

    let (status, loaded) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loaded["data"]["dns_guide"].as_array().unwrap().len(), 5);
}

#[tokio::test]
async fn inbound_smtp_attachment_is_stored_and_downloadable_from_inbox() {
    use hhzx_blog_api::services::{inbound_mail, mta_settings::InboundRuntimeConfig};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = setup_with_config(true, false, None, None, |config| {
        config.inbound_smtp.enabled = true;
        config.inbound_smtp.bind = "127.0.0.1".to_string();
        config.inbound_smtp.port = port;
        config.inbound_smtp.hostname = "mx.hhzx.test".to_string();
    })
    .await;
    let server_state = app.state.clone();
    let runtime = Arc::new(InboundRuntimeConfig {
        hostname: app.state.config.inbound_smtp.hostname.clone(),
        max_message_bytes: app.state.config.inbound_smtp.max_message_bytes,
        max_recipients: app.state.config.inbound_smtp.max_recipients,
        timeout_secs: app.state.config.inbound_smtp.timeout_secs,
    });
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        inbound_mail::serve_with_config(listener, server_state, runtime, shutdown_rx).await;
    });

    let (mut reader, mut writer) = smtp_connect(port).await;
    let (code, _) = smtp_command(&mut reader, &mut writer, "EHLO client.example.test").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(
        &mut reader,
        &mut writer,
        "MAIL FROM:<sender@example.test> SIZE=2048",
    )
    .await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "RCPT TO:<hhzx@hhzx.local>").await;
    assert_eq!(code, 250);
    let (code, _) = smtp_command(&mut reader, &mut writer, "DATA").await;
    assert_eq!(code, 354);
    smtp_write(
        &mut writer,
        concat!(
            "From: External Sender <sender@example.test>\r\n",
            "To: hhzx@hhzx.local\r\n",
            "Subject: Inbound MIME attachment\r\n",
            "Message-ID: <inbound-attachment-1@example.test>\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"mix\"\r\n",
            "\r\n",
            "--mix\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "\r\n",
            "<p>Hello <b>attachment</b> recipient.</p>\r\n",
            "--mix\r\n",
            "Content-Type: application/pdf\r\n",
            "Content-Disposition: attachment; filename=\"report.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "JVBERi0xLjQK\r\n",
            "--mix--\r\n",
            ".\r\n"
        ),
    )
    .await;
    let (code, lines) = smtp_read_response(&mut reader).await;
    assert_eq!(code, 250, "attachment message not accepted: {lines:?}");
    smtp_command(&mut reader, &mut writer, "QUIT").await;

    let admin = login(&app, "hhzx", "Admin@123456").await;
    let (_, inbox) = call(
        &app,
        Method::GET,
        "/api/inbox/messages?size=50",
        Some(&admin),
        None,
    )
    .await;
    let inbox_id = inbox["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["subject"] == "Inbound MIME attachment")
        .expect("inbound attachment message missing")["id"]
        .as_i64()
        .unwrap();
    let (status, detail) = call(
        &app,
        Method::GET,
        &format!("/api/inbox/messages/{inbox_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "detail failed: {detail}");
    let attachments = detail["data"]["attachments"].as_array().unwrap();
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0]["filename"], "report.pdf");
    assert_eq!(attachments[0]["content_type"], "application/pdf");
    assert_eq!(attachments[0]["size_bytes"], 9);
    let attachment_id = attachments[0]["id"].as_i64().unwrap();
    assert!(
        !detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("%PDF")
    );
    assert!(
        detail["data"]["body_text"]
            .as_str()
            .unwrap()
            .contains("attachment")
    );

    let download = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!(
                    "/api/inbox/messages/{inbox_id}/attachments/{attachment_id}"
                ))
                .header("authorization", format!("Bearer {admin}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(download.status(), StatusCode::OK);
    assert_eq!(
        download.headers().get("content-type").unwrap(),
        "application/pdf"
    );
    let bytes = to_bytes(download.into_body(), usize::MAX).await.unwrap();
    assert_eq!(bytes.as_ref(), b"%PDF-1.4\n");
    let _ = shutdown_tx.send(());
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), server).await;
}

#[tokio::test]
async fn admin_runtime_config_changes_transport_limits_and_dns_without_restart() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_port = listener.local_addr().unwrap().port();
    let mock_server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read_half, mut write_half) = tokio::io::split(stream);
        let mut reader = tokio::io::BufReader::new(read_half);
        write_half
            .write_all(b"220 runtime-mock ESMTP\r\n")
            .await
            .unwrap();
        let mut commands = Vec::new();
        let mut data = String::new();
        let mut in_data = false;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).await.unwrap() == 0 {
                break;
            }
            if in_data {
                if line == ".\r\n" || line == ".\n" {
                    in_data = false;
                    write_half.write_all(b"250 queued\r\n").await.unwrap();
                } else {
                    data.push_str(&line);
                }
                continue;
            }
            let upper = line.trim().to_ascii_uppercase();
            commands.push(line.trim().to_string());
            if upper.starts_with("EHLO") {
                write_half
                    .write_all(b"250-runtime-mock\r\n250 SIZE 10485760\r\n")
                    .await
                    .unwrap();
            } else if upper.starts_with("HELO") {
                write_half.write_all(b"250 runtime-mock\r\n").await.unwrap();
            } else if upper.starts_with("MAIL FROM") || upper.starts_with("RCPT TO") {
                write_half.write_all(b"250 OK\r\n").await.unwrap();
            } else if upper == "DATA" {
                write_half.write_all(b"354 send data\r\n").await.unwrap();
                in_data = true;
            } else if upper.starts_with("QUIT") {
                write_half.write_all(b"221 Bye\r\n").await.unwrap();
                break;
            } else {
                write_half.write_all(b"250 OK\r\n").await.unwrap();
            }
        }
        (commands, data)
    });

    let app = setup().await;
    let admin = login(&app, "hhzx", "Admin@123456").await;
    let user = login(&app, "user1", "User@123456").await;
    let (status, initial) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/delivery-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "initial runtime config failed: {initial}"
    );
    assert_eq!(initial["data"]["mode"], "outbox");
    assert_eq!(initial["data"]["limits"]["outbound_max_attachments"], 10);
    assert_eq!(initial["data"]["limits"]["outbound_max_total_mb"], 8);
    assert_eq!(initial["data"]["limits"]["inbound_max_attachments"], 20);
    assert_eq!(initial["data"]["diagnostic_probe_domain"], "qq.com");
    assert!(initial["data"].get("relay_password").is_none());

    let limits = json!({
        "outbound_max_attachments": 1,
        "outbound_max_total_mb": 1,
        "inbound_max_attachments": 2,
        "inbound_max_single_mb": 1,
        "inbound_max_total_mb": 2
    });
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/delivery-config",
        Some(&admin),
        Some(json!({
            "mode": "direct",
            "hostname": "mail.runtime.test",
            "default_from": "Hhzx Runtime <no-reply@runtime.test>",
            "direct_port": mock_port,
            "direct_mx_override": "127.0.0.1",
            "relay_host": "smtp.relay.test",
            "relay_port": 587,
            "relay_username": "relay-user",
            "relay_password": "super-secret-relay-pass",
            "clear_relay_password": false,
            "relay_starttls": true,
            "public_ip": "203.0.113.77",
            "diagnostic_probe_domain": "",
            "limits": limits
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "save runtime config failed: {saved}"
    );
    assert_eq!(saved["data"]["mode"], "direct");
    assert_eq!(saved["data"]["hostname"], "mail.runtime.test");
    assert_eq!(saved["data"]["direct_port"], mock_port);
    assert_eq!(
        saved["data"]["default_from"],
        "Hhzx Runtime <no-reply@runtime.test>"
    );
    assert_eq!(saved["data"]["relay_host"], "smtp.relay.test");
    assert_eq!(saved["data"]["relay_username"], "relay-user");
    assert_eq!(saved["data"]["relay_password_configured"], true);
    assert_eq!(saved["data"]["public_ip"], "203.0.113.77");
    assert!(saved["data"]["diagnostic_probe_domain"].is_null());
    assert_eq!(saved["data"]["limits"], limits);
    assert!(!saved.to_string().contains("super-secret-relay-pass"));
    let (status, loaded) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/delivery-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loaded["data"]["limits"]["outbound_max_total_mb"], 1);
    assert!(!loaded.to_string().contains("super-secret-relay-pass"));

    // DNS checklist uses the admin-edited public IP immediately.
    let (status, inbound) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "inbound config failed: {inbound}");
    assert_eq!(inbound["data"]["public_ip"], "203.0.113.77");
    let guide = inbound["data"]["dns_guide"].as_array().unwrap();
    assert!(
        guide
            .iter()
            .any(|row| row["record_type"] == "A" && row["value"] == "203.0.113.77")
    );
    assert!(
        guide.iter().any(
            |row| row["record_type"] == "TXT" && row["value"] == "v=spf1 ip4:203.0.113.77 ~all"
        )
    );
    assert!(
        guide
            .iter()
            .any(|row| row["record_type"] == "PTR" && row["host"] == "203.0.113.77")
    );

    // The user-facing inbox exposes the same runtime mode and limits for the composer.
    let (status, inbox) = call(
        &app,
        Method::GET,
        "/api/inbox/messages?size=10",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(inbox["data"]["delivery_mode"], "direct");
    assert_eq!(inbox["data"]["delivery_available"], true);
    assert_eq!(inbox["data"]["limits"]["outbound_max_attachments"], 1);
    assert_eq!(inbox["data"]["limits"]["outbound_max_total_mb"], 1);

    // Backend enforcement follows the edited limits, not hardcoded defaults.
    let (status, too_many) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["user1@hhzx.local"],
            "subject": "Runtime attachment count",
            "body_text": "count should be rejected",
            "attachments": [
                {"filename": "a.txt", "data_base64": "YQ=="},
                {"filename": "b.txt", "data_base64": "Yg=="}
            ]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "count limit not applied: {too_many}"
    );
    assert!(
        too_many["message"]
            .as_str()
            .unwrap()
            .contains("附件最多 1 个")
    );
    let huge = "A".repeat(((1024 * 1024) / 3) * 4 + 8);
    let (status, too_large) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["user1@hhzx.local"],
            "subject": "Runtime attachment total",
            "body_text": "total should be rejected",
            "attachments": [{"filename": "huge.bin", "data_base64": huge}]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "total limit not applied: {too_large}"
    );
    assert!(
        too_large["message"]
            .as_str()
            .unwrap()
            .contains("附件合计不能超过 1 MB")
    );

    // Switching to direct mode takes effect for the very next send with no restart. The edited
    // port/override/hostname are used by the real Lettre worker.
    let (status, external) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["external@example.test"],
            "subject": "Admin runtime direct delivery",
            "body_text": "Delivered using the admin-edited direct MX settings.",
            "attachments": [{"filename": "a.txt", "data_base64": "YQ=="}]
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "runtime direct send failed: {external}"
    );
    assert_eq!(external["data"]["status"], "sent", "{external}");
    assert_eq!(external["data"]["attempts"], 1);
    let (commands, data) = mock_server.await.unwrap();
    let joined = commands.join("\n");
    assert!(joined.contains("MAIL FROM:<user1@hhzx.local>"), "{joined}");
    assert!(
        joined.contains("RCPT TO:<external@example.test>"),
        "{joined}"
    );
    assert!(data.contains("Subject: Admin runtime direct delivery"));
    assert!(data.contains("Content-Disposition: attachment"));

    // Admin-edited relay credentials persist without being returned. A blank password keeps the
    // existing secret; explicit clear removes it. The mode switch itself is immediate.
    let (status, outbox_mode) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/delivery-config",
        Some(&admin),
        Some(json!({
            "mode": "outbox",
            "hostname": "mail.runtime.test",
            "default_from": "Hhzx Runtime <no-reply@runtime.test>",
            "direct_port": mock_port,
            "direct_mx_override": "",
            "relay_host": "smtp.relay.test",
            "relay_port": 587,
            "relay_username": "relay-user",
            "relay_password": "",
            "clear_relay_password": false,
            "relay_starttls": false,
            "public_ip": "203.0.113.77",
            "diagnostic_probe_domain": "example.org",
            "limits": limits
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "switch to outbox failed: {outbox_mode}"
    );
    assert_eq!(outbox_mode["data"]["mode"], "outbox");
    assert_eq!(outbox_mode["data"]["relay_password_configured"], true);
    assert_eq!(outbox_mode["data"]["relay_starttls"], false);
    assert_eq!(
        outbox_mode["data"]["diagnostic_probe_domain"],
        "example.org"
    );
    let (status, queued) = call(
        &app,
        Method::POST,
        "/api/inbox/send",
        Some(&user),
        Some(json!({
            "to": ["external2@example.test"],
            "subject": "No transport after runtime switch",
            "body_text": "Only recorded in Sent."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(queued["data"]["status"], "outbox", "{queued}");

    let (status, cleared) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/delivery-config",
        Some(&admin),
        Some(json!({
            "mode": "outbox",
            "hostname": "mail.runtime.test",
            "default_from": "Hhzx Runtime <no-reply@runtime.test>",
            "direct_port": 25,
            "direct_mx_override": "",
            "relay_host": "",
            "relay_port": 587,
            "relay_username": "",
            "relay_password": "",
            "clear_relay_password": true,
            "relay_starttls": true,
            "public_ip": "",
            "diagnostic_probe_domain": "",
            "limits": limits
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "clear relay password failed: {cleared}"
    );
    assert_eq!(cleared["data"]["relay_password_configured"], false);
    assert_eq!(cleared["data"]["relay_host"], "");
    assert!(cleared["data"]["public_ip"].is_null());
    let (_, after_clear) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/inbound-config",
        Some(&admin),
        None,
    )
    .await;
    assert!(after_clear["data"]["public_ip"].is_null());
    let (status, bad) = call(
        &app,
        Method::PUT,
        "/api/admin/mailboxes/delivery-config",
        Some(&admin),
        Some(json!({
            "mode": "relay",
            "hostname": "mail.runtime.test",
            "default_from": "Hhzx Runtime <no-reply@runtime.test>",
            "direct_port": 25,
            "relay_host": "",
            "relay_port": 587,
            "relay_starttls": true,
            "limits": limits
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "relay without host should fail: {bad}"
    );

    // Only admins with mailbox:manage can view or edit the runtime configuration.
    let (status, _) = call(
        &app,
        Method::GET,
        "/api/admin/mailboxes/delivery-config",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
