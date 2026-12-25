use argon2::{Argon2, PasswordHasher, PasswordVerifier};

use crate::error::{AppError, AppResult};

/// Hash a password with Argon2id using a fresh random salt.
pub async fn hash_password(password: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|hash| hash.to_string())
            .map_err(|error| anyhow::anyhow!("password hashing failed: {error}"))
    })
    .await
    .map_err(|error| AppError::Internal(error.into()))?
    .map_err(AppError::Internal)
}

/// Verify a password against an Argon2 PHC string. Legacy plaintext values are handled separately by callers.
pub async fn verify_password(password: String, hash: String) -> bool {
    if !hash.starts_with("$argon2") {
        return false;
    }
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .verify_password(password.as_bytes(), hash.as_str())
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

/// Compare a legacy plaintext password. Only used once to transparently migrate old databases.
pub fn legacy_password_matches(password: &str, stored: &str) -> bool {
    !stored.starts_with("$argon2") && constant_time_eq(password.as_bytes(), stored.as_bytes())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}
