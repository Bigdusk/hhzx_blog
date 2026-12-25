-- Hhzx Blog 0.3.x -> unified control API permission (MySQL 8.0+ manual reference).
-- Recommended: simply start the API or run `cargo run --bin migrate`; ensure_base_rbac is idempotent.

USE `hhzx_blog`;

INSERT INTO `permissions` (`permission_name`, `description`)
SELECT 'control:manage', '通过统一控制 API 调整站点功能与执行运维动作' FROM DUAL
WHERE NOT EXISTS (SELECT 1 FROM `permissions` WHERE `permission_name` = 'control:manage');

-- Built-in administrator role already owns the wildcard '*' permission. To delegate control API
-- access to a custom role, grant it the new permission in the admin console or insert a link:
-- INSERT INTO roles_permissions (roles_id, permissions_id)
-- SELECT r.id, p.id FROM roles r, permissions p
-- WHERE r.role_name = 'your-role' AND p.permission_name = 'control:manage';
