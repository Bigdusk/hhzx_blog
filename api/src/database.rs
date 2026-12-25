use std::time::Duration;

use anyhow::{Context, bail};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectOptions, ConnectionTrait, Database, DatabaseConnection,
    EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter, Set,
};

use crate::{
    entity::{
        article, article_tags, category, comment, k_v, permissions, roles, roles_permissions, tags,
        timeline, user, user_roles,
    },
    utils::{now, password::hash_password},
};

pub fn is_sqlite(database_url: &str) -> bool {
    database_url.starts_with("sqlite:")
}

pub async fn connect(database_url: &str) -> anyhow::Result<DatabaseConnection> {
    let sqlite = is_sqlite(database_url);
    let mut options = ConnectOptions::new(database_url.to_string());
    if sqlite {
        options
            .max_connections(1)
            .min_connections(1)
            .connect_timeout(Duration::from_secs(8))
            .acquire_timeout(Duration::from_secs(8))
            .sqlx_logging(false);
    } else {
        options
            .max_connections(20)
            .min_connections(1)
            .connect_timeout(Duration::from_secs(8))
            .acquire_timeout(Duration::from_secs(8))
            .idle_timeout(Duration::from_secs(600))
            .max_lifetime(Duration::from_secs(1800))
            .sqlx_logging(false);
    }

    Database::connect(options)
        .await
        .with_context(|| "数据库连接失败，请检查 DATABASE_URL 与数据库服务")
}

/// Prepare local SQLite schema, run versioned migrations and ensure base RBAC rows.
/// Demo content is NEVER inserted automatically; run `cargo run --bin seed_demo` explicitly.
pub async fn bootstrap(db: &DatabaseConnection, database_url: &str) -> anyhow::Result<()> {
    if is_sqlite(database_url) {
        let statements: Vec<&str> = SQLITE_SCHEMA
            .split(';')
            .map(str::trim)
            .filter(|sql| !sql.is_empty())
            .collect();
        // Create tables first; indexes may reference columns that only exist after
        // the versioned migration has added them to an older database.
        for statement in statements.iter().filter(|sql| {
            !sql.starts_with("CREATE INDEX") && !sql.starts_with("CREATE UNIQUE INDEX")
        }) {
            db.execute_unprepared(statement)
                .await
                .with_context(|| format!("初始化 SQLite 表失败: {statement}"))?;
        }
        crate::migrations::run_migrations(db).await?;
        for statement in statements
            .iter()
            .filter(|sql| sql.starts_with("CREATE INDEX") || sql.starts_with("CREATE UNIQUE INDEX"))
        {
            db.execute_unprepared(statement)
                .await
                .with_context(|| format!("初始化 SQLite 索引失败: {statement}"))?;
        }
    } else {
        crate::migrations::run_migrations(db).await?;
    }
    ensure_base_rbac(db).await?;
    backfill_article_fields(db).await?;
    Ok(())
}

const SQLITE_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS user (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    password TEXT NOT NULL,
    email TEXT UNIQUE,
    nickname TEXT,
    avatar TEXT,
    create_time DATETIME,
    update_time DATETIME,
    email_verified BOOLEAN NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS category (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    category_name TEXT NOT NULL,
    ioc TEXT,
    create_time DATETIME,
    update_time DATETIME
);
CREATE TABLE IF NOT EXISTS article (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER,
    category_id INTEGER,
    article_tags TEXT,
    title TEXT NOT NULL,
    cover TEXT,
    router TEXT,
    markdown TEXT,
    html TEXT,
    publish_time DATETIME,
    update_time DATETIME,
    status INTEGER NOT NULL DEFAULT 0,
    views INTEGER DEFAULT 0,
    likes INTEGER DEFAULT 0,
    slug TEXT,
    seo_title TEXT,
    seo_description TEXT,
    seo_keywords TEXT,
    og_image TEXT,
    canonical_url TEXT,
    preview_token TEXT,
    deleted_at DATETIME
);
CREATE UNIQUE INDEX IF NOT EXISTS ux_article_slug ON article(slug);
CREATE UNIQUE INDEX IF NOT EXISTS ux_article_preview_token ON article(preview_token);
CREATE TABLE IF NOT EXISTS tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tag_name TEXT NOT NULL UNIQUE,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL
);
CREATE TABLE IF NOT EXISTS article_tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    article_id INTEGER NOT NULL,
    tag_id INTEGER NOT NULL,
    UNIQUE(article_id, tag_id)
);
CREATE TABLE IF NOT EXISTS comment (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    comment_id INTEGER,
    article_id INTEGER NOT NULL,
    user_id INTEGER,
    qq TEXT NOT NULL,
    web_url TEXT,
    content TEXT NOT NULL,
    create_time DATETIME,
    update_time DATETIME,
    status INTEGER NOT NULL DEFAULT 1,
    manage_token_hash TEXT,
    ip TEXT
);
CREATE TABLE IF NOT EXISTS permissions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    permission_name TEXT NOT NULL UNIQUE,
    description TEXT
);
CREATE TABLE IF NOT EXISTS roles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    role_name TEXT NOT NULL UNIQUE,
    description TEXT
);
CREATE TABLE IF NOT EXISTS roles_permissions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    roles_id INTEGER,
    permissions_id INTEGER,
    UNIQUE(roles_id, permissions_id)
);
CREATE TABLE IF NOT EXISTS user_roles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    role_id INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS timeline (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    type TEXT NOT NULL,
    title TEXT NOT NULL,
    content TEXT,
    time DATETIME
);
CREATE TABLE IF NOT EXISTS k_v (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT,
    value TEXT
);
CREATE TABLE IF NOT EXISTS article_likes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    article_id INTEGER NOT NULL,
    visitor_key TEXT NOT NULL,
    created_at DATETIME,
    UNIQUE(article_id, visitor_key)
);
CREATE TABLE IF NOT EXISTS article_revisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    article_id INTEGER NOT NULL,
    editor_id INTEGER,
    title TEXT NOT NULL,
    markdown TEXT NOT NULL,
    category_id INTEGER,
    tags TEXT,
    cover TEXT,
    status INTEGER NOT NULL,
    created_at DATETIME
);
CREATE TABLE IF NOT EXISTS media (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    file_name TEXT NOT NULL,
    original_name TEXT NOT NULL,
    url TEXT NOT NULL,
    thumbnail_url TEXT,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    uploaded_by INTEGER,
    created_at DATETIME
);
CREATE TABLE IF NOT EXISTS notifications (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    link TEXT,
    read_at DATETIME,
    created_at DATETIME
);
CREATE TABLE IF NOT EXISTS email_tokens (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    email TEXT NOT NULL,
    token_hash TEXT NOT NULL,
    purpose TEXT NOT NULL,
    expires_at DATETIME NOT NULL,
    used_at DATETIME,
    created_at DATETIME
);
CREATE TABLE IF NOT EXISTS subscribers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    email TEXT NOT NULL UNIQUE,
    name TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    confirm_token_hash TEXT,
    unsubscribe_token_hash TEXT,
    created_at DATETIME,
    confirmed_at DATETIME,
    unsubscribed_at DATETIME
);
CREATE TABLE IF NOT EXISTS email_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    to_email TEXT NOT NULL,
    subject TEXT NOT NULL,
    body_text TEXT NOT NULL,
    body_html TEXT,
    status TEXT NOT NULL,
    error TEXT,
    created_at DATETIME
);
CREATE TABLE IF NOT EXISTS audit_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER,
    username TEXT,
    action TEXT NOT NULL,
    resource_type TEXT,
    resource_id TEXT,
    detail TEXT,
    ip TEXT,
    created_at DATETIME
);
CREATE TABLE IF NOT EXISTS daily_stats (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    stat_date TEXT NOT NULL UNIQUE,
    views INTEGER NOT NULL DEFAULT 0,
    likes INTEGER NOT NULL DEFAULT 0,
    articles INTEGER NOT NULL DEFAULT 0,
    comments INTEGER NOT NULL DEFAULT 0,
    users INTEGER NOT NULL DEFAULT 0,
    subscribers INTEGER NOT NULL DEFAULT 0
)
"#;

pub const PERMISSION_SEED: [(&str, &str); 16] = [
    ("*", "拥有全部权限"),
    ("dashboard:view", "访问后台仪表盘"),
    ("article:write", "发布和管理自己的文章"),
    ("article:manage", "管理全部文章"),
    ("category:manage", "管理分类"),
    ("tag:manage", "管理标签"),
    ("comment:manage", "管理评论"),
    ("user:manage", "管理用户"),
    ("role:manage", "管理角色与权限"),
    ("timeline:manage", "管理站点时间线"),
    ("settings:manage", "管理站点设置"),
    ("file:upload", "上传图片文件"),
    ("media:manage", "管理全部媒体并执行孤立媒体清理"),
    ("audit:view", "查看审计日志"),
    ("mailbox:manage", "管理邮箱地址与分配设置"),
    (
        "control:manage",
        "通过统一控制 API 调整站点功能与执行运维动作",
    ),
];

async fn ensure_role_permission<C: ConnectionTrait>(
    db: &C,
    role_id: i64,
    permission_id: i64,
) -> anyhow::Result<()> {
    let exists = roles_permissions::Entity::find()
        .filter(roles_permissions::Column::RolesId.eq(Some(role_id)))
        .filter(roles_permissions::Column::PermissionsId.eq(Some(permission_id)))
        .one(db)
        .await?;
    if exists.is_none() {
        roles_permissions::ActiveModel {
            id: sea_orm::NotSet,
            roles_id: Set(Some(role_id)),
            permissions_id: Set(Some(permission_id)),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}

/// Idempotently create the two system roles and all built-in permission codes.
pub async fn ensure_base_rbac<C: ConnectionTrait>(db: &C) -> anyhow::Result<()> {
    for (name, description) in [
        ("管理员", "站点管理员，拥有全部权限"),
        ("用户", "注册用户，可发布和管理自己的文章"),
    ] {
        let exists = roles::Entity::find()
            .filter(roles::Column::RoleName.eq(name))
            .one(db)
            .await?;
        if exists.is_none() {
            roles::ActiveModel {
                id: sea_orm::NotSet,
                role_name: Set(name.to_string()),
                description: Set(Some(description.to_string())),
            }
            .insert(db)
            .await?;
        }
    }
    for (code, label) in PERMISSION_SEED {
        let exists = permissions::Entity::find()
            .filter(permissions::Column::PermissionName.eq(code))
            .one(db)
            .await?;
        if exists.is_none() {
            permissions::ActiveModel {
                id: sea_orm::NotSet,
                permission_name: Set(code.to_string()),
                description: Set(Some(label.to_string())),
            }
            .insert(db)
            .await?;
        }
    }

    let admin_role = roles::Entity::find()
        .filter(roles::Column::RoleName.eq("管理员"))
        .one(db)
        .await?
        .context("初始化管理员角色失败")?;
    let user_role = roles::Entity::find()
        .filter(roles::Column::RoleName.eq("用户"))
        .one(db)
        .await?
        .context("初始化用户角色失败")?;
    let all_permissions = permissions::Entity::find().all(db).await?;
    if let Some(wildcard) = all_permissions
        .iter()
        .find(|item| item.permission_name == "*")
    {
        ensure_role_permission(db, admin_role.id, wildcard.id).await?;
    }
    for code in ["dashboard:view", "article:write", "file:upload"] {
        if let Some(permission) = all_permissions
            .iter()
            .find(|item| item.permission_name == code)
        {
            ensure_role_permission(db, user_role.id, permission.id).await?;
        }
    }
    Ok(())
}

pub async fn unique_slug<C: ConnectionTrait>(
    db: &C,
    raw: &str,
    exclude_id: Option<i64>,
) -> anyhow::Result<String> {
    let base = crate::utils::text::slugify(raw);
    for index in 0..10_000 {
        let candidate = if index == 0 {
            base.clone()
        } else {
            format!("{base}-{}", index + 1)
        };
        let mut query = article::Entity::find().filter(article::Column::Slug.eq(candidate.clone()));
        if let Some(id) = exclude_id {
            query = query.filter(article::Column::Id.ne(id));
        }
        if query.one(db).await?.is_none() {
            return Ok(candidate);
        }
    }
    Ok(format!("{base}-{}", nanoid::nanoid!(8).to_lowercase()))
}

async fn backfill_article_fields(db: &DatabaseConnection) -> anyhow::Result<()> {
    let rows = article::Entity::find().all(db).await?;
    for row in rows {
        if let Some(legacy_tags) = row
            .article_tags
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            let link_count = article_tags::Entity::find()
                .filter(article_tags::Column::ArticleId.eq(row.id))
                .count(db)
                .await?;
            // Legacy rows may exceed the current 8-tag / 20-character write limits. Startup
            // migration must clean them leniently rather than blocking the whole upgrade.
            let names = crate::utils::text::normalize_legacy_tags(
                legacy_tags.split(',').map(ToOwned::to_owned).collect(),
            );
            if link_count == 0 && !names.is_empty() {
                crate::controller::article_controller::sync_article_tags(db, row.id, &names)
                    .await?;
            }
        }
        if row.slug.is_some() && row.preview_token.is_some() {
            continue;
        }
        let slug = match row.slug.clone() {
            Some(slug) if !slug.trim().is_empty() => slug,
            _ => unique_slug(db, &row.title, Some(row.id)).await?,
        };
        let preview_token = row
            .preview_token
            .clone()
            .filter(|token| !token.is_empty())
            .unwrap_or_else(|| nanoid::nanoid!(24));
        let mut active = row.into_active_model();
        active.slug = Set(Some(slug));
        active.preview_token = Set(Some(preview_token));
        active.update(db).await?;
    }
    Ok(())
}

/// Insert an explicit demo dataset. Run via `cargo run --bin seed_demo`; refused on initialized sites.
pub async fn seed_demo(db: &DatabaseConnection) -> anyhow::Result<()> {
    if user::Entity::find().count(db).await? > 0 {
        bail!("数据库已有用户，已跳过演示数据初始化（请使用首次安装或后台管理）");
    }
    ensure_base_rbac(db).await?;
    let timestamp = now();
    let admin_role = roles::Entity::find()
        .filter(roles::Column::RoleName.eq("管理员"))
        .one(db)
        .await?
        .context("管理员角色不存在")?;
    let user_role = roles::Entity::find()
        .filter(roles::Column::RoleName.eq("用户"))
        .one(db)
        .await?
        .context("用户角色不存在")?;

    let admin_hash = hash_password("Admin@123456".to_string()).await?;
    let user_hash = hash_password("User@123456".to_string()).await?;
    let admin = user::ActiveModel {
        id: sea_orm::NotSet,
        username: Set("hhzx".to_string()),
        password: Set(admin_hash),
        email: Set(Some("admin@hhzx.local".to_string())),
        nickname: Set(Some("Hhzx".to_string())),
        avatar: Set(None),
        create_time: Set(Some(timestamp)),
        update_time: Set(Some(timestamp)),
        email_verified: Set(true),
    }
    .insert(db)
    .await?;
    let normal_user = user::ActiveModel {
        id: sea_orm::NotSet,
        username: Set("user1".to_string()),
        password: Set(user_hash),
        email: Set(Some("user1@hhzx.local".to_string())),
        nickname: Set(Some("访客同学".to_string())),
        avatar: Set(None),
        create_time: Set(Some(timestamp)),
        update_time: Set(Some(timestamp)),
        email_verified: Set(true),
    }
    .insert(db)
    .await?;
    for (user_id, role_id) in [(admin.id, admin_role.id), (normal_user.id, user_role.id)] {
        user_roles::ActiveModel {
            id: sea_orm::NotSet,
            user_id: Set(user_id),
            role_id: Set(role_id),
        }
        .insert(db)
        .await?;
    }
    // Demo accounts get the same default managed mailbox they would receive on registration.
    crate::services::mailboxes::provision_for_user(
        db,
        admin.id,
        &admin.username,
        admin.nickname.as_deref(),
        "hhzx.local",
    )
    .await
    .map_err(|error| anyhow::anyhow!("初始化演示管理员邮箱失败: {error}"))?;
    crate::services::mailboxes::provision_for_user(
        db,
        normal_user.id,
        &normal_user.username,
        normal_user.nickname.as_deref(),
        "hhzx.local",
    )
    .await
    .map_err(|error| anyhow::anyhow!("初始化演示用户邮箱失败: {error}"))?;

    let category_seed = [("默认", "🌱"), ("代码", "⌨️"), ("生活", "☕")];
    let mut category_ids = Vec::new();
    for (name, icon) in category_seed {
        let model = category::ActiveModel {
            id: sea_orm::NotSet,
            category_name: Set(name.to_string()),
            ioc: Set(Some(icon.to_string())),
            create_time: Set(Some(timestamp)),
            update_time: Set(Some(timestamp)),
        }
        .insert(db)
        .await?;
        category_ids.push(model.id);
    }

    let tag_names = ["Rust", "Vue", "Axum", "随笔"];
    let mut tag_ids = Vec::new();
    for name in tag_names {
        let model = tags::ActiveModel {
            id: sea_orm::NotSet,
            tag_name: Set(name.to_string()),
            created_at: Set(timestamp),
            updated_at: Set(timestamp),
        }
        .insert(db)
        .await?;
        tag_ids.push(model.id);
    }

    let welcome_markdown = r#"## 你好，欢迎来到 Hhzx Blog

这里记录代码、生活，也记录一个毕业设计慢慢长成完整作品的过程。

> 无根树，花正幽，贪恋荣华谁肯休。浮生事，苦海舟，荡去飘来不自由。

### 这个博客能做什么

- 用 Markdown 写作，支持代码块、公式、Mermaid 与图片上传
- 按分类、标签和关键字检索公开文章
- 点赞、浏览量与一层回复评论
- 后台管理文章、分类、标签、评论、用户、角色权限、时间线与站点设置

```rust
async fn hello(name: &str) -> String {
    format!("Hello, {name}!")
}
```

欢迎在文章下方留言，也可以先登录后台写一篇自己的草稿。"#;

    let axum_markdown = r#"## 一次从 0 到 1 的后端整理

这个项目最初使用 Axum 0.7、SeaORM 0.12 和明文密码，现在升级为 Axum 0.8、SeaORM 2.0 与 Argon2id。

### 这次补齐的关键点

1. **认证**：JWT 使用随机密钥，密码以 Argon2id 哈希保存。
2. **权限**：路由按权限码校验，不再用 `starts_with` 判断 URL 前缀。
3. **文章**：状态统一为 `0 = 草稿`、`1 = 已发布`，标签使用关联表保存。
4. **上传**：只允许图片，限制大小并校验文件魔数。

### 分页查询示例

```rust
let paginator = article::Entity::find()
    .filter(article::Column::Status.eq(1))
    .order_by_desc(article::Column::Id)
    .paginate(&db, 10);
let items = paginator.fetch_page(0).await?;
let total = paginator.num_items().await?;
```

更多接口说明可以在项目 README 中查看。"#;

    let notes_markdown = r#"## 给未来的自己

三个月能做出一个能跑的雏形，但一个能长期维护的项目，需要把那些“以后再说”的地方逐个补上。

- 不再把密码、私钥和 `.env` 提交到仓库
- 不再在控制器里到处 `unwrap()`
- 不把 HTTP 200 当作所有错误的统一响应
- 为关键接口补上测试与部署文档

慢一点没关系，重要的是每一步都算数。"#;

    let draft_markdown = "## 下一阶段计划\n\n- 继续完善 SEO\n- 增加文章归档\n- 优化移动端阅读体验";

    let article_seed = [
        (
            "欢迎来到 Hhzx Blog",
            category_ids[0],
            welcome_markdown,
            1_i8,
            vec![tag_ids[0], tag_ids[1], tag_ids[2], tag_ids[3]],
            7_i64,
            126_i64,
            7_i64,
            None,
        ),
        (
            "Axum 2 + SeaORM 实战笔记",
            category_ids[1],
            axum_markdown,
            1_i8,
            vec![tag_ids[0], tag_ids[2]],
            4_i64,
            58_i64,
            3_i64,
            None,
        ),
        (
            "关于毕业设计的一些记录",
            category_ids[2],
            notes_markdown,
            1_i8,
            vec![tag_ids[3]],
            2_i64,
            34_i64,
            1_i64,
            None,
        ),
        (
            "未完待续：下一阶段计划",
            category_ids[1],
            draft_markdown,
            0_i8,
            vec![tag_ids[0]],
            0_i64,
            0_i64,
            0_i64,
            None,
        ),
    ];

    let mut article_ids = Vec::new();
    let slugs = [
        "welcome-to-hhzx-blog",
        "axum-seaorm-notes",
        "graduation-project-notes",
        "next-plans",
    ];
    for (index, (title, category_id, markdown, status, tag_list, days_ago, views, likes, cover)) in
        article_seed.into_iter().enumerate()
    {
        let created = timestamp - chrono::Duration::days(days_ago);
        let tag_names_joined = tag_list
            .iter()
            .map(|tag_id| tag_names[(*tag_id - tag_ids[0]) as usize].to_string())
            .collect::<Vec<_>>()
            .join(",");
        let model = article::ActiveModel {
            id: sea_orm::NotSet,
            user_id: Set(Some(admin.id)),
            category_id: Set(Some(category_id)),
            article_tags: Set(Some(tag_names_joined)),
            title: Set(title.to_string()),
            cover: Set(cover),
            router: Set(None),
            markdown: Set(Some(markdown.to_string())),
            html: Set(None),
            publish_time: Set(if status == 1 { Some(created) } else { None }),
            update_time: Set(Some(created)),
            status: Set(status),
            views: Set(Some(views)),
            likes: Set(Some(likes)),
            slug: Set(Some(slugs[index].to_string())),
            seo_title: Set(None),
            seo_description: Set(None),
            seo_keywords: Set(None),
            og_image: Set(None),
            canonical_url: Set(None),
            preview_token: Set(Some(nanoid::nanoid!(24))),
            deleted_at: Set(None),
        }
        .insert(db)
        .await?;
        for tag_id in tag_list {
            article_tags::ActiveModel {
                id: sea_orm::NotSet,
                article_id: Set(model.id),
                tag_id: Set(tag_id),
            }
            .insert(db)
            .await?;
        }
        if index == 0 {
            article_ids.push(model.id);
        }
    }

    if let Some(&first_article_id) = article_ids.first() {
        let root_comment = comment::ActiveModel {
            id: sea_orm::NotSet,
            comment_id: Set(None),
            article_id: Set(first_article_id),
            user_id: Set(None),
            qq: Set("10001".to_string()),
            web_url: Set(Some("https://example.com".to_string())),
            content: Set("博客整理得很清爽，继续加油！".to_string()),
            create_time: Set(Some(timestamp - chrono::Duration::days(1))),
            update_time: Set(Some(timestamp - chrono::Duration::days(1))),
            status: Set(1),
            manage_token_hash: Set(None),
            ip: Set(None),
        }
        .insert(db)
        .await?;
        let reply = comment::ActiveModel {
            id: sea_orm::NotSet,
            comment_id: Set(Some(root_comment.id)),
            article_id: Set(first_article_id),
            user_id: Set(Some(1)),
            qq: Set("10002".to_string()),
            web_url: Set(None),
            content: Set("谢谢，欢迎常来。".to_string()),
            create_time: Set(Some(timestamp - chrono::Duration::hours(20))),
            update_time: Set(Some(timestamp - chrono::Duration::hours(20))),
            status: Set(1),
            manage_token_hash: Set(None),
            ip: Set(None),
        };
        let _ = reply.insert(db).await?;
    }

    for (kind, title, content, days_ago) in [
        (
            "info",
            "博客程序前端架构编写",
            Some("从 Vue 3 与 Naive UI 开始搭页面"),
            30_i64,
        ),
        (
            "success",
            "博客程序基本功能实现",
            Some("文章、分类、评论与权限模块上线"),
            20_i64,
        ),
        (
            "warning",
            "发现并记录遗留问题",
            Some("是时候把“以后再说”的坑补上了"),
            10_i64,
        ),
        (
            "success",
            "完成第二轮重构",
            Some("依赖升级、安全加固与功能补齐"),
            0_i64,
        ),
    ] {
        timeline::ActiveModel {
            id: sea_orm::NotSet,
            r#type: Set(kind.to_string()),
            title: Set(title.to_string()),
            content: Set(content.map(ToOwned::to_owned)),
            time: Set(Some(timestamp - chrono::Duration::days(days_ago))),
        }
        .insert(db)
        .await?;
    }

    for (key, value) in seed_settings() {
        if k_v::Entity::find()
            .filter(k_v::Column::Key.eq(key))
            .one(db)
            .await?
            .is_some()
        {
            continue;
        }
        k_v::ActiveModel {
            id: sea_orm::NotSet,
            key: Set(Some(key.to_string())),
            value: Set(Some(value.to_string())),
        }
        .insert(db)
        .await?;
    }

    Ok(())
}

pub fn seed_settings() -> Vec<(&'static str, &'static str)> {
    vec![
        ("site_name", "Hhzx Blog"),
        (
            "site_description",
            "记录代码与生活，也记录一个毕业设计的成长。",
        ),
        ("hero_badge", "A PERSONAL BLOG · SINCE 2024"),
        ("hero_title", "Hello world"),
        (
            "hero_quote",
            "无根树，花正幽，贪恋荣华谁肯休。\n浮生事，苦海舟，荡去飘来不自由。",
        ),
        (
            "hero_description",
            "记录代码与生活，也记录一个毕业设计的成长。",
        ),
        ("hero_button_text", "开始阅读"),
        ("hero_background_image", ""),
        ("hero_left_image", ""),
        ("hero_right_image", ""),
        ("author_name", "Hhzx"),
        ("author_avatar", ""),
        ("author_bio", "一个正在把毕业设计认真做完的开发者。"),
        ("footer_text", "Hhzx Blog · 用文字记录成长"),
        ("footer_html", ""),
        ("icp", ""),
        ("comment_require_approval", "false"),
        ("theme_color", "#d6a01c"),
    ]
}
