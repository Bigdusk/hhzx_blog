-- Hhzx Blog 0.3.x -> FULLTEXT article search index (MySQL 8.0+ manual reference).
-- Recommended: run `cargo run --bin migrate`; V038FullTextSearch applies this idempotently.
-- SQLite databases use FTS5 external-content table `article_fts` (trigram tokenizer) with
-- insert/update/delete triggers; see migration V038FullTextSearch.

USE `hhzx_blog`;

ALTER TABLE `article`
  ADD FULLTEXT INDEX `ft_article_search`
    (`title`, `markdown`, `seo_title`, `seo_description`, `seo_keywords`)
    WITH PARSER ngram;
