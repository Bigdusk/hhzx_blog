use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};

use crate::error::AppResult;

const SQLITE_TRIGRAM_MIN_CHARS: usize = 3;
const MAX_FULLTEXT_RESULTS: u64 = 2000;

/// Returns content-matched article ids from the database full-text index.
///
/// * SQLite: FTS5 external-content table `article_fts` with the trigram tokenizer.
/// * MySQL: InnoDB FULLTEXT index `ft_article_search` (ngram parser for CJK when available).
///
/// `Ok(None)` means the keyword is too short for the active tokenizer or the index/database
/// backend is unavailable; callers then fall back to the legacy normalized LIKE query.
pub async fn search_article_ids(
    db: &DatabaseConnection,
    keyword: &str,
) -> AppResult<Option<Vec<i64>>> {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return Ok(Some(Vec::new()));
    }
    match db.get_database_backend() {
        DatabaseBackend::Sqlite => {
            // Trigram tokens cover substrings of three or more Unicode characters. One/two
            // character queries keep using LIKE so CJK short terms remain searchable.
            if keyword.chars().count() < SQLITE_TRIGRAM_MIN_CHARS {
                return Ok(None);
            }
            let query = format!("\"{}\"", keyword.replace('"', "\"\""));
            let sql = format!(
                "SELECT CAST(rowid AS INTEGER) FROM article_fts WHERE article_fts MATCH ? ORDER BY bm25(article_fts) LIMIT {MAX_FULLTEXT_RESULTS}"
            );
            let statement =
                Statement::from_sql_and_values(DatabaseBackend::Sqlite, sql, vec![query.into()]);
            match db.query_all_raw(statement).await {
                Ok(rows) => Ok(Some(
                    rows.into_iter()
                        .filter_map(|row| row.try_get_by_index::<i64>(0).ok())
                        .collect(),
                )),
                Err(error) => {
                    tracing::warn!(error = %error, "SQLite FTS5 查询失败，回退到 LIKE 搜索");
                    Ok(None)
                }
            }
        }
        DatabaseBackend::MySql => {
            // ngram naturally tokenizes CJK and ASCII text; one-character terms are below the
            // usual ngram token size and therefore keep the short-keyword fallback.
            if keyword.chars().count() < 2 {
                return Ok(None);
            }
            let sql = format!(
                "SELECT id FROM article WHERE MATCH(title, markdown, seo_title, seo_description, seo_keywords) AGAINST (? IN NATURAL LANGUAGE MODE) ORDER BY MATCH(title, markdown, seo_title, seo_description, seo_keywords) AGAINST (? IN NATURAL LANGUAGE MODE) DESC LIMIT {MAX_FULLTEXT_RESULTS}"
            );
            let statement = Statement::from_sql_and_values(
                DatabaseBackend::MySql,
                sql,
                vec![keyword.to_string().into(), keyword.to_string().into()],
            );
            match db.query_all_raw(statement).await {
                Ok(rows) => Ok(Some(
                    rows.into_iter()
                        .filter_map(|row| row.try_get_by_index::<i64>(0).ok())
                        .collect(),
                )),
                Err(error) => {
                    tracing::warn!(error = %error, "MySQL FULLTEXT 查询失败，回退到 LIKE 搜索");
                    Ok(None)
                }
            }
        }
        _ => Ok(None),
    }
}
