use std::collections::HashSet;

use crate::error::{AppError, AppResult};

pub fn required_text(
    field: &str,
    value: &str,
    min_chars: usize,
    max_chars: usize,
) -> AppResult<String> {
    let value = value.trim();
    let length = value.chars().count();
    if length < min_chars {
        return Err(AppError::BadRequest(format!(
            "{field}不能少于 {min_chars} 个字符"
        )));
    }
    if length > max_chars {
        return Err(AppError::BadRequest(format!(
            "{field}不能超过 {max_chars} 个字符"
        )));
    }
    Ok(value.to_string())
}

pub fn optional_text(
    field: &str,
    value: Option<&str>,
    max_chars: usize,
) -> AppResult<Option<String>> {
    match value.map(str::trim) {
        None | Some("") => Ok(None),
        Some(value) => {
            if value.chars().count() > max_chars {
                return Err(AppError::BadRequest(format!(
                    "{field}不能超过 {max_chars} 个字符"
                )));
            }
            Ok(Some(value.to_string()))
        }
    }
}

pub fn validate_username(value: &str) -> AppResult<String> {
    let value = value.trim();
    let length = value.chars().count();
    if !(3..=30).contains(&length) {
        return Err(AppError::BadRequest(
            "用户名长度必须在 3 到 30 个字符之间".to_string(),
        ));
    }
    if !value
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
    {
        return Err(AppError::BadRequest(
            "用户名只能包含字母、数字、下划线和短横线".to_string(),
        ));
    }
    Ok(value.to_string())
}

pub fn validate_email(value: &str) -> AppResult<String> {
    let value = value.trim().to_ascii_lowercase();
    if value.len() > 100 || value.chars().any(char::is_whitespace) {
        return Err(AppError::BadRequest("邮箱格式不正确".to_string()));
    }
    let Some((local, domain)) = value.split_once('@') else {
        return Err(AppError::BadRequest("邮箱格式不正确".to_string()));
    };
    if local.is_empty()
        || domain.is_empty()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || value.matches('@').count() != 1
    {
        return Err(AppError::BadRequest("邮箱格式不正确".to_string()));
    }
    Ok(value)
}

/// Normalize and validate a mail domain used for managed mailbox addresses.
pub fn validate_mail_domain(value: &str) -> AppResult<String> {
    let domain = value.trim().to_ascii_lowercase();
    if domain.is_empty() || domain.len() > 253 || !domain.contains('.') {
        return Err(AppError::BadRequest(
            "邮箱域名格式不正确，例如 mail.example.com".to_string(),
        ));
    }
    for label in domain.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        {
            return Err(AppError::BadRequest(
                "邮箱域名格式不正确，每一段只能包含字母、数字和短横线".to_string(),
            ));
        }
    }
    Ok(domain)
}

/// Validate the part before `@`. The local part is intentionally lowercase and restricted to
/// characters that are safe in URLs, logs and the web forms used by this project.
pub fn validate_mail_local_part(value: &str) -> AppResult<String> {
    let local = value.trim().to_ascii_lowercase();
    let bytes = local.as_bytes();
    let valid_edge = |byte: u8| byte.is_ascii_alphanumeric();
    if local.is_empty()
        || local.len() > 64
        || !valid_edge(bytes[0])
        || !valid_edge(bytes[bytes.len() - 1])
        || local.contains("..")
        || !local
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(AppError::BadRequest(
            "邮箱前缀需为 1-64 位字母、数字、点、下划线或短横线，且以字母或数字开头和结尾"
                .to_string(),
        ));
    }
    Ok(local)
}

/// Return `(full_address, local_part, domain)` in canonical lowercase form.
pub fn normalize_mailbox_address(value: &str) -> AppResult<(String, String, String)> {
    let trimmed = value.trim();
    let Some((local, domain)) = trimmed.split_once('@') else {
        return Err(AppError::BadRequest(
            "邮箱地址必须包含 @ 和域名，例如 alice@example.com".to_string(),
        ));
    };
    if trimmed.matches('@').count() != 1 {
        return Err(AppError::BadRequest("邮箱格式不正确".to_string()));
    }
    let local = validate_mail_local_part(local)?;
    let domain = validate_mail_domain(domain)?;
    let address = format!("{local}@{domain}");
    if address.len() > 255 {
        return Err(AppError::BadRequest(
            "邮箱地址不能超过 255 个字符".to_string(),
        ));
    }
    Ok((address, local, domain))
}

/// Convert a username into a conservative, URL-friendly mailbox local part.
pub fn mailbox_local_part_from_username(username: &str) -> String {
    let mut cleaned = String::new();
    for character in username.trim().to_ascii_lowercase().chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
            if character == '.' && cleaned.ends_with('.') {
                continue;
            }
            cleaned.push(character);
        }
    }
    let trimmed = cleaned
        .trim_matches(|character: char| !character.is_ascii_alphanumeric())
        .trim_end_matches(['.', '-', '_'])
        .chars()
        .take(64)
        .collect::<String>();
    let trimmed = trimmed.trim_matches(|character: char| !character.is_ascii_alphanumeric());
    if trimmed.is_empty() {
        "user".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn validate_password(value: &str) -> AppResult<()> {
    let length = value.chars().count();
    if !(8..=128).contains(&length) {
        return Err(AppError::BadRequest(
            "密码长度必须在 8 到 128 个字符之间".to_string(),
        ));
    }
    let has_letter = value.chars().any(|character| character.is_alphabetic());
    let has_digit = value.chars().any(|character| character.is_ascii_digit());
    if !has_letter || !has_digit {
        return Err(AppError::BadRequest(
            "密码必须同时包含字母和数字".to_string(),
        ));
    }
    Ok(())
}

/// Allow only relative upload URLs or absolute http(s) URLs.
pub fn validate_optional_url(
    field: &str,
    value: Option<&str>,
    max_chars: usize,
) -> AppResult<Option<String>> {
    let Some(value) = optional_text(field, value, max_chars)? else {
        return Ok(None);
    };
    if value.starts_with("/uploads/") && !value.contains("..") && !value.contains('\\') {
        return Ok(Some(value));
    }
    if let Ok(uri) = value.parse::<axum::http::Uri>() {
        let scheme = uri.scheme_str().unwrap_or_default();
        if (scheme == "http" || scheme == "https") && uri.authority().is_some() {
            return Ok(Some(value));
        }
    }
    Err(AppError::BadRequest(format!(
        "{field}必须是 http(s) 链接或 /uploads/ 路径"
    )))
}

pub fn validate_web_url(value: Option<&str>) -> AppResult<Option<String>> {
    let Some(value) = optional_text("网址", value, 255)? else {
        return Ok(None);
    };
    if let Ok(uri) = value.parse::<axum::http::Uri>() {
        let scheme = uri.scheme_str().unwrap_or_default();
        if (scheme == "http" || scheme == "https") && uri.authority().is_some() {
            return Ok(Some(value));
        }
    }
    Err(AppError::BadRequest(
        "网址必须以 http:// 或 https:// 开头".to_string(),
    ))
}

pub fn normalize_tags(input: Vec<String>) -> AppResult<Vec<String>> {
    if input.len() > 8 {
        return Err(AppError::BadRequest(
            "一篇文章最多添加 8 个标签".to_string(),
        ));
    }
    let mut seen = HashSet::new();
    let mut tags = Vec::new();
    for raw in input {
        let tag = raw.trim().trim_start_matches('#').trim().to_string();
        if tag.is_empty() {
            continue;
        }
        if tag.chars().count() > 20 {
            return Err(AppError::BadRequest(
                "单个标签不能超过 20 个字符".to_string(),
            ));
        }
        let key = tag.to_lowercase();
        if seen.insert(key) {
            tags.push(tag);
        }
    }
    Ok(tags)
}

/// Migration-only cleanup for historical comma-separated tags that may violate current write
/// limits. It truncates/skips invalid legacy entries instead of aborting application startup.
pub fn normalize_legacy_tags(input: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut tags = Vec::new();
    for raw in input {
        let clean = raw.trim().trim_start_matches('#').trim();
        let tag: String = clean.chars().take(20).collect();
        let tag = tag.trim().to_string();
        if tag.is_empty() {
            continue;
        }
        if seen.insert(tag.to_lowercase()) {
            tags.push(tag);
            if tags.len() >= 8 {
                break;
            }
        }
    }
    tags
}

pub fn validate_comment_text(value: &str) -> AppResult<String> {
    required_text("评论内容", value, 1, 1000)
}

pub fn validate_article_status(status: i8) -> AppResult<()> {
    if matches!(status, 0..=2) {
        Ok(())
    } else {
        Err(AppError::BadRequest(
            "文章状态只能是 0（草稿）、1（已发布）或 2（定时发布）".to_string(),
        ))
    }
}

pub fn validate_optional_http_url(
    field: &str,
    value: Option<&str>,
    max_chars: usize,
) -> AppResult<Option<String>> {
    let Some(value) = optional_text(field, value, max_chars)? else {
        return Ok(None);
    };
    if let Ok(uri) = value.parse::<axum::http::Uri>() {
        let scheme = uri.scheme_str().unwrap_or_default();
        if (scheme == "http" || scheme == "https") && uri.authority().is_some() {
            return Ok(Some(value));
        }
    }
    Err(AppError::BadRequest(format!("{field}必须是 http(s) 链接")))
}

pub fn validate_qq(value: &str) -> AppResult<String> {
    let value = value.trim();
    if !(5..=15).contains(&value.len())
        || !value.chars().all(|character| character.is_ascii_digit())
    {
        return Err(AppError::BadRequest("QQ 号应为 5 到 15 位数字".to_string()));
    }
    Ok(value.to_string())
}

/// Build a plain-text excerpt from Markdown without executing or trusting any embedded HTML.
pub fn markdown_excerpt(markdown: &str, max_chars: usize) -> String {
    let mut text = String::new();
    let mut in_code_block = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code_block = !in_code_block;
            continue;
        }
        if in_code_block || trimmed.starts_with('!') && trimmed.contains("](") {
            continue;
        }
        let mut cleaned = trimmed
            .trim_start_matches('#')
            .trim_start_matches('>')
            .trim_start_matches('-')
            .trim_start_matches('*')
            .trim_start_matches('+')
            .trim()
            .to_string();
        // Links / images: keep only the visible label.
        while let Some(start) = cleaned.find("![") {
            if let Some(end) = cleaned[start..].find("](") {
                let end = start + end;
                if let Some(close) = cleaned[end..].find(')') {
                    let mut next = String::new();
                    next.push_str(&cleaned[..start]);
                    next.push_str(&cleaned[end + close + 1..]);
                    cleaned = next;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        while let Some(start) = cleaned.find('[') {
            if let Some(relative_end) = cleaned[start..].find("](") {
                let end = start + relative_end;
                if let Some(close) = cleaned[end..].find(')') {
                    let label = cleaned[start + 1..end].to_string();
                    let mut next = String::new();
                    next.push_str(&cleaned[..start]);
                    next.push_str(&label);
                    next.push_str(&cleaned[end + close + 1..]);
                    cleaned = next;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        let cleaned = cleaned
            .replace("**", "")
            .replace("__", "")
            .replace("~~", "")
            .replace("`", "")
            .replace(['<', '>'], " ");
        text.push_str(cleaned.trim());
        text.push(' ');
        if text.chars().count() >= max_chars {
            break;
        }
    }
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut excerpt: String = collapsed.chars().take(max_chars).collect();
    if collapsed.chars().count() > max_chars {
        excerpt.push('…');
    }
    excerpt
}

pub fn reading_minutes(markdown: &str) -> u64 {
    let count = markdown
        .chars()
        .filter(|character| !character.is_whitespace())
        .count() as u64;
    (count / 350).max(1)
}

/// Convert a title to a URL-safe slug. Non-ASCII titles fall back to `post-{random}`.
pub fn slugify(input: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for character in input.trim().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
            last_dash = false;
        } else if !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').chars().take(80).collect::<String>();
    if slug.is_empty() {
        format!("post-{}", nanoid::nanoid!(8).to_lowercase())
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::{
        mailbox_local_part_from_username, normalize_legacy_tags, normalize_mailbox_address,
        validate_mail_domain, validate_mail_local_part,
    };

    #[test]
    fn mailbox_address_validators_normalize_and_reject_unsafe_values() {
        assert_eq!(
            normalize_mailbox_address(" Alice.Smith.Tag@Example.COM ").unwrap(),
            (
                "alice.smith.tag@example.com".to_string(),
                "alice.smith.tag".to_string(),
                "example.com".to_string()
            )
        );
        assert!(normalize_mailbox_address("alice@example.com@evil.test").is_err());
        assert!(normalize_mailbox_address("alice@localhost").is_err());
        assert!(normalize_mailbox_address("alice@-example.com").is_err());
        assert!(normalize_mailbox_address(".alice@example.com").is_err());
        assert!(normalize_mailbox_address("alice..bob@example.com").is_err());
        assert!(normalize_mailbox_address("alice@example..com").is_err());
        assert!(validate_mail_domain("example.com.").is_err());
        assert_eq!(
            validate_mail_domain(" Mail.Example.COM ").unwrap(),
            "mail.example.com"
        );
        assert_eq!(
            validate_mail_local_part(" Support_01 ").unwrap(),
            "support_01"
        );
        assert!(validate_mail_local_part("bad local").is_err());
        assert!(validate_mail_local_part("-bad").is_err());
    }

    #[test]
    fn mailbox_username_candidate_is_safe_and_never_empty() {
        assert_eq!(mailbox_local_part_from_username("Alice_01"), "alice_01");
        assert_eq!(mailbox_local_part_from_username("__writer--"), "writer");
        assert_eq!(mailbox_local_part_from_username("___"), "user");
        assert_eq!(mailbox_local_part_from_username("a.b"), "a.b");
        assert!(mailbox_local_part_from_username(&"a".repeat(100)).len() <= 64);
    }

    #[test]
    fn legacy_tags_are_truncated_and_capped_without_blocking_startup() {
        let input = vec![
            "  #a-long-legacy-tag-name-that-exceeds-limit  ".to_string(),
            "tag".to_string(),
            "TAG".to_string(),
            "二".repeat(30),
            "3".to_string(),
            "4".to_string(),
            "5".to_string(),
            "6".to_string(),
            "7".to_string(),
            "8".to_string(),
            "9".to_string(),
        ];
        let tags = normalize_legacy_tags(input);
        assert_eq!(tags.len(), 8);
        assert!(tags.iter().all(|tag| tag.chars().count() <= 20));
        assert_eq!(
            tags.iter()
                .filter(|tag| tag.eq_ignore_ascii_case("tag"))
                .count(),
            1
        );
    }
}
