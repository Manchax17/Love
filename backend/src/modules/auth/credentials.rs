use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

use crate::error::ApiError;

pub async fn hash_password(password: String) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|hash| hash.to_string())
            .map_err(|_| ApiError::internal())
    })
    .await
    .map_err(|_| ApiError::internal())?
}

pub async fn verify_password(password: String, hash: Option<String>) -> Result<bool, ApiError> {
    tokio::task::spawn_blocking(move || match hash {
        Some(hash) => {
            let hash = PasswordHash::new(&hash).map_err(|_| ApiError::internal())?;
            Ok(Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .is_ok())
        }
        None => {
            // Match the password work for a nonexistent user without disclosing account existence.
            Argon2::default()
                .hash_password(password.as_bytes())
                .map_err(|_| ApiError::internal())?;
            Ok(false)
        }
    })
    .await
    .map_err(|_| ApiError::internal())?
}

pub fn secret(size: usize) -> Result<String, ApiError> {
    let mut bytes = vec![0; size];
    getrandom::fill(&mut bytes).map_err(|_| ApiError::internal())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn digest(value: &str) -> Vec<u8> {
    Sha256::digest(value.as_bytes()).to_vec()
}

pub fn bearer_hash(headers: &axum::http::HeaderMap) -> Result<Vec<u8>, ApiError> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token)
        .ok_or_else(ApiError::unauthorized)?;
    token_digest(token)
}

pub fn token_digest(token: &str) -> Result<Vec<u8>, ApiError> {
    let mut bytes = [0; 32];
    if token.len() != 43 || URL_SAFE_NO_PAD.decode_slice(token, &mut bytes).ok() != Some(32) {
        return Err(ApiError::unauthorized());
    }
    Ok(digest(token))
}
