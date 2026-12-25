-- Hhzx Blog 0.3.x -> performance indexes (MySQL 8.0+ manual reference)
-- Recommended: simply start the API or run `cargo run --bin migrate`; Migrator V031PerfIndexes
-- checks and creates these indexes idempotently on MySQL and SQLite.
-- Run this file only once on an older MySQL schema, after taking a backup.

USE `hhzx_blog`;

ALTER TABLE `article`
  ADD INDEX `idx_article_feed` (`status`, `deleted_at`, `publish_time`),
  ADD INDEX `idx_article_author_feed` (`user_id`, `deleted_at`, `update_time`);

ALTER TABLE `comment`
  ADD INDEX `idx_comment_thread` (`article_id`, `status`, `comment_id`, `create_time`),
  ADD INDEX `idx_comment_status_id` (`status`, `id`);

ALTER TABLE `notifications`
  ADD INDEX `idx_notifications_user_read` (`user_id`, `read_at`, `id`);

ALTER TABLE `email_tokens`
  ADD INDEX `idx_email_tokens_lookup` (`token_hash`, `purpose`, `used_at`);

ALTER TABLE `subscribers`
  ADD INDEX `idx_subscribers_status` (`status`);
