use sqlx::PgPool;
use uuid::Uuid;

use super::{Tokens, credentials};
use crate::error::ApiError;

pub async fn limit(pool: &PgPool, scope: &str, maximum: i32) -> Result<(), ApiError> {
    let key = credentials::digest(scope);
    let counted: Option<i32> = sqlx::query_scalar(
        "INSERT INTO auth_limits (key, attempts, window_expires_at)
         VALUES ($1, 1, now() + interval '1 minute')
         ON CONFLICT (key) DO UPDATE SET
           attempts = CASE WHEN auth_limits.window_expires_at <= now() THEN 1
                           ELSE auth_limits.attempts + 1 END,
           window_expires_at = CASE WHEN auth_limits.window_expires_at <= now()
               THEN excluded.window_expires_at ELSE auth_limits.window_expires_at END
         WHERE auth_limits.window_expires_at <= now() OR auth_limits.attempts < $2
         RETURNING attempts",
    )
    .bind(key)
    .bind(maximum)
    .fetch_optional(pool)
    .await?;
    if counted.is_none() {
        return Err(ApiError(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
        ));
    }
    Ok(())
}

pub async fn clean_limits(pool: &PgPool) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM auth_limits WHERE window_expires_at <= now()")
        .execute(pool)
        .await?;
    Ok(())
}

impl Tokens {
    fn new() -> Result<Self, ApiError> {
        Ok(Self {
            access_token: credentials::secret(32)?,
            refresh_token: credentials::secret(32)?,
            expires_in: 900,
        })
    }
}

pub(super) async fn issue(pool: &PgPool, user: Uuid) -> Result<Tokens, ApiError> {
    let tokens = Tokens::new()?;
    sqlx::query(
        "INSERT INTO sessions (user_id, access_hash, refresh_hash, access_expires_at, expires_at)
         VALUES ($1, $2, $3, now() + interval '15 minutes', now() + interval '30 days')",
    )
    .bind(user)
    .bind(credentials::digest(&tokens.access_token))
    .bind(credentials::digest(&tokens.refresh_token))
    .execute(pool)
    .await?;
    Ok(tokens)
}

pub(super) async fn rotate(pool: &PgPool, refresh_token: &str) -> Result<Tokens, ApiError> {
    let current = credentials::token_digest(refresh_token)?;
    let mut tokens = Tokens::new()?;
    tokens.expires_in = sqlx::query_scalar::<_, i32>(
        "UPDATE sessions SET access_hash = $1, refresh_hash = $2, updated_at = now(),
             access_expires_at = LEAST(expires_at, now() + interval '15 minutes')
         WHERE refresh_hash = $3 AND revoked_at IS NULL AND expires_at > now()
         RETURNING ceil(extract(epoch from access_expires_at - now()))::int",
    )
    .bind(credentials::digest(&tokens.access_token))
    .bind(credentials::digest(&tokens.refresh_token))
    .bind(current)
    .fetch_optional(pool)
    .await?
    .ok_or_else(ApiError::unauthorized)?;
    Ok(tokens)
}

pub async fn auth_with_hash(pool: &PgPool, hash: &[u8]) -> Result<Uuid, ApiError> {
    sqlx::query_scalar(
        "SELECT user_id FROM sessions WHERE access_hash = $1 AND revoked_at IS NULL
         AND access_expires_at > now() AND expires_at > now()",
    )
    .bind(hash)
    .fetch_optional(pool)
    .await?
    .ok_or_else(ApiError::unauthorized)
}
