-- Hhzx Blog 0.2.x -> 站点设置增强（首页装饰图、首页文案、页脚 HTML 注入）
-- 目标数据库：MySQL 8.0+ / MariaDB 10.6+
-- 使用前请先备份：mysqldump -u root -p hhzx_blog > backup_before_v3.sql
--
-- k_v 之前是 VARCHAR(255)，放不下较长的自定义 HTML、背景图 URL 或文案。
-- 改为 TEXT 后，后端会为旧库缺失的新设置项自动使用默认值，无需手工插入数据。

USE `hhzx_blog`;

ALTER TABLE `k_v` MODIFY COLUMN `value` TEXT NULL;
