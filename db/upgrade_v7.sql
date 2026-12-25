-- Hhzx Blog 0.3.x -> runtime-editable SEO push settings (MySQL 8.0+ manual reference)
-- Recommended: run `cargo run --bin migrate` (V034SeoPushSettings creates this idempotently).
-- Runtime settings are lazily seeded from existing environment variables on first access.

USE `hhzx_blog`;

CREATE TABLE IF NOT EXISTS `seo_push_settings` (
  `id` BIGINT NOT NULL,
  `auto_submit` TINYINT(1) NOT NULL DEFAULT 1,
  `indexnow_enabled` TINYINT(1) NOT NULL DEFAULT 1,
  `indexnow_key` VARCHAR(191) NOT NULL,
  `indexnow_endpoint` VARCHAR(500) NOT NULL,
  `indexnow_key_location` VARCHAR(500) NOT NULL,
  `baidu_token` VARCHAR(255) DEFAULT NULL,
  `baidu_site` VARCHAR(255) NOT NULL,
  `baidu_endpoint` VARCHAR(500) NOT NULL,
  `timeout_secs` INT NOT NULL DEFAULT 8,
  `updated_at` DATETIME DEFAULT NULL,
  `updated_by` BIGINT DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci COMMENT='SEO 推送运行时配置（后台可热更新）';
