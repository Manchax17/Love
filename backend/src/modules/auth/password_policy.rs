use axum::http::StatusCode;

use crate::error::ApiError;

const MIN_CHARACTERS: usize = 15;
const MAX_CHARACTERS: usize = 128;

// Full-string, locally checked starter list. No password or digest leaves DateAPP.
const BLOCKED: &[&str] = &[
    "123456789012345",
    "1234567890123456",
    "passwordpassword",
    "password12345678",
    "qwertyuiopasdfgh",
    "qwertyuiopqwerty",
    "letmeinletmeinletmein",
    "dateappdateappdateapp",
];

pub(super) fn validate_registration(
    password: &str,
    confirmation: Option<&str>,
) -> Result<(), ApiError> {
    let length = password.chars().count();
    if length < MIN_CHARACTERS {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "password_too_short",
        ));
    }
    if length > MAX_CHARACTERS {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "password_too_long",
        ));
    }
    if BLOCKED
        .iter()
        .any(|entry| password.eq_ignore_ascii_case(entry))
    {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "password_blocklisted",
        ));
    }
    if confirmation != Some(password) {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "password_confirmation_mismatch",
        ));
    }
    Ok(())
}

// Existing accounts do not have to meet a new enrollment minimum or blocklist.
pub(super) fn can_verify(password: &str) -> bool {
    !password.is_empty() && password.chars().count() <= MAX_CHARACTERS
}
