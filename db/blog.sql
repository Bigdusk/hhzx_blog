-- Hhzx Blog 0.3 schema (MySQL 8.0+ / MariaDB 10.6+)
-- Fresh install is schema + base roles/permissions/settings only. No default admin or demo accounts.
-- After importing, open the web UI and complete the first-install setup wizard, or run `cargo run --bin seed_demo` explicitly for demo data.

CREATE DATABASE IF NOT EXISTS `hhzx_blog`
  DEFAULT CHARACTER SET utf8mb4
  COLLATE utf8mb4_unicode_ci;
USE `hhzx_blog`;

SET NAMES utf8mb4;
SET FOREIGN_KEY_CHECKS = 0;

DROP TABLE IF EXISTS `article_likes`;
DROP TABLE IF EXISTS `article_revisions`;
DROP TABLE IF EXISTS `article_tags`;
DROP TABLE IF EXISTS `comment`;
DROP TABLE IF EXISTS `article`;
DROP TABLE IF EXISTS `tags`;
DROP TABLE IF EXISTS `category`;
DROP TABLE IF EXISTS `timeline`;
DROP TABLE IF EXISTS `k_v`;
DROP TABLE IF EXISTS `roles_permissions`;
DROP TABLE IF EXISTS `user_roles`;
DROP TABLE IF EXISTS `permissions`;
DROP TABLE IF EXISTS `roles`;
DROP TABLE IF EXISTS `user`;
DROP TABLE IF EXISTS `media`;
DROP TABLE IF EXISTS `notifications`;
DROP TABLE IF EXISTS `email_tokens`;
DROP TABLE IF EXISTS `subscribers`;
DROP TABLE IF EXISTS `email_outbox`;
DROP TABLE IF EXISTS `audit_logs`;
DROP TABLE IF EXISTS `mailboxes`;
DROP TABLE IF EXISTS `mail_messages`;
DROP TABLE IF EXISTS `daily_stats`;
DROP TABLE IF EXISTS `seaql_migrations`;

SET FOREIGN_KEY_CHECKS = 1;

CREATE TABLE `user` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `username` VARCHAR(50) NOT NULL,
  `password` VARCHAR(255) NOT NULL,
  `email` VARCHAR(100) DEFAULT NULL,
  `nickname` VARCHAR(50) DEFAULT NULL,
  `avatar` TEXT,
  `create_time` DATETIME DEFAULT CURRENT_TIMESTAMP,
  `update_time` DATETIME DEFAULT CURRENT_TIMESTAMP,
  `email_verified` TINYINT(1) NOT NULL DEFAULT 0,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_user_username` (`username`),
  UNIQUE KEY `uk_user_email` (`email`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='用户';

CREATE TABLE `roles` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `role_name` VARCHAR(255) NOT NULL,
  `description` VARCHAR(255) DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_roles_name` (`role_name`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='角色';

CREATE TABLE `permissions` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `permission_name` VARCHAR(255) NOT NULL,
  `description` VARCHAR(255) DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_permissions_name` (`permission_name`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='权限';

CREATE TABLE `user_roles` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `user_id` BIGINT NOT NULL,
  `role_id` BIGINT NOT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_user_roles_user` (`user_id`),
  KEY `idx_user_roles_role` (`role_id`),
  CONSTRAINT `fk_user_roles_user` FOREIGN KEY (`user_id`) REFERENCES `user` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_user_roles_role` FOREIGN KEY (`role_id`) REFERENCES `roles` (`id`) ON DELETE RESTRICT
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='用户角色关联';

CREATE TABLE `roles_permissions` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `roles_id` BIGINT DEFAULT NULL,
  `permissions_id` BIGINT DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_role_permission` (`roles_id`,`permissions_id`),
  KEY `idx_rp_permission` (`permissions_id`),
  CONSTRAINT `fk_rp_role` FOREIGN KEY (`roles_id`) REFERENCES `roles` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_rp_permission` FOREIGN KEY (`permissions_id`) REFERENCES `permissions` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='角色权限关联';

CREATE TABLE `category` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `category_name` VARCHAR(50) NOT NULL,
  `ioc` VARCHAR(50) DEFAULT NULL,
  `create_time` DATETIME DEFAULT CURRENT_TIMESTAMP,
  `update_time` DATETIME DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_category_name` (`category_name`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章分类';

CREATE TABLE `tags` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `tag_name` VARCHAR(255) NOT NULL,
  `created_at` DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `updated_at` DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_tags_name` (`tag_name`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章标签';

CREATE TABLE `article` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `user_id` BIGINT DEFAULT NULL,
  `category_id` BIGINT DEFAULT NULL,
  `article_tags` VARCHAR(255) DEFAULT NULL,
  `title` VARCHAR(255) NOT NULL,
  `cover` TEXT,
  `router` VARCHAR(255) DEFAULT NULL,
  `markdown` MEDIUMTEXT,
  `html` MEDIUMTEXT,
  `publish_time` DATETIME DEFAULT NULL,
  `update_time` DATETIME DEFAULT CURRENT_TIMESTAMP,
  `status` TINYINT NOT NULL DEFAULT 0 COMMENT '0 草稿，1 已发布，2 定时发布',
  `views` BIGINT DEFAULT 0,
  `likes` BIGINT DEFAULT 0,
  `slug` VARCHAR(191) DEFAULT NULL,
  `seo_title` VARCHAR(255) DEFAULT NULL,
  `seo_description` VARCHAR(500) DEFAULT NULL,
  `seo_keywords` VARCHAR(255) DEFAULT NULL,
  `og_image` TEXT,
  `canonical_url` TEXT,
  `preview_token` VARCHAR(64) DEFAULT NULL,
  `deleted_at` DATETIME DEFAULT NULL,
  FULLTEXT KEY `ft_article_search` (`title`,`markdown`,`seo_title`,`seo_description`,`seo_keywords`) WITH PARSER ngram,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_article_slug` (`slug`),
  UNIQUE KEY `ux_article_preview_token` (`preview_token`),
  KEY `idx_article_user` (`user_id`),
  KEY `idx_article_category` (`category_id`),
  KEY `idx_article_status_publish` (`status`,`publish_time`),
  KEY `idx_article_deleted` (`deleted_at`),
  KEY `idx_article_feed` (`status`,`deleted_at`,`publish_time`),
  KEY `idx_article_author_feed` (`user_id`,`deleted_at`,`update_time`),
  CONSTRAINT `fk_article_user` FOREIGN KEY (`user_id`) REFERENCES `user` (`id`) ON DELETE SET NULL,
  CONSTRAINT `fk_article_category` FOREIGN KEY (`category_id`) REFERENCES `category` (`id`) ON DELETE RESTRICT
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章';

CREATE TABLE `article_tags` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `tag_id` BIGINT NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_article_tag` (`article_id`,`tag_id`),
  KEY `idx_article_tags_tag` (`tag_id`),
  CONSTRAINT `fk_article_tags_article` FOREIGN KEY (`article_id`) REFERENCES `article` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_article_tags_tag` FOREIGN KEY (`tag_id`) REFERENCES `tags` (`id`) ON DELETE RESTRICT
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章标签关联';

CREATE TABLE `comment` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `comment_id` BIGINT DEFAULT NULL,
  `article_id` BIGINT NOT NULL,
  `user_id` BIGINT DEFAULT NULL,
  `qq` VARCHAR(50) NOT NULL,
  `web_url` VARCHAR(255) DEFAULT NULL,
  `content` TEXT NOT NULL,
  `create_time` DATETIME DEFAULT CURRENT_TIMESTAMP,
  `update_time` DATETIME DEFAULT CURRENT_TIMESTAMP,
  `status` TINYINT NOT NULL DEFAULT 1 COMMENT '0 待审核，1 已通过，2 已驳回',
  `manage_token_hash` VARCHAR(64) DEFAULT NULL,
  `ip` VARCHAR(64) DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_comment_article` (`article_id`),
  KEY `idx_comment_parent` (`comment_id`),
  KEY `idx_comment_status` (`status`),
  KEY `idx_comment_thread` (`article_id`,`status`,`comment_id`,`create_time`),
  KEY `idx_comment_status_id` (`status`,`id`),
  CONSTRAINT `fk_comment_article` FOREIGN KEY (`article_id`) REFERENCES `article` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_comment_parent` FOREIGN KEY (`comment_id`) REFERENCES `comment` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_comment_user` FOREIGN KEY (`user_id`) REFERENCES `user` (`id`) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章评论';

CREATE TABLE `timeline` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `type` VARCHAR(50) NOT NULL DEFAULT 'info',
  `title` VARCHAR(80) NOT NULL,
  `content` VARCHAR(300) DEFAULT NULL,
  `time` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_timeline_time` (`time`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='站点时间线';

CREATE TABLE `k_v` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `key` VARCHAR(255) DEFAULT NULL,
  `value` TEXT,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_kv_key` (`key`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='站点键值设置';

CREATE TABLE `article_likes` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `visitor_key` VARCHAR(128) NOT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_article_like_visitor` (`article_id`,`visitor_key`),
  CONSTRAINT `fk_like_article` FOREIGN KEY (`article_id`) REFERENCES `article` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章点赞去重';

CREATE TABLE `article_revisions` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `editor_id` BIGINT DEFAULT NULL,
  `title` VARCHAR(255) NOT NULL,
  `markdown` MEDIUMTEXT NOT NULL,
  `category_id` BIGINT DEFAULT NULL,
  `tags` VARCHAR(1000) DEFAULT NULL,
  `cover` TEXT,
  `status` TINYINT NOT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_article_revisions_article` (`article_id`),
  CONSTRAINT `fk_revision_article` FOREIGN KEY (`article_id`) REFERENCES `article` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章版本历史';

CREATE TABLE `media` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `file_name` VARCHAR(255) NOT NULL,
  `original_name` VARCHAR(255) NOT NULL,
  `url` TEXT NOT NULL,
  `thumbnail_url` TEXT,
  `medium_url` TEXT,
  `mime_type` VARCHAR(100) NOT NULL,
  `size_bytes` BIGINT NOT NULL,
  `width` INT NOT NULL,
  `height` INT NOT NULL,
  `uploaded_by` BIGINT DEFAULT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_media_uploaded_by` (`uploaded_by`),
  KEY `idx_media_created_at` (`created_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='媒体库';

CREATE TABLE `notifications` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `user_id` BIGINT NOT NULL,
  `kind` VARCHAR(40) NOT NULL,
  `title` VARCHAR(255) NOT NULL,
  `content` TEXT NOT NULL,
  `link` VARCHAR(500) DEFAULT NULL,
  `read_at` DATETIME DEFAULT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_notifications_user` (`user_id`)
  ,KEY `idx_notifications_user_read` (`user_id`,`read_at`,`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='站内通知';

CREATE TABLE `email_tokens` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `user_id` BIGINT NOT NULL,
  `email` VARCHAR(100) NOT NULL,
  `token_hash` VARCHAR(64) NOT NULL,
  `purpose` VARCHAR(20) NOT NULL,
  `expires_at` DATETIME NOT NULL,
  `used_at` DATETIME DEFAULT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_email_tokens_hash` (`token_hash`),
  KEY `idx_email_tokens_user` (`user_id`)
  ,KEY `idx_email_tokens_lookup` (`token_hash`,`purpose`,`used_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='邮箱验证/重置令牌';

CREATE TABLE `subscribers` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `email` VARCHAR(100) NOT NULL,
  `name` VARCHAR(80) DEFAULT NULL,
  `status` VARCHAR(20) NOT NULL DEFAULT 'pending',
  `confirm_token_hash` VARCHAR(64) DEFAULT NULL,
  `unsubscribe_token_hash` VARCHAR(64) DEFAULT NULL,
  `created_at` DATETIME DEFAULT NULL,
  `confirmed_at` DATETIME DEFAULT NULL,
  `unsubscribed_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_subscribers_email` (`email`)
  ,KEY `idx_subscribers_status` (`status`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='邮件订阅者';

CREATE TABLE `email_outbox` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `to_email` VARCHAR(255) NOT NULL,
  `subject` VARCHAR(500) NOT NULL,
  `body_text` TEXT NOT NULL,
  `body_html` TEXT,
  `status` VARCHAR(20) NOT NULL,
  `error` TEXT,
  `created_at` DATETIME DEFAULT NULL,
  `attempts` INT NOT NULL DEFAULT 0,
  `max_attempts` INT NOT NULL DEFAULT 5,
  `next_attempt_at` DATETIME DEFAULT NULL,
  `last_attempt_at` DATETIME DEFAULT NULL,
  `bounced_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_email_outbox_created` (`created_at`),
  KEY `idx_email_outbox_status` (`status`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='邮件发送记录/outbox';

CREATE TABLE `mailboxes` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `address` VARCHAR(255) NOT NULL,
  `local_part` VARCHAR(64) NOT NULL,
  `domain` VARCHAR(253) NOT NULL,
  `display_name` VARCHAR(80) DEFAULT NULL,
  `user_id` BIGINT DEFAULT NULL,
  `status` VARCHAR(20) NOT NULL DEFAULT 'active',
  `source` VARCHAR(20) NOT NULL DEFAULT 'admin',
  `notes` TEXT,
  `created_at` DATETIME DEFAULT NULL,
  `updated_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_mailboxes_address` (`address`),
  UNIQUE KEY `ux_mailboxes_user_id` (`user_id`),
  KEY `idx_mailboxes_status` (`status`),
  KEY `idx_mailboxes_domain` (`domain`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='站内邮箱地址目录';

CREATE TABLE `mail_messages` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `mailbox_id` BIGINT NOT NULL,
  `message_id` VARCHAR(255) DEFAULT NULL,
  `sender` VARCHAR(320) NOT NULL,
  `from_name` VARCHAR(255) DEFAULT NULL,
  `from_email` VARCHAR(320) NOT NULL,
  `to_email` VARCHAR(255) NOT NULL,
  `subject` VARCHAR(500) NOT NULL,
  `preview` VARCHAR(500) NOT NULL,
  `body_text` TEXT NOT NULL,
  `body_html` TEXT,
  `size_bytes` BIGINT NOT NULL DEFAULT 0,
  `remote_addr` VARCHAR(64) DEFAULT NULL,
  `read_at` DATETIME DEFAULT NULL,
  `received_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_mail_messages_mailbox_time` (`mailbox_id`, `received_at`),
  KEY `idx_mail_messages_mailbox_read` (`mailbox_id`, `read_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='站内邮箱收到的邮件';

CREATE TABLE `notification_jobs` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `kind` VARCHAR(40) NOT NULL,
  `payload` TEXT NOT NULL,
  `dedup_key` VARCHAR(191) DEFAULT NULL,
  `status` VARCHAR(20) NOT NULL DEFAULT 'pending',
  `attempts` INT NOT NULL DEFAULT 0,
  `max_attempts` INT NOT NULL DEFAULT 8,
  `next_attempt_at` DATETIME DEFAULT NULL,
  `last_error` TEXT,
  `created_at` DATETIME DEFAULT NULL,
  `updated_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_notification_jobs_dedup` (`dedup_key`),
  KEY `idx_notification_jobs_status` (`status`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='持久化通知任务队列';

CREATE TABLE `sync_targets` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `name` VARCHAR(100) NOT NULL,
  `platform` VARCHAR(30) NOT NULL,
  `enabled` TINYINT(1) NOT NULL DEFAULT 1,
  `config` TEXT NOT NULL,
  `created_at` DATETIME DEFAULT NULL,
  `updated_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章多平台同步目标';

CREATE TABLE `sync_logs` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `target_id` BIGINT NOT NULL,
  `target_name` VARCHAR(100) NOT NULL,
  `platform` VARCHAR(30) NOT NULL,
  `article_version` VARCHAR(100) NOT NULL,
  `status` VARCHAR(20) NOT NULL DEFAULT 'pending',
  `attempts` INT NOT NULL DEFAULT 0,
  `http_status` INT DEFAULT NULL,
  `remote_id` VARCHAR(255) DEFAULT NULL,
  `remote_url` TEXT,
  `detail` TEXT,
  `created_at` DATETIME DEFAULT NULL,
  `updated_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_sync_logs_article` (`article_id`),
  KEY `idx_sync_logs_target` (`target_id`),
  KEY `idx_sync_logs_status` (`status`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='多平台同步日志';

CREATE TABLE `audit_logs` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `user_id` BIGINT DEFAULT NULL,
  `username` VARCHAR(80) DEFAULT NULL,
  `action` VARCHAR(160) NOT NULL,
  `resource_type` VARCHAR(40) DEFAULT NULL,
  `resource_id` VARCHAR(80) DEFAULT NULL,
  `detail` TEXT,
  `ip` VARCHAR(64) DEFAULT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_audit_logs_created` (`created_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='后台操作审计';

CREATE TABLE `seo_push_logs` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `article_title` VARCHAR(255) NOT NULL,
  `channel` VARCHAR(40) NOT NULL,
  `url` VARCHAR(1000) NOT NULL,
  `status` VARCHAR(20) NOT NULL,
  `http_status` INT DEFAULT NULL,
  `message` TEXT,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_seo_push_article` (`article_id`,`created_at`),
  KEY `idx_seo_push_channel` (`channel`,`status`,`created_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='搜索引擎自动推送记录';

CREATE TABLE `article_slug_history` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `slug` VARCHAR(191) NOT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_slug_history_slug` (`slug`),
  KEY `idx_slug_history_article` (`article_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章历史 slug（用于 301 重定向）';

CREATE TABLE `seo_push_settings` (
  `id` BIGINT NOT NULL,
  `auto_submit` TINYINT(1) NOT NULL DEFAULT 1,
  `indexnow_enabled` TINYINT(1) NOT NULL DEFAULT 1,
  `indexnow_key` VARCHAR(191) NOT NULL,
  `indexnow_endpoint` VARCHAR(500) NOT NULL,
  `indexnow_key_location` VARCHAR(500) NOT NULL,
  `baidu_token` VARCHAR(255) DEFAULT NULL,
  `baidu_site` VARCHAR(255) NOT NULL,
  `baidu_endpoint` VARCHAR(500) NOT NULL,
  `bing_api_key` VARCHAR(255) DEFAULT NULL,
  `bing_site_url` VARCHAR(500) DEFAULT NULL,
  `google_service_account_json` TEXT,
  `google_site_url` VARCHAR(500) DEFAULT NULL,
  `timeout_secs` INT NOT NULL DEFAULT 8,
  `updated_at` DATETIME DEFAULT NULL,
  `updated_by` BIGINT DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='SEO 推送运行时配置（后台可热更新）';

CREATE TABLE `article_index_checks` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `engine` VARCHAR(40) NOT NULL,
  `status` VARCHAR(20) NOT NULL,
  `http_status` INT DEFAULT NULL,
  `detail` TEXT,
  `checked_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_index_check_engine` (`article_id`,`engine`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章搜索引擎收录检查结果';

CREATE TABLE `daily_stats` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `stat_date` VARCHAR(10) NOT NULL,
  `views` BIGINT NOT NULL DEFAULT 0,
  `likes` BIGINT NOT NULL DEFAULT 0,
  `articles` BIGINT NOT NULL DEFAULT 0,
  `comments` BIGINT NOT NULL DEFAULT 0,
  `users` BIGINT NOT NULL DEFAULT 0,
  `subscribers` BIGINT NOT NULL DEFAULT 0,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_daily_stats_date` (`stat_date`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='每日趋势统计';

-- ---------------------------------------------------------------------------
-- Base data: roles, permissions and default settings only
-- ---------------------------------------------------------------------------

INSERT INTO `roles` (`id`, `role_name`, `description`) VALUES
  (1, '管理员', '站点管理员，拥有全部权限'),
  (2, '用户', '注册用户，可发布和管理自己的文章');

INSERT INTO `permissions` (`id`, `permission_name`, `description`) VALUES
  (1, '*', '拥有全部权限'),
  (2, 'dashboard:view', '访问后台仪表盘'),
  (3, 'article:write', '发布和管理自己的文章'),
  (4, 'article:manage', '管理全部文章'),
  (5, 'category:manage', '管理分类'),
  (6, 'tag:manage', '管理标签'),
  (7, 'comment:manage', '管理评论'),
  (8, 'user:manage', '管理用户'),
  (9, 'role:manage', '管理角色与权限'),
  (10, 'timeline:manage', '管理站点时间线'),
  (11, 'settings:manage', '管理站点设置'),
  (12, 'file:upload', '上传图片文件'),
  (13, 'audit:view', '查看审计日志'),
  (14, 'mailbox:manage', '管理邮箱地址与分配设置'),
  (15, 'control:manage', '通过统一控制 API 调整站点功能与执行运维动作'),
  (16, 'media:manage', '管理全部媒体并执行孤立媒体清理');

INSERT INTO `roles_permissions` (`roles_id`, `permissions_id`) VALUES
  (1, 1),
  (2, 2), (2, 3), (2, 12);

INSERT INTO `category` (`id`, `category_name`, `ioc`, `create_time`, `update_time`) VALUES
  (1, '默认', '🌱', NOW(), NOW()),
  (2, '代码', '⌨️', NOW(), NOW()),
  (3, '生活', '☕', NOW(), NOW());

INSERT INTO `k_v` (`key`, `value`) VALUES
  ('site_name', 'Hhzx Blog'),
  ('site_description', '记录代码与生活，也记录一个毕业设计的成长。'),
  ('hero_badge', 'A PERSONAL BLOG · SINCE 2024'),
  ('hero_title', 'Hello world'),
  ('hero_quote', '无根树，花正幽，贪恋荣华谁肯休。\n浮生事，苦海舟，荡去飘来不自由。'),
  ('hero_description', '记录代码与生活，也记录一个毕业设计的成长。'),
  ('hero_button_text', '开始阅读'),
  ('hero_background_image', ''),
  ('hero_left_image', ''),
  ('hero_right_image', ''),
  ('author_name', 'Hhzx'),
  ('author_avatar', ''),
  ('author_bio', '一个正在把毕业设计认真做完的开发者。'),
  ('footer_text', 'Hhzx Blog · 用文字记录成长'),
  ('footer_html', ''),
  ('icp', ''),
  ('comment_require_approval', 'false'),
  ('theme_color', '#d6a01c');
