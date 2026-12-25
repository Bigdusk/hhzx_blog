-- Upgrade an existing hhzx_blog 0.1.x database to 0.2.x
-- Tested syntax target: MySQL 8.0+ (uses JSON_TABLE).
-- BACK UP YOUR DATABASE FIRST:  mysqldump -u root -p hhzx_blog > backup_before_v2.sql

USE `hhzx_blog`;

-- 1. Add the new permission codes. Existing id 0 permission with description='*'
--    is still recognised by the backend as the administrator wildcard.
INSERT IGNORE INTO `permissions` (`permission_name`, `description`) VALUES
  ('dashboard:view', '访问后台仪表盘'),
  ('article:write', '发布和管理自己的文章'),
  ('article:manage', '管理全部文章'),
  ('category:manage', '管理分类'),
  ('tag:manage', '管理标签'),
  ('comment:manage', '管理评论'),
  ('user:manage', '管理用户'),
  ('role:manage', '管理角色与权限'),
  ('timeline:manage', '管理站点时间线'),
  ('settings:manage', '管理站点设置'),
  ('file:upload', '上传图片文件');

-- Give the existing "用户" role the new default author permissions.
INSERT IGNORE INTO `roles_permissions` (`roles_id`, `permissions_id`)
SELECT r.id, p.id
FROM `roles` r
JOIN `permissions` p
  ON p.permission_name IN ('dashboard:view', 'article:write', 'file:upload')
WHERE r.role_name = '用户';

-- 2. Make sure the old admin role still carries the wildcard.
INSERT IGNORE INTO `roles_permissions` (`roles_id`, `permissions_id`)
SELECT r.id, p.id
FROM `roles` r
JOIN `permissions` p ON p.permission_name = '*'
WHERE r.role_name = '管理员';

-- 3. The old frontend labeled status 0 as published and status 1 as draft,
--    while the public query only returned status 0. Normalize to 0=draft, 1=published.
UPDATE `article`
SET `status` = CASE `status` WHEN 0 THEN 1 WHEN 1 THEN 0 ELSE `status` END;

-- 4. Rebuild normalized tag relations from the legacy comma-separated column.
DELETE l1 FROM `article_tags` l1
JOIN `article_tags` l2
  ON l1.article_id = l2.article_id AND l1.tag_id = l2.tag_id AND l1.id > l2.id;

INSERT IGNORE INTO `tags` (`tag_name`, `created_at`, `updated_at`)
SELECT DISTINCT TRIM(j.tag_name), NOW(), NOW()
FROM `article` a
JOIN JSON_TABLE(
  CONCAT('["', REPLACE(a.article_tags, ',', '","'), '"]'),
  '$[*]' COLUMNS (tag_name VARCHAR(255) PATH '$')
) j
WHERE a.article_tags IS NOT NULL AND TRIM(a.article_tags) <> ''
  AND TRIM(j.tag_name) <> '';

INSERT IGNORE INTO `article_tags` (`article_id`, `tag_id`)
SELECT DISTINCT a.id, t.id
FROM `article` a
JOIN JSON_TABLE(
  CONCAT('["', REPLACE(a.article_tags, ',', '","'), '"]'),
  '$[*]' COLUMNS (tag_name VARCHAR(255) PATH '$')
) j
JOIN `tags` t ON t.tag_name = TRIM(j.tag_name)
WHERE a.article_tags IS NOT NULL AND TRIM(a.article_tags) <> ''
  AND TRIM(j.tag_name) <> '';

-- Prevent duplicate tag links in the upgraded schema (ignore error if already added).
ALTER TABLE `article_tags` ADD UNIQUE KEY `uk_article_tag` (`article_id`, `tag_id`);

-- 5. Old cover URLs pointed at the authenticated /file/download endpoint.
--    Move/upload the actual files into the API uploads directory (UPLOAD_DIR) and
--    rewrite the stored URLs to the new public /uploads/{filename} path.
UPDATE `article`
SET `cover` = CONCAT('/uploads/', SUBSTRING(`cover`, LENGTH('https://127.0.0.1:8888/file/download/') + 1))
WHERE `cover` LIKE 'https://127.0.0.1:8888/file/download/%';

-- 6. Legacy plaintext passwords are automatically re-hashed with Argon2id on the
--    first successful login by backend v0.2. Passwords already stored as Argon2 PHC
--    strings are left untouched.

-- 7. Site settings stored in k_v are created automatically on backend startup when
--    the table is empty. Existing custom values are preserved.

-- 8. Recommended after moving to HTTPS / production:
--    rotate JWT_SECRET and change the default admin password.
