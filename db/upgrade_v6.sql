-- Hhzx Blog 0.3.x -> SEO auto-submit push log table (MySQL 8.0+ manual reference)
-- Recommended: run `cargo run --bin migrate` (V032SeoPushLogs creates this idempotently on MySQL/SQLite).

USE `hhzx_blog`;

CREATE TABLE IF NOT EXISTS `seo_push_logs` (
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

CREATE TABLE IF NOT EXISTS `article_slug_history` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `article_id` BIGINT NOT NULL,
  `slug` VARCHAR(191) NOT NULL,
  `created_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `ux_slug_history_slug` (`slug`),
  KEY `idx_slug_history_article` (`article_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章历史 slug（用于 301 重定向）';
