-- Hhzx Blog 0.3.x -> managed mailbox addresses (MySQL 8.0+ manual reference).
-- Recommended: run `cargo run --bin migrate`; V040Mailboxes applies this idempotently.
-- New permission `mailbox:manage` is also inserted by `ensure_base_rbac` on API startup;
-- the built-in administrator role already holds the wildcard `*` permission.

USE `hhzx_blog`;

CREATE TABLE IF NOT EXISTS `mailboxes` (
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

INSERT INTO `permissions` (`permission_name`, `description`)
SELECT 'mailbox:manage', '管理邮箱地址与分配设置' FROM DUAL
WHERE NOT EXISTS (SELECT 1 FROM `permissions` WHERE `permission_name` = 'mailbox:manage');
