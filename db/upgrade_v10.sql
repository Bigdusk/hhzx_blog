-- Hhzx Blog 0.3.x -> responsive medium image variant (MySQL 8.0+ manual reference).
-- Recommended: run `cargo run --bin migrate`; V037MediaMedium applies this idempotently.

USE `hhzx_blog`;

ALTER TABLE `media`
  ADD COLUMN `medium_url` TEXT;
