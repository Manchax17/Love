pub(super) mod service;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::auth::{Identity, credentials, service::limit};
use crate::error::ApiError;

#[derive(Serialize, ToSchema)]
struct Couple {
    id: Uuid,
    started_on: Option<NaiveDate>,
    days_together: Option<i64>,
    partner: Partner,
}

#[derive(Serialize, ToSchema)]
struct Partner {
    id: Uuid,
    display_name: String,
}

#[derive(Serialize, ToSchema)]
struct Invitation {
    code: String,
    expires_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
struct Accept {
    code: String,
}

#[derive(Deserialize, ToSchema)]
struct RelationshipDate {
    started_on: NaiveDate,
}

#[derive(OpenApi)]
#[openapi(
    paths(invite, accept, current, set_date, unlink),
    components(schemas(Couple, Partner, Invitation, Accept, RelationshipDate))
)]
pub(crate) struct Doc;

pub(crate) fn router() -> Router<crate::AppState> {
    Router::new()
        .route("/v1/couple/invitations", post(invite))
        .route("/v1/couple/accept", post(accept))
        .route("/v1/couple", get(current).patch(set_date).delete(unlink))
        .layer(DefaultBodyLimit::max(4096))
}

#[utoipa::path(post, path = "/v1/couple/invitations", security(("bearer" = [])),
    responses((status = 201, body = Invitation), (status = 401), (status = 409), (status = 429)))]
async fn invite(
    State(pool): State<PgPool>,
    Identity(user): Identity,
) -> Result<(StatusCode, Json<Invitation>), ApiError> {
    limit(&pool, &format!("invite:{user}"), 5).await?;
    let code = credentials::secret(18)?;
    let mut tx = pool.begin().await?;
    service::lock_user(&mut tx, user).await?;
    service::ensure_unpaired(&mut tx, &[user]).await?;
    let expires_at = sqlx::query_scalar(
        "INSERT INTO couple_invitations (issuer_id, code_hash, expires_at)
         VALUES ($1, $2, now() + interval '15 minutes') ON CONFLICT (issuer_id) DO UPDATE
         SET code_hash = excluded.code_hash, expires_at = excluded.expires_at, created_at = now()
         RETURNING expires_at",
    )
    .bind(user)
    .bind(credentials::digest(&code))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(Invitation { code, expires_at })))
}

#[utoipa::path(post, path = "/v1/couple/accept", request_body = Accept, security(("bearer" = [])),
    responses((status = 201, body = Couple), (status = 401), (status = 404), (status = 409), (status = 429)))]
async fn accept(
    State(state): State<crate::AppState>,
    Identity(user): Identity,
    Json(input): Json<Accept>,
) -> Result<(StatusCode, Json<Couple>), ApiError> {
    let pool = state.pool.clone();
    limit(&pool, &format!("accept:{user}"), 15).await?;
    let code = input.code.trim();
    if code.len() != 24 {
        return Err(ApiError::not_found());
    }
    let hash = credentials::digest(code);
    let mut tx = pool.begin().await?;
    let issuer: Uuid = sqlx::query_scalar(
        "SELECT issuer_id FROM couple_invitations WHERE code_hash = $1 AND expires_at > clock_timestamp()",
    ).bind(&hash).fetch_optional(&mut *tx).await?.ok_or_else(ApiError::not_found)?;
    if issuer == user {
        return Err(ApiError(StatusCode::CONFLICT, "self_invitation"));
    }
    let users = [issuer, user];
    let locked = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM users WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&users[..])
    .fetch_all(&mut *tx)
    .await?;
    if locked.len() != 2 {
        return Err(ApiError::not_found());
    }
    let used: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM couple_invitations WHERE code_hash = $1 AND expires_at > clock_timestamp() RETURNING issuer_id",
    ).bind(&hash).fetch_optional(&mut *tx).await?;
    if used != Some(issuer) {
        return Err(ApiError::not_found());
    }
    service::ensure_unpaired(&mut tx, &users).await?;
    let couple: Uuid = sqlx::query_scalar("INSERT INTO couples DEFAULT VALUES RETURNING id")
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO couple_members (couple_id, user_id, slot) VALUES ($1, $2, 1), ($1, $3, 2)",
    )
    .bind(couple)
    .bind(issuer)
    .bind(user)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM couple_invitations WHERE issuer_id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state
        .events
        .publish(super::notifications::Event::for_couple(couple, "couple"));
    Ok((
        StatusCode::CREATED,
        Json(service::current(&pool, user).await?),
    ))
}

#[utoipa::path(get, path = "/v1/couple", security(("bearer" = [])),
    responses((status = 200, body = Couple), (status = 401), (status = 404)))]
async fn current(
    State(pool): State<PgPool>,
    Identity(user): Identity,
) -> Result<Json<Couple>, ApiError> {
    Ok(Json(service::current(&pool, user).await?))
}

#[utoipa::path(patch, path = "/v1/couple", request_body = RelationshipDate, security(("bearer" = [])),
    responses((status = 200, body = Couple), (status = 401), (status = 404), (status = 422)))]
async fn set_date(
    State(state): State<crate::AppState>,
    Identity(user): Identity,
    Json(input): Json<RelationshipDate>,
) -> Result<Json<Couple>, ApiError> {
    if input.started_on > Utc::now().date_naive() {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_relationship_date",
        ));
    }
    let couple: Option<Uuid> = sqlx::query_scalar(
        "UPDATE couples SET started_on = $1, updated_at = now() WHERE ended_at IS NULL
         AND id = (SELECT couple_id FROM couple_members WHERE user_id = $2) RETURNING id",
    )
    .bind(input.started_on)
    .bind(user)
    .fetch_optional(&state.pool)
    .await?;
    let Some(couple) = couple else {
        return Err(ApiError::not_found());
    };
    state
        .events
        .publish(super::notifications::Event::for_couple(couple, "couple"));
    current(State(state.pool), Identity(user)).await
}

#[utoipa::path(delete, path = "/v1/couple", security(("bearer" = [])),
    responses((status = 204), (status = 401), (status = 404)))]
async fn unlink(
    State(state): State<crate::AppState>,
    Identity(user): Identity,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.pool.begin().await?;
    let members = service::end_for(&mut tx, user).await?;
    if members.is_empty() {
        return Err(ApiError::not_found());
    }
    tx.commit().await?;
    for member in members {
        state
            .events
            .publish(super::notifications::Event::for_user(member, "couple"));
    }
    Ok(StatusCode::NO_CONTENT)
}
