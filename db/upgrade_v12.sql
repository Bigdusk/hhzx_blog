-- Hhzx Blog 0.3.x -> multi-platform content sync targets and logs (MySQL 8.0+ manual reference).
-- Recommended: run `cargo run --bin migrate`; V039ContentSync applies this idempotently.

USE `hhzx_blog`;

CREATE TABLE IF NOT EXISTS `sync_targets` (
  `id` BIGINT NOT NULL AUTO_INCREMENT,
  `name` VARCHAR(100) NOT NULL,
  `platform` VARCHAR(30) NOT NULL,
  `enabled` TINYINT(1) NOT NULL DEFAULT 1,
  `config` TEXT NOT NULL,
  `created_at` DATETIME DEFAULT NULL,
  `updated_at` DATETIME DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='文章多平台同步目标';

CREATE TABLE IF NOT EXISTS `sync_logs` (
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
