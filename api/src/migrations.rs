use sea_orm::{DatabaseBackend, DatabaseConnection};
use sea_orm_migration::MigratorTrait;
use sea_orm_migration::prelude::*;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(V030Features),
            Box::new(V031PerfIndexes),
            Box::new(V032SeoPushLogs),
            Box::new(V033SlugHistory),
            Box::new(V034SeoPushSettings),
            Box::new(V035IndexChecks),
            Box::new(V036DurableQueue),
            Box::new(V037MediaMedium),
            Box::new(V038FullTextSearch),
            Box::new(V039ContentSync),
            Box::new(V040Mailboxes),
            Box::new(V041InboundMail),
            Box::new(V042OutboundMail),
            Box::new(V043MailAttachments),
        ]
    }
}

struct V031PerfIndexes;

impl MigrationName for V031PerfIndexes {
    fn name(&self) -> &str {
        "v031_perf_indexes"
    }
}

async fn add_composite_index(
    manager: &SchemaManager<'_>,
    table: &'static str,
    columns: &[&'static str],
    name: &'static str,
) -> Result<(), DbErr> {
    if manager.has_index(table, name).await? {
        return Ok(());
    }
    let mut index = Index::create();
    index.name(name).table(Alias::new(table));
    for column in columns {
        index.col(Alias::new(*column));
    }
    manager.create_index(index.to_owned()).await?;
    Ok(())
}

#[async_trait::async_trait]
impl MigrationTrait for V031PerfIndexes {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Covering-style composite indexes for hot read paths and admin scoped lists.
        add_composite_index(
            manager,
            "article",
            &["status", "deleted_at", "publish_time"],
            "idx_article_feed",
        )
        .await?;
        add_composite_index(
            manager,
            "article",
            &["user_id", "deleted_at", "update_time"],
            "idx_article_author_feed",
        )
        .await?;
        add_composite_index(
            manager,
            "comment",
            &["article_id", "status", "comment_id", "create_time"],
            "idx_comment_thread",
        )
        .await?;
        add_composite_index(
            manager,
            "comment",
            &["status", "id"],
            "idx_comment_status_id",
        )
        .await?;
        add_composite_index(
            manager,
            "notifications",
            &["user_id", "read_at", "id"],
            "idx_notifications_user_read",
        )
        .await?;
        add_composite_index(
            manager,
            "email_tokens",
            &["token_hash", "purpose", "used_at"],
            "idx_email_tokens_lookup",
        )
        .await?;
        add_composite_index(
            manager,
            "subscribers",
            &["status"],
            "idx_subscribers_status",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V032SeoPushLogs;

impl MigrationName for V032SeoPushLogs {
    fn name(&self) -> &str {
        "v032_seo_push_logs"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V032SeoPushLogs {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_table("seo_push_logs").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("seo_push_logs"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("article_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("article_title"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("channel"))
                                .string_len(40)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("url"))
                                .string_len(1000)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .string_len(20)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("http_status")).integer().null())
                        .col(ColumnDef::new(Alias::new("message")).text().null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_composite_index(
            manager,
            "seo_push_logs",
            &["article_id", "created_at"],
            "idx_seo_push_article",
        )
        .await?;
        add_composite_index(
            manager,
            "seo_push_logs",
            &["channel", "status", "created_at"],
            "idx_seo_push_channel",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V033SlugHistory;

impl MigrationName for V033SlugHistory {
    fn name(&self) -> &str {
        "v033_slug_history"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V033SlugHistory {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_table("article_slug_history").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("article_slug_history"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("article_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("slug"))
                                .string_len(191)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_unique_index(
            manager,
            "article_slug_history",
            "slug",
            "ux_slug_history_slug",
        )
        .await?;
        add_normal_index(
            manager,
            "article_slug_history",
            "article_id",
            "idx_slug_history_article",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V034SeoPushSettings;

impl MigrationName for V034SeoPushSettings {
    fn name(&self) -> &str {
        "v034_seo_push_settings"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V034SeoPushSettings {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_table("seo_push_settings").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("seo_push_settings"))
                        .if_not_exists()
                        .col(
                            ColumnDef::new(Alias::new("id"))
                                .big_integer()
                                .not_null()
                                .primary_key(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("auto_submit"))
                                .boolean()
                                .not_null()
                                .default(true),
                        )
                        .col(
                            ColumnDef::new(Alias::new("indexnow_enabled"))
                                .boolean()
                                .not_null()
                                .default(true),
                        )
                        .col(
                            ColumnDef::new(Alias::new("indexnow_key"))
                                .string_len(191)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("indexnow_endpoint"))
                                .string_len(500)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("indexnow_key_location"))
                                .string_len(500)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("baidu_token"))
                                .string_len(255)
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("baidu_site"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("baidu_endpoint"))
                                .string_len(500)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("timeout_secs"))
                                .integer()
                                .not_null()
                                .default(8),
                        )
                        .col(ColumnDef::new(Alias::new("updated_at")).date_time().null())
                        .col(
                            ColumnDef::new(Alias::new("updated_by"))
                                .big_integer()
                                .null(),
                        )
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V035IndexChecks;

impl MigrationName for V035IndexChecks {
    fn name(&self) -> &str {
        "v035_index_checks"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V035IndexChecks {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        add_column(
            manager,
            "seo_push_settings",
            "bing_api_key",
            ColumnDef::new(Alias::new("bing_api_key"))
                .string_len(255)
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "seo_push_settings",
            "bing_site_url",
            ColumnDef::new(Alias::new("bing_site_url"))
                .string_len(500)
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "seo_push_settings",
            "google_service_account_json",
            ColumnDef::new(Alias::new("google_service_account_json"))
                .text()
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "seo_push_settings",
            "google_site_url",
            ColumnDef::new(Alias::new("google_site_url"))
                .string_len(500)
                .null()
                .to_owned(),
        )
        .await?;
        if !manager.has_table("article_index_checks").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("article_index_checks"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("article_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("engine"))
                                .string_len(40)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .string_len(20)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("http_status")).integer().null())
                        .col(ColumnDef::new(Alias::new("detail")).text().null())
                        .col(ColumnDef::new(Alias::new("checked_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        if !manager
            .has_index("article_index_checks", "ux_index_check_engine")
            .await?
        {
            manager
                .create_index(
                    Index::create()
                        .name("ux_index_check_engine")
                        .table(Alias::new("article_index_checks"))
                        .col(Alias::new("article_id"))
                        .col(Alias::new("engine"))
                        .unique()
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V036DurableQueue;

impl MigrationName for V036DurableQueue {
    fn name(&self) -> &str {
        "v036_durable_queue"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V036DurableQueue {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        add_column(
            manager,
            "email_outbox",
            "attempts",
            ColumnDef::new(Alias::new("attempts"))
                .integer()
                .not_null()
                .default(0)
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "email_outbox",
            "max_attempts",
            ColumnDef::new(Alias::new("max_attempts"))
                .integer()
                .not_null()
                .default(5)
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "email_outbox",
            "next_attempt_at",
            ColumnDef::new(Alias::new("next_attempt_at"))
                .date_time()
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "email_outbox",
            "last_attempt_at",
            ColumnDef::new(Alias::new("last_attempt_at"))
                .date_time()
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "email_outbox",
            "bounced_at",
            ColumnDef::new(Alias::new("bounced_at"))
                .date_time()
                .null()
                .to_owned(),
        )
        .await?;
        if !manager.has_table("notification_jobs").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("notification_jobs"))
                        .if_not_exists()
                        .col(id_column())
                        .col(ColumnDef::new(Alias::new("kind")).string_len(40).not_null())
                        .col(ColumnDef::new(Alias::new("payload")).text().not_null())
                        .col(
                            ColumnDef::new(Alias::new("dedup_key"))
                                .string_len(191)
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .string_len(20)
                                .not_null()
                                .default("pending"),
                        )
                        .col(
                            ColumnDef::new(Alias::new("attempts"))
                                .integer()
                                .not_null()
                                .default(0),
                        )
                        .col(
                            ColumnDef::new(Alias::new("max_attempts"))
                                .integer()
                                .not_null()
                                .default(8),
                        )
                        .col(
                            ColumnDef::new(Alias::new("next_attempt_at"))
                                .date_time()
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("last_error")).text().null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .col(ColumnDef::new(Alias::new("updated_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_unique_index(
            manager,
            "notification_jobs",
            "dedup_key",
            "ux_notification_jobs_dedup",
        )
        .await?;
        add_normal_index(
            manager,
            "notification_jobs",
            "status",
            "idx_notification_jobs_status",
        )
        .await?;
        add_normal_index(manager, "email_outbox", "status", "idx_email_outbox_status").await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V037MediaMedium;

impl MigrationName for V037MediaMedium {
    fn name(&self) -> &str {
        "v037_media_medium"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V037MediaMedium {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        add_column(
            manager,
            "media",
            "medium_url",
            ColumnDef::new(Alias::new("medium_url"))
                .string_len(500)
                .null()
                .to_owned(),
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V038FullTextSearch;

impl MigrationName for V038FullTextSearch {
    fn name(&self) -> &str {
        "v038_fulltext_search"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V038FullTextSearch {
    #[allow(clippy::collapsible_match)]
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let backend = manager.get_database_backend();
        match backend {
            DatabaseBackend::Sqlite => {
                let statements = [
                    "CREATE VIRTUAL TABLE IF NOT EXISTS article_fts USING fts5(title, markdown, seo_title, seo_description, seo_keywords, content='article', content_rowid='id', tokenize='trigram')",
                    "CREATE TRIGGER IF NOT EXISTS article_fts_ai AFTER INSERT ON article BEGIN INSERT INTO article_fts(rowid, title, markdown, seo_title, seo_description, seo_keywords) VALUES (new.id, coalesce(new.title, ''), coalesce(new.markdown, ''), coalesce(new.seo_title, ''), coalesce(new.seo_description, ''), coalesce(new.seo_keywords, '')); END",
                    "CREATE TRIGGER IF NOT EXISTS article_fts_ad AFTER DELETE ON article BEGIN INSERT INTO article_fts(article_fts, rowid, title, markdown, seo_title, seo_description, seo_keywords) VALUES ('delete', old.id, coalesce(old.title, ''), coalesce(old.markdown, ''), coalesce(old.seo_title, ''), coalesce(old.seo_description, ''), coalesce(old.seo_keywords, '')); END",
                    "CREATE TRIGGER IF NOT EXISTS article_fts_au AFTER UPDATE OF title, markdown, seo_title, seo_description, seo_keywords ON article BEGIN INSERT INTO article_fts(article_fts, rowid, title, markdown, seo_title, seo_description, seo_keywords) VALUES ('delete', old.id, coalesce(old.title, ''), coalesce(old.markdown, ''), coalesce(old.seo_title, ''), coalesce(old.seo_description, ''), coalesce(old.seo_keywords, '')); INSERT INTO article_fts(rowid, title, markdown, seo_title, seo_description, seo_keywords) VALUES (new.id, coalesce(new.title, ''), coalesce(new.markdown, ''), coalesce(new.seo_title, ''), coalesce(new.seo_description, ''), coalesce(new.seo_keywords, '')); END",
                    "INSERT INTO article_fts(article_fts) VALUES('rebuild')",
                ];
                for sql in statements {
                    let statement = sea_orm::Statement::from_string(backend, sql);
                    manager.get_connection().execute_raw(statement).await?;
                }
            }
            DatabaseBackend::MySql => {
                if !manager.has_index("article", "ft_article_search").await? {
                    // MySQL's ngram parser handles Chinese/Japanese/Korean without word spaces.
                    let with_ngram = "ALTER TABLE `article` ADD FULLTEXT INDEX `ft_article_search` (`title`, `markdown`, `seo_title`, `seo_description`, `seo_keywords`) WITH PARSER ngram";
                    let with_ngram = sea_orm::Statement::from_string(backend, with_ngram);
                    if manager
                        .get_connection()
                        .execute_raw(with_ngram)
                        .await
                        .is_err()
                    {
                        let without_ngram = "ALTER TABLE `article` ADD FULLTEXT INDEX `ft_article_search` (`title`, `markdown`, `seo_title`, `seo_description`, `seo_keywords`)";
                        let without_ngram = sea_orm::Statement::from_string(backend, without_ngram);
                        manager.get_connection().execute_raw(without_ngram).await?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V039ContentSync;

impl MigrationName for V039ContentSync {
    fn name(&self) -> &str {
        "v039_content_sync"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V039ContentSync {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_table("sync_targets").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("sync_targets"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("name"))
                                .string_len(100)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("platform"))
                                .string_len(30)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("enabled"))
                                .boolean()
                                .not_null()
                                .default(true),
                        )
                        .col(ColumnDef::new(Alias::new("config")).text().not_null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .col(ColumnDef::new(Alias::new("updated_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        if !manager.has_table("sync_logs").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("sync_logs"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("article_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("target_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("target_name"))
                                .string_len(100)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("platform"))
                                .string_len(30)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("article_version"))
                                .string_len(100)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .string_len(20)
                                .not_null()
                                .default("pending"),
                        )
                        .col(
                            ColumnDef::new(Alias::new("attempts"))
                                .integer()
                                .not_null()
                                .default(0),
                        )
                        .col(ColumnDef::new(Alias::new("http_status")).integer().null())
                        .col(
                            ColumnDef::new(Alias::new("remote_id"))
                                .string_len(255)
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("remote_url")).text().null())
                        .col(ColumnDef::new(Alias::new("detail")).text().null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .col(ColumnDef::new(Alias::new("updated_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_normal_index(manager, "sync_logs", "article_id", "idx_sync_logs_article").await?;
        add_normal_index(manager, "sync_logs", "target_id", "idx_sync_logs_target").await?;
        add_normal_index(manager, "sync_logs", "status", "idx_sync_logs_status").await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V040Mailboxes;

impl MigrationName for V040Mailboxes {
    fn name(&self) -> &str {
        "v040_mailboxes"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V040Mailboxes {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_table("mailboxes").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("mailboxes"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("address"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("local_part"))
                                .string_len(64)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("domain"))
                                .string_len(253)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("display_name"))
                                .string_len(80)
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("user_id")).big_integer().null())
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .string_len(20)
                                .not_null()
                                .default("active"),
                        )
                        .col(
                            ColumnDef::new(Alias::new("source"))
                                .string_len(20)
                                .not_null()
                                .default("admin"),
                        )
                        .col(ColumnDef::new(Alias::new("notes")).text().null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .col(ColumnDef::new(Alias::new("updated_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_unique_index(manager, "mailboxes", "address", "ux_mailboxes_address").await?;
        add_unique_index(manager, "mailboxes", "user_id", "ux_mailboxes_user_id").await?;
        add_normal_index(manager, "mailboxes", "status", "idx_mailboxes_status").await?;
        add_normal_index(manager, "mailboxes", "domain", "idx_mailboxes_domain").await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V041InboundMail;

impl MigrationName for V041InboundMail {
    fn name(&self) -> &str {
        "v041_inbound_mail"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V041InboundMail {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_table("mail_messages").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("mail_messages"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("mailbox_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("message_id"))
                                .string_len(255)
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("sender"))
                                .string_len(320)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("from_name"))
                                .string_len(255)
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("from_email"))
                                .string_len(320)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("to_email"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("subject"))
                                .string_len(500)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("preview"))
                                .string_len(500)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("body_text")).text().not_null())
                        .col(ColumnDef::new(Alias::new("body_html")).text().null())
                        .col(
                            ColumnDef::new(Alias::new("size_bytes"))
                                .big_integer()
                                .not_null()
                                .default(0),
                        )
                        .col(
                            ColumnDef::new(Alias::new("remote_addr"))
                                .string_len(64)
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("read_at")).date_time().null())
                        .col(ColumnDef::new(Alias::new("received_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_composite_index(
            manager,
            "mail_messages",
            &["mailbox_id", "received_at"],
            "idx_mail_messages_mailbox_time",
        )
        .await?;
        add_composite_index(
            manager,
            "mail_messages",
            &["mailbox_id", "read_at"],
            "idx_mail_messages_mailbox_read",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V042OutboundMail;

impl MigrationName for V042OutboundMail {
    fn name(&self) -> &str {
        "v042_outbound_mail"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V042OutboundMail {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_table("mail_sent_messages").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("mail_sent_messages"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("mailbox_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("from_email"))
                                .string_len(320)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("from_name"))
                                .string_len(255)
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("to_emails")).text().not_null())
                        .col(ColumnDef::new(Alias::new("cc_emails")).text().not_null())
                        .col(ColumnDef::new(Alias::new("bcc_emails")).text().not_null())
                        .col(
                            ColumnDef::new(Alias::new("subject"))
                                .string_len(500)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("body_text")).text().not_null())
                        .col(ColumnDef::new(Alias::new("body_html")).text().null())
                        .col(
                            ColumnDef::new(Alias::new("message_id"))
                                .string_len(255)
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .string_len(40)
                                .not_null()
                                .default("pending"),
                        )
                        .col(ColumnDef::new(Alias::new("error")).text().null())
                        .col(
                            ColumnDef::new(Alias::new("attempts"))
                                .integer()
                                .not_null()
                                .default(0),
                        )
                        .col(
                            ColumnDef::new(Alias::new("max_attempts"))
                                .integer()
                                .not_null()
                                .default(5),
                        )
                        .col(
                            ColumnDef::new(Alias::new("next_attempt_at"))
                                .date_time()
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("last_attempt_at"))
                                .date_time()
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("sent_at")).date_time().null())
                        .col(
                            ColumnDef::new(Alias::new("local_delivered"))
                                .boolean()
                                .not_null()
                                .default(false),
                        )
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_composite_index(
            manager,
            "mail_sent_messages",
            &["mailbox_id", "created_at"],
            "idx_mail_sent_mailbox_time",
        )
        .await?;
        add_normal_index(
            manager,
            "mail_sent_messages",
            "status",
            "idx_mail_sent_status",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

struct V043MailAttachments;

impl MigrationName for V043MailAttachments {
    fn name(&self) -> &str {
        "v043_mail_attachments"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for V043MailAttachments {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_table("mail_attachments").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("mail_attachments"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("sent_message_id"))
                                .big_integer()
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("inbox_message_id"))
                                .big_integer()
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("filename"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("content_type"))
                                .string_len(128)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("size_bytes"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("storage_key"))
                                .string_len(64)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_normal_index(
            manager,
            "mail_attachments",
            "sent_message_id",
            "idx_mail_attachments_sent",
        )
        .await?;
        add_normal_index(
            manager,
            "mail_attachments",
            "inbox_message_id",
            "idx_mail_attachments_inbox",
        )
        .await?;
        add_normal_index(
            manager,
            "mail_attachments",
            "storage_key",
            "idx_mail_attachments_storage",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

pub async fn run_migrations(db: &DatabaseConnection) -> anyhow::Result<()> {
    Migrator::up(db, None).await?;
    Ok(())
}

struct V030Features;

impl MigrationName for V030Features {
    fn name(&self) -> &str {
        // Keep the version string written by 0.3.0 so existing databases do not re-run it.
        "migrations"
    }
}

async fn add_column(
    manager: &SchemaManager<'_>,
    table: &'static str,
    column: &'static str,
    definition: ColumnDef,
) -> Result<(), DbErr> {
    if !manager.has_column(table, column).await? {
        manager
            .alter_table(
                Table::alter()
                    .table(Alias::new(table))
                    .add_column(definition)
                    .to_owned(),
            )
            .await?;
    }
    Ok(())
}

async fn add_unique_index(
    manager: &SchemaManager<'_>,
    table: &'static str,
    column: &'static str,
    name: &'static str,
) -> Result<(), DbErr> {
    if !manager.has_index(table, name).await? {
        manager
            .create_index(
                Index::create()
                    .name(name)
                    .table(Alias::new(table))
                    .col(Alias::new(column))
                    .unique()
                    .to_owned(),
            )
            .await?;
    }
    Ok(())
}

async fn add_normal_index(
    manager: &SchemaManager<'_>,
    table: &'static str,
    column: &'static str,
    name: &'static str,
) -> Result<(), DbErr> {
    if !manager.has_index(table, name).await? {
        manager
            .create_index(
                Index::create()
                    .name(name)
                    .table(Alias::new(table))
                    .col(Alias::new(column))
                    .to_owned(),
            )
            .await?;
    }
    Ok(())
}

fn id_column() -> ColumnDef {
    ColumnDef::new(Alias::new("id"))
        .big_integer()
        .not_null()
        .auto_increment()
        .primary_key()
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for V030Features {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // --- article: slug, SEO metadata, preview token, soft delete ---
        add_column(
            manager,
            "article",
            "slug",
            ColumnDef::new(Alias::new("slug"))
                .string_len(191)
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "article",
            "seo_title",
            ColumnDef::new(Alias::new("seo_title"))
                .string_len(255)
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "article",
            "seo_description",
            ColumnDef::new(Alias::new("seo_description"))
                .string_len(500)
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "article",
            "seo_keywords",
            ColumnDef::new(Alias::new("seo_keywords"))
                .string_len(255)
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "article",
            "og_image",
            ColumnDef::new(Alias::new("og_image"))
                .text()
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "article",
            "canonical_url",
            ColumnDef::new(Alias::new("canonical_url"))
                .text()
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "article",
            "preview_token",
            ColumnDef::new(Alias::new("preview_token"))
                .string_len(64)
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "article",
            "deleted_at",
            ColumnDef::new(Alias::new("deleted_at"))
                .date_time()
                .null()
                .to_owned(),
        )
        .await?;
        add_unique_index(manager, "article", "slug", "ux_article_slug").await?;
        add_unique_index(
            manager,
            "article",
            "preview_token",
            "ux_article_preview_token",
        )
        .await?;

        // --- user: email verification flag ---
        add_column(
            manager,
            "user",
            "email_verified",
            ColumnDef::new(Alias::new("email_verified"))
                .boolean()
                .not_null()
                .default(true)
                .to_owned(),
        )
        .await?;

        // --- comment: moderation status and guest management token ---
        add_column(
            manager,
            "comment",
            "status",
            ColumnDef::new(Alias::new("status"))
                .tiny_integer()
                .not_null()
                .default(1)
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "comment",
            "manage_token_hash",
            ColumnDef::new(Alias::new("manage_token_hash"))
                .string_len(64)
                .null()
                .to_owned(),
        )
        .await?;
        add_column(
            manager,
            "comment",
            "ip",
            ColumnDef::new(Alias::new("ip"))
                .string_len(64)
                .null()
                .to_owned(),
        )
        .await?;

        // Widen fields that accept long URLs / HTML on MySQL. Fresh SQLite schemas already use TEXT.
        if manager.get_database_backend() == DatabaseBackend::MySql {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new("article"))
                        .modify_column(ColumnDef::new(Alias::new("cover")).text().null())
                        .to_owned(),
                )
                .await?;
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new("user"))
                        .modify_column(ColumnDef::new(Alias::new("avatar")).text().null())
                        .to_owned(),
                )
                .await?;
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new("k_v"))
                        .modify_column(ColumnDef::new(Alias::new("value")).text().null())
                        .to_owned(),
                )
                .await?;
        }

        // --- article_likes ---
        if !manager.has_table("article_likes").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("article_likes"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("article_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("visitor_key"))
                                .string_len(128)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        if !manager
            .has_index("article_likes", "ux_article_like_visitor")
            .await?
        {
            manager
                .create_index(
                    Index::create()
                        .name("ux_article_like_visitor")
                        .table(Alias::new("article_likes"))
                        .col(Alias::new("article_id"))
                        .col(Alias::new("visitor_key"))
                        .unique()
                        .to_owned(),
                )
                .await?;
        }

        // --- article_revisions ---
        if !manager.has_table("article_revisions").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("article_revisions"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("article_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("editor_id")).big_integer().null())
                        .col(
                            ColumnDef::new(Alias::new("title"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("markdown")).text().not_null())
                        .col(
                            ColumnDef::new(Alias::new("category_id"))
                                .big_integer()
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("tags")).string_len(1000).null())
                        .col(ColumnDef::new(Alias::new("cover")).text().null())
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .tiny_integer()
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_normal_index(
            manager,
            "article_revisions",
            "article_id",
            "idx_article_revisions_article",
        )
        .await?;

        // --- media ---
        if !manager.has_table("media").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("media"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("file_name"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("original_name"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("url")).text().not_null())
                        .col(ColumnDef::new(Alias::new("thumbnail_url")).text().null())
                        .col(
                            ColumnDef::new(Alias::new("mime_type"))
                                .string_len(100)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("size_bytes"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("width")).integer().not_null())
                        .col(ColumnDef::new(Alias::new("height")).integer().not_null())
                        .col(
                            ColumnDef::new(Alias::new("uploaded_by"))
                                .big_integer()
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }

        // --- notifications ---
        if !manager.has_table("notifications").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("notifications"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("user_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("kind")).string_len(40).not_null())
                        .col(
                            ColumnDef::new(Alias::new("title"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("content")).text().not_null())
                        .col(ColumnDef::new(Alias::new("link")).string_len(500).null())
                        .col(ColumnDef::new(Alias::new("read_at")).date_time().null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_normal_index(
            manager,
            "notifications",
            "user_id",
            "idx_notifications_user",
        )
        .await?;

        // --- email_tokens ---
        if !manager.has_table("email_tokens").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("email_tokens"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("user_id"))
                                .big_integer()
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("email"))
                                .string_len(100)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("token_hash"))
                                .string_len(64)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("purpose"))
                                .string_len(20)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("expires_at"))
                                .date_time()
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("used_at")).date_time().null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_normal_index(
            manager,
            "email_tokens",
            "token_hash",
            "idx_email_tokens_hash",
        )
        .await?;

        // --- subscribers ---
        if !manager.has_table("subscribers").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("subscribers"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("email"))
                                .string_len(100)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("name")).string_len(80).null())
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .string_len(20)
                                .not_null()
                                .default("pending"),
                        )
                        .col(
                            ColumnDef::new(Alias::new("confirm_token_hash"))
                                .string_len(64)
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("unsubscribe_token_hash"))
                                .string_len(64)
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .col(
                            ColumnDef::new(Alias::new("confirmed_at"))
                                .date_time()
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("unsubscribed_at"))
                                .date_time()
                                .null(),
                        )
                        .to_owned(),
                )
                .await?;
        }
        add_unique_index(manager, "subscribers", "email", "ux_subscribers_email").await?;

        // --- email_outbox ---
        if !manager.has_table("email_outbox").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("email_outbox"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("to_email"))
                                .string_len(255)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("subject"))
                                .string_len(500)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("body_text")).text().not_null())
                        .col(ColumnDef::new(Alias::new("body_html")).text().null())
                        .col(
                            ColumnDef::new(Alias::new("status"))
                                .string_len(20)
                                .not_null(),
                        )
                        .col(ColumnDef::new(Alias::new("error")).text().null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }

        // --- audit_logs ---
        if !manager.has_table("audit_logs").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("audit_logs"))
                        .if_not_exists()
                        .col(id_column())
                        .col(ColumnDef::new(Alias::new("user_id")).big_integer().null())
                        .col(ColumnDef::new(Alias::new("username")).string_len(80).null())
                        .col(
                            ColumnDef::new(Alias::new("action"))
                                .string_len(160)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("resource_type"))
                                .string_len(40)
                                .null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("resource_id"))
                                .string_len(80)
                                .null(),
                        )
                        .col(ColumnDef::new(Alias::new("detail")).text().null())
                        .col(ColumnDef::new(Alias::new("ip")).string_len(64).null())
                        .col(ColumnDef::new(Alias::new("created_at")).date_time().null())
                        .to_owned(),
                )
                .await?;
        }
        add_normal_index(
            manager,
            "audit_logs",
            "created_at",
            "idx_audit_logs_created",
        )
        .await?;

        // --- daily_stats ---
        if !manager.has_table("daily_stats").await? {
            manager
                .create_table(
                    Table::create()
                        .table(Alias::new("daily_stats"))
                        .if_not_exists()
                        .col(id_column())
                        .col(
                            ColumnDef::new(Alias::new("stat_date"))
                                .string_len(10)
                                .not_null(),
                        )
                        .col(
                            ColumnDef::new(Alias::new("views"))
                                .big_integer()
                                .not_null()
                                .default(0),
                        )
                        .col(
                            ColumnDef::new(Alias::new("likes"))
                                .big_integer()
                                .not_null()
                                .default(0),
                        )
                        .col(
                            ColumnDef::new(Alias::new("articles"))
                                .big_integer()
                                .not_null()
                                .default(0),
                        )
                        .col(
                            ColumnDef::new(Alias::new("comments"))
                                .big_integer()
                                .not_null()
                                .default(0),
                        )
                        .col(
                            ColumnDef::new(Alias::new("users"))
                                .big_integer()
                                .not_null()
                                .default(0),
                        )
                        .col(
                            ColumnDef::new(Alias::new("subscribers"))
                                .big_integer()
                                .not_null()
                                .default(0),
                        )
                        .to_owned(),
                )
                .await?;
        }
        add_index_if_missing(
            manager,
            "daily_stats",
            "stat_date",
            "ux_daily_stats_date",
            true,
        )
        .await?;

        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // Additive release migration: data-preserving rollback is handled by database backups.
        Ok(())
    }
}

async fn add_index_if_missing(
    manager: &SchemaManager<'_>,
    table: &'static str,
    column: &'static str,
    name: &'static str,
    unique: bool,
) -> Result<(), DbErr> {
    if manager.has_index(table, name).await? {
        return Ok(());
    }
    let mut index = Index::create();
    index
        .name(name)
        .table(Alias::new(table))
        .col(Alias::new(column));
    if unique {
        index.unique();
    }
    manager.create_index(index.to_owned()).await?;
    Ok(())
}
