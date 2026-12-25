-- Hhzx Blog 0.3.x -> article index checking (MySQL 8.0+ manual reference)
-- Recommended: run `cargo run --bin migrate` (V035IndexChecks applies this idempotently).

USE `hhzx_blog`;

ALTER TABLE `seo_push_settings`
  ADD COLUMN `bing_api_key` VARCHAR(255) DEFAULT NULL,
  ADD COLUMN `bing_site_url` VARCHAR(500) DEFAULT NULL,
  ADD COLUMN `google_service_account_json` TEXT,
  ADD COLUMN `google_site_url` VARCHAR(500) DEFAULT NULL;

CREATE TABLE IF NOT EXISTS `article_index_checks` (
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
