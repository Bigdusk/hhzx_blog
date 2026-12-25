use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

const ISSUER: &str = "hhzx_blog";
const AUDIENCE: &str = "hhzx_blog_web";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub iss: String,
    pub aud: String,
    pub iat: i64,
    pub exp: i64,
    pub uid: i64,
    pub username: String,
    /// Fingerprint of the current password hash. Changing or resetting the password changes the
    /// stored hash, which immediately invalidates every token issued for an older hash.
    pub pwd: String,
}

impl Claims {
    pub fn user_id(&self) -> AppResult<i64> {
        self.sub
            .parse::<i64>()
            .map_err(|_| AppError::Unauthorized("登录凭证无效，请重新登录".to_string()))
    }
}

pub fn create_token(
    user_id: i64,
    username: &str,
    password_hash: &str,
    secret: &str,
    ttl_hours: i64,
) -> AppResult<String> {
    let now = Utc::now().timestamp();
    let claims = Claims {
        sub: user_id.to_string(),
        iss: ISSUER.to_string(),
        aud: AUDIENCE.to_string(),
        iat: now,
        exp: now + ttl_hours * 3600,
        uid: user_id,
        username: username.to_string(),
        pwd: password_fingerprint(password_hash),
    };
    let key = EncodingKey::from_secret(secret.as_bytes())
        .map_err(|error| AppError::Internal(anyhow::anyhow!("invalid JWT secret: {error}")))?;
    encode(&Header::new(Algorithm::HS256), &claims, &key)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("failed to sign JWT: {error}")))
}

/// A non-reversible session binding derived from the already-salted password hash.
pub fn password_fingerprint(password_hash: &str) -> String {
    let digest = Sha256::digest(password_hash.as_bytes());
    digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn decode_token(token: &str, secret: &str) -> AppResult<Claims> {
    let key = DecodingKey::from_secret(secret.as_bytes())
        .map_err(|error| AppError::Internal(anyhow::anyhow!("invalid JWT secret: {error}")))?;
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&[ISSUER]);
    validation.set_audience(&[AUDIENCE]);
    validation.leeway = 30;

    decode::<Claims>(token, &key, &validation)
        .map(|data| data.claims)
        .map_err(|_| AppError::Unauthorized("登录已过期或凭证无效，请重新登录".to_string()))
}
