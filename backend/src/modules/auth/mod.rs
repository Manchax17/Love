pub(super) mod credentials;
pub(super) mod service;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRef, FromRequestParts, State},
    http::{StatusCode, header, request::Parts},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::{
    Modify, OpenApi, ToSchema,
    openapi::security::{Http, HttpAuthScheme, SecurityScheme},
};
use uuid::Uuid;

use crate::error::ApiError;

#[derive(Deserialize, ToSchema)]
struct Register {
    email: String,
    password: String,
    display_name: String,
}

#[derive(Deserialize, ToSchema)]
struct Login {
    email: String,
    password: String,
}

#[derive(Deserialize, ToSchema)]
struct Refresh {
    refresh_token: String,
}

#[derive(Deserialize, ToSchema)]
struct ProfilePatch {
    display_name: String,
}

#[derive(Deserialize, ToSchema)]
struct AccountDeletion {
    password: String,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
struct Profile {
    id: Uuid,
    email: String,
    display_name: String,
}

#[derive(Serialize, ToSchema)]
struct Tokens {
    access_token: String,
    refresh_token: String,
    expires_in: i32,
}

pub(crate) struct Identity(pub Uuid);

impl<S: Send + Sync> FromRequestParts<S> for Identity
where
    PgPool: FromRef<S>,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok());
        let token = header
            .and_then(|value| value.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token)
            .ok_or_else(ApiError::unauthorized)?;
        let hash = credentials::token_digest(token)?;
        service::auth_with_hash(&PgPool::from_ref(state), &hash)
            .await
            .map(Self)
    }
}

struct BearerDoc;

impl Modify for BearerDoc {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = &mut api.components {
            components.add_security_scheme(
                "bearer",
                SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
            );
        }
    }
}

#[derive(OpenApi)]
#[openapi(paths(register, login, refresh, logout, profile, update_profile, delete_account),
    components(schemas(Register, Login, Refresh, ProfilePatch, AccountDeletion, Profile, Tokens)),
    modifiers(&BearerDoc))]
pub(crate) struct Doc;

pub(crate) fn router() -> Router<crate::AppState> {
    Router::new()
        .route("/v1/auth/register", post(register))
        .route("/v1/auth/login", post(login))
        .route("/v1/auth/refresh", post(refresh))
        .route("/v1/auth/logout", post(logout))
        .route(
            "/v1/me",
            get(profile).patch(update_profile).delete(delete_account),
        )
        .layer(DefaultBodyLimit::max(4096))
}

fn normalize_email(value: &str) -> Result<String, ApiError> {
    let email = value.trim().to_ascii_lowercase();
    let valid = email.len() <= 254
        && email.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty()
                && user.len() <= 64
                && user
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
                && domain.contains('.')
                && domain.split('.').all(|label| {
                    !label.is_empty()
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label.len() <= 63
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        });
    if valid {
        Ok(email)
    } else {
        Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_credentials",
        ))
    }
}

fn display_name(value: &str) -> Result<&str, ApiError> {
    let name = value.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_display_name",
        ));
    }
    Ok(name)
}

#[utoipa::path(post, path = "/v1/auth/register", request_body = Register,
    responses((status = 201, body = Profile), (status = 409), (status = 422), (status = 429)))]
async fn register(
    State(pool): State<PgPool>,
    Json(input): Json<Register>,
) -> Result<(StatusCode, Json<Profile>), ApiError> {
    let email = normalize_email(&input.email)?;
    let name = display_name(&input.display_name)?;
    if input.password.chars().count() < 12 || input.password.len() > 128 {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_credentials",
        ));
    }
    service::limit(&pool, "register", 12).await?;
    service::clean_limits(&pool).await?;
    let password_hash = credentials::hash_password(input.password).await?;
    let row = sqlx::query_as::<_, Profile>(
        "INSERT INTO users (email, display_name, password_hash) VALUES ($1, $2, $3)
         ON CONFLICT (email) DO NOTHING RETURNING id, email, display_name",
    )
    .bind(email)
    .bind(name)
    .bind(password_hash)
    .fetch_optional(&pool)
    .await?
    .ok_or(ApiError(StatusCode::CONFLICT, "email_registered"))?;
    Ok((StatusCode::CREATED, Json(row)))
}

#[utoipa::path(post, path = "/v1/auth/login", request_body = Login,
    responses((status = 200, body = Tokens), (status = 401), (status = 422), (status = 429)))]
async fn login(
    State(pool): State<PgPool>,
    Json(input): Json<Login>,
) -> Result<Json<Tokens>, ApiError> {
    let email = normalize_email(&input.email)?;
    if input.password.is_empty() || input.password.len() > 128 {
        return Err(ApiError::unauthorized());
    }
    service::limit(&pool, "login", 60).await?;
    service::clean_limits(&pool).await?;
    service::limit(&pool, &format!("login:{email}"), 5).await?;
    let row =
        sqlx::query_as::<_, (Uuid, String)>("SELECT id, password_hash FROM users WHERE email = $1")
            .bind(email)
            .fetch_optional(&pool)
            .await?;
    let (user, hash) = match row {
        Some((user, hash)) => (Some(user), Some(hash)),
        None => (None, None),
    };
    let verified = credentials::verify_password(input.password, hash).await?;
    let user = user
        .filter(|_| verified)
        .ok_or_else(ApiError::unauthorized)?;
    Ok(Json(service::issue(&pool, user).await?))
}

#[utoipa::path(post, path = "/v1/auth/refresh", request_body = Refresh,
    responses((status = 200, body = Tokens), (status = 401), (status = 429)))]
async fn refresh(
    State(pool): State<PgPool>,
    Json(input): Json<Refresh>,
) -> Result<Json<Tokens>, ApiError> {
    service::limit(&pool, "refresh", 180).await?;
    Ok(Json(service::rotate(&pool, &input.refresh_token).await?))
}

#[utoipa::path(post, path = "/v1/auth/logout", request_body = Refresh,
    responses((status = 204), (status = 401)))]
async fn logout(
    State(pool): State<PgPool>,
    Json(input): Json<Refresh>,
) -> Result<StatusCode, ApiError> {
    let hash = credentials::token_digest(&input.refresh_token)?;
    sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE refresh_hash = $1 AND revoked_at IS NULL",
    )
    .bind(hash)
    .execute(&pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/v1/me", security(("bearer" = [])),
    responses((status = 200, body = Profile), (status = 401)))]
async fn profile(
    State(pool): State<PgPool>,
    Identity(user): Identity,
) -> Result<Json<Profile>, ApiError> {
    let profile =
        sqlx::query_as::<_, Profile>("SELECT id, email, display_name FROM users WHERE id = $1")
            .bind(user)
            .fetch_optional(&pool)
            .await?
            .ok_or_else(ApiError::unauthorized)?;
    Ok(Json(profile))
}

#[utoipa::path(patch, path = "/v1/me", request_body = ProfilePatch, security(("bearer" = [])),
    responses((status = 200, body = Profile), (status = 401), (status = 422)))]
async fn update_profile(
    State(pool): State<PgPool>,
    Identity(user): Identity,
    Json(input): Json<ProfilePatch>,
) -> Result<Json<Profile>, ApiError> {
    let name = display_name(&input.display_name)?;
    let profile = sqlx::query_as::<_, Profile>(
        "UPDATE users SET display_name = $1, updated_at = now() WHERE id = $2
         RETURNING id, email, display_name",
    )
    .bind(name)
    .bind(user)
    .fetch_optional(&pool)
    .await?
    .ok_or_else(ApiError::unauthorized)?;
    Ok(Json(profile))
}

#[utoipa::path(delete, path = "/v1/me", request_body = AccountDeletion, security(("bearer" = [])),
    responses((status = 204), (status = 401), (status = 429)))]
async fn delete_account(
    State(pool): State<PgPool>,
    Identity(user): Identity,
    Json(input): Json<AccountDeletion>,
) -> Result<StatusCode, ApiError> {
    service::limit(&pool, &format!("delete-account:{user}"), 5).await?;
    if input.password.is_empty() || input.password.len() > 128 {
        return Err(ApiError::unauthorized());
    }
    let hash = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user)
        .fetch_optional(&pool)
        .await?;
    if !credentials::verify_password(input.password, hash).await? {
        return Err(ApiError::unauthorized());
    }
    let mut tx = pool.begin().await?;
    super::couples::service::lock_user(&mut tx, user).await?;
    super::couples::service::end_for(&mut tx, user).await?;
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
