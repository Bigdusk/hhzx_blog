-- Hhzx Blog 0.3.x -> 0.3.x security/maintenance fixes (MySQL 8.0+ manual reference).
-- Recommended: simply start the API or run `cargo run --bin migrate`; ensure_base_rbac() inserts
-- missing built-in permissions idempotently. Existing custom roles are not modified automatically.

USE `hhzx_blog`;

INSERT INTO `permissions` (`permission_name`, `description`)
SELECT 'media:manage', '管理全部媒体并执行孤立媒体清理' FROM DUAL
WHERE NOT EXISTS (
  SELECT 1 FROM `permissions` WHERE `permission_name` = 'media:manage'
);

-- Built-in administrator has wildcard '*'. Grant media:manage to a custom role only if that role
-- should be allowed to list/delete every author's media and run orphan cleanup.
