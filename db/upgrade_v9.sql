-- Hhzx Blog 0.3.x -> durable notification queue, automatic e-mail retry and bounce tracking (MySQL 8.0+).
-- Recommended: run `cargo run --bin migrate`; V036DurableQueue applies this idempotently.

USE `hhzx_blog`;

ALTER TABLE `email_outbox`
  ADD COLUMN `attempts` INT NOT NULL DEFAULT 0,
  ADD COLUMN `max_attempts` INT NOT NULL DEFAULT 5,
  ADD COLUMN `next_attempt_at` DATETIME DEFAULT NULL,
  ADD COLUMN `last_attempt_at` DATETIME DEFAULT NULL,
  ADD COLUMN `bounced_at` DATETIME DEFAULT NULL,
  ADD KEY `idx_email_outbox_status` (`status`);

CREATE TABLE IF NOT EXISTS `notification_jobs` (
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
