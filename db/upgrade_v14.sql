-- Hhzx Blog 0.3.x -> built-in inbound SMTP inbox storage (MySQL 8.0+ manual reference).
-- Recommended: run `cargo run --bin migrate`; V041InboundMail applies this idempotently.
-- After migrating, configure the domain MX/A records and publish the API container's TCP port
-- (Docker Compose publishes host port 25 -> container port 2525 by default).

USE `hhzx_blog`;

CREATE TABLE IF NOT EXISTS `mail_messages` (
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
