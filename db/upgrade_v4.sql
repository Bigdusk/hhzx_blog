-- Hhzx Blog 0.2.x -> 0.3.0 手工升级参考脚本（MySQL 8.0+）
-- 推荐直接运行 `cargo run --bin migrate` 或启动 API；后端 Migrator 会幂等检查并补齐以下结构，
-- 并在启动时回填 article.slug / article_tags 兼容字段。本脚本用于审计或无法启动二进制时手工执行一次。
-- 执行前请备份数据库。已有 0.3 结构请勿重复执行 ALTER。

USE `hhzx_blog`;
SET NAMES utf8mb4;

-- 1. 放宽原先长度不足的字段
ALTER TABLE `article` MODIFY `cover` TEXT;
ALTER TABLE `user` MODIFY `avatar` TEXT;
ALTER TABLE `k_v` MODIFY `value` TEXT;

-- 2. 用户：邮箱验证状态
ALTER TABLE `user` ADD COLUMN `email_verified` TINYINT(1) NOT NULL DEFAULT 0 AFTER `update_time`;

-- 3. 文章：slug、SEO、预览、回收站
ALTER TABLE `article`
  ADD COLUMN `slug` VARCHAR(191) DEFAULT NULL AFTER `likes`,
  ADD COLUMN `seo_title` VARCHAR(255) DEFAULT NULL AFTER `slug`,
  ADD COLUMN `seo_description` VARCHAR(500) DEFAULT NULL AFTER `seo_title`,
  ADD COLUMN `seo_keywords` VARCHAR(255) DEFAULT NULL AFTER `seo_description`,
  ADD COLUMN `og_image` TEXT AFTER `seo_keywords`,
  ADD COLUMN `canonical_url` TEXT AFTER `og_image`,
  ADD COLUMN `preview_token` VARCHAR(64) DEFAULT NULL AFTER `canonical_url`,
  ADD COLUMN `deleted_at` DATETIME DEFAULT NULL AFTER `preview_token`,
  ADD UNIQUE KEY `ux_article_slug` (`slug`),
  ADD UNIQUE KEY `ux_article_preview_token` (`preview_token`),
  ADD KEY `idx_article_status_publish` (`status`,`publish_time`),
  ADD KEY `idx_article_deleted` (`deleted_at`);

-- 4. 评论：审核状态、访客管理令牌、IP
ALTER TABLE `comment`
  ADD COLUMN `status` TINYINT NOT NULL DEFAULT 1 AFTER `update_time`,
  ADD COLUMN `manage_token_hash` VARCHAR(64) DEFAULT NULL AFTER `status`,
  ADD COLUMN `ip` VARCHAR(64) DEFAULT NULL AFTER `manage_token_hash`,
  ADD KEY `idx_comment_status` (`status`);

-- 5. 新表
CREATE TABLE IF NOT EXISTS `article_likes` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `visitor_key` VARCHAR(128) NOT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_article_like_visitor` (`article_id`,`visitor_key`),
  CONSTRAINT `fk_like_article` FOREIGN KEY (`article_id`) REFERENCES `article` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `article_revisions` (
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
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `media` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `file_name` VARCHAR(255) NOT NULL,
  `original_name` VARCHAR(255) NOT NULL,
  `url` TEXT NOT NULL,
  `thumbnail_url` TEXT,
  `mime_type` VARCHAR(100) NOT NULL,
  `size_bytes` BIGINT NOT NULL,
  `width` INT NOT NULL,
  `height` INT NOT NULL,
  `uploaded_by` BIGINT DEFAULT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_media_uploaded_by` (`uploaded_by`),
  KEY `idx_media_created_at` (`created_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `notifications` (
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
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `email_tokens` (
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
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `subscribers` (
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
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `email_outbox` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `to_email` VARCHAR(255) NOT NULL,
  `subject` VARCHAR(500) NOT NULL,
  `body_text` TEXT NOT NULL,
  `body_html` TEXT,
  `status` VARCHAR(20) NOT NULL,
  `error` TEXT,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_email_outbox_created` (`created_at`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `audit_logs` (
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
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS `daily_stats` (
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
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- 6. 基础权限与默认设置（已存在则忽略）
INSERT IGNORE INTO `permissions` (`permission_name`, `description`) VALUES ('audit:view', '查看审计日志');
INSERT IGNORE INTO `roles_permissions` (`roles_id`, `permissions_id`)
  SELECT r.id, p.id FROM `roles` r JOIN `permissions` p ON p.permission_name = 'audit:view' WHERE r.role_name = '管理员';
INSERT IGNORE INTO `k_v` (`key`, `value`) VALUES ('comment_require_approval', 'false');
INSERT IGNORE INTO `k_v` (`key`, `value`) VALUES ('theme_color', '#d6a01c');

-- 7. 旧文章回填：slug、预览令牌、历史评论状态和旧的逗号标签
UPDATE `article` SET `slug` = CONCAT('post-', `id`) WHERE `slug` IS NULL OR `slug` = '';
UPDATE `article` SET `preview_token` = SHA2(CONCAT('preview-', `id`, '-', RAND()), 256) WHERE `preview_token` IS NULL;
UPDATE `comment` SET `status` = 1 WHERE `status` IS NULL;
-- 旧的 article.article_tags 逗号标签由 API 启动时的 backfill/ensure 逻辑回填到 article_tags 关联表。
