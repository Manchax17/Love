mod image;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::auth::Identity;
use crate::{AppState, error::ApiError};

#[derive(Serialize, sqlx::FromRow, ToSchema)]
struct Photo {
    id: Uuid,
    owner_id: Uuid,
    created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
struct Page {
    items: Vec<Photo>,
    next_before: Option<String>,
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct PageQuery {
    before: Option<String>,
    #[serde(default)]
    received: bool,
}

#[derive(OpenApi)]
#[openapi(
    paths(list, upload, read, remove, put_avatar, read_avatar),
    components(schemas(Photo, Page))
)]
pub(crate) struct Doc;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/v1/photos", get(list).post(upload))
        .route("/v1/photos/{id}", get(read).delete(remove))
        .route("/v1/me/avatar", put(put_avatar))
        .route("/v1/users/{id}/avatar", get(read_avatar))
        .layer(DefaultBodyLimit::max(image::MAX_BYTES))
}

async fn pair(pool: &PgPool, user: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT couple_id FROM couple_members WHERE user_id = $1")
        .bind(user)
        .fetch_optional(pool)
        .await?
        .ok_or_else(ApiError::not_found)
}

#[utoipa::path(get, path = "/v1/photos", params(PageQuery), security(("bearer" = [])),
    responses((status = 200, body = Page), (status = 401), (status = 404), (status = 422)))]
async fn list(
    State(pool): State<PgPool>,
    Identity(user): Identity,
    Query(query): Query<PageQuery>,
) -> Result<Json<Page>, ApiError> {
    pair(&pool, user).await?;
    let cursor = query.before.as_deref().map(|value| {
        let (stamp, id) = value.split_once('|')?;
        Some((
            stamp.parse::<DateTime<Utc>>().ok()?,
            id.parse::<Uuid>().ok()?,
        ))
    });
    let (stamp, id) = match cursor {
        None => (None, None),
        Some(Some((stamp, id))) => (Some(stamp), Some(id)),
        Some(None) => return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "invalid_cursor")),
    };
    let mut items = sqlx::query_as::<_, Photo>(
        "SELECT p.id, p.owner_id, p.created_at FROM photos p JOIN couple_members m ON m.couple_id = p.couple_id
         WHERE m.user_id = $1 AND (NOT $2 OR p.owner_id != $1)
         AND ($3::timestamptz IS NULL OR (p.created_at, p.id) < ($3, $4))
         ORDER BY p.created_at DESC, p.id DESC LIMIT 31",
    ).bind(user).bind(query.received).bind(stamp).bind(id).fetch_all(&pool).await?;
    let next_before = if items.len() > 30 {
        items.pop();
        items
            .last()
            .map(|last| format!("{}|{}", last.created_at.to_rfc3339(), last.id))
    } else {
        None
    };
    Ok(Json(Page { items, next_before }))
}

/// Stage the key before uploading so a crash cannot leave an unowned object forever.
async fn stage(state: &AppState, bytes: Bytes) -> Result<(String, i32), ApiError> {
    let bytes = image::sanitize(bytes).await?;
    let size = i32::try_from(bytes.len()).map_err(|_| ApiError::internal())?;
    let key = format!("photos/{}.jpg", Uuid::new_v4());
    sqlx::query("INSERT INTO object_cleanup (object_key, eligible_at) VALUES ($1, now() + interval '5 minutes')")
        .bind(&key).execute(&state.pool).await?;
    state.storage.put(&key, bytes).await?;
    Ok((key, size))
}

async fn attach(tx: &mut sqlx::PgConnection, key: &str) -> Result<(), ApiError> {
    let removed = sqlx::query(
        "DELETE FROM object_cleanup WHERE object_key = $1 AND eligible_at > clock_timestamp()",
    )
    .bind(key)
    .execute(tx)
    .await?
    .rows_affected();
    if removed != 1 {
        return Err(ApiError::internal());
    }
    Ok(())
}

#[utoipa::path(post, path = "/v1/photos", request_body(content(("image/jpeg"), ("image/png"))), security(("bearer" = [])),
    responses((status = 201, body = Photo), (status = 401), (status = 404), (status = 413), (status = 415), (status = 422)))]
async fn upload(
    State(state): State<AppState>,
    Identity(user): Identity,
    bytes: Bytes,
) -> Result<(StatusCode, Json<Photo>), ApiError> {
    let expected = pair(&state.pool, user).await?;
    super::auth::service::limit(&state.pool, &format!("photo:{user}"), 12).await?;
    let (key, size) = stage(&state, bytes).await?;
    let mut tx = state.pool.begin().await?;
    let locked: Option<Uuid> =
        sqlx::query_scalar("SELECT couple_id FROM couple_members WHERE user_id = $1 FOR SHARE")
            .bind(user)
            .fetch_optional(&mut *tx)
            .await?;
    if locked != Some(expected) {
        return Err(ApiError::not_found());
    }
    let photo = sqlx::query_as::<_, Photo>(
        "INSERT INTO photos (owner_id, couple_id, object_key, byte_size) VALUES ($1, $2, $3, $4)
         RETURNING id, owner_id, created_at",
    )
    .bind(user)
    .bind(expected)
    .bind(&key)
    .bind(size)
    .fetch_one(&mut *tx)
    .await?;
    attach(&mut tx, &key).await?;
    tx.commit().await?;
    state
        .events
        .publish(super::notifications::Event::for_couple(expected, "photos"));
    Ok((StatusCode::CREATED, Json(photo)))
}

#[utoipa::path(get, path = "/v1/photos/{id}", params(("id" = Uuid, Path)), security(("bearer" = [])),
    responses((status = 200, content(("image/jpeg"))), (status = 401), (status = 404)))]
async fn read(
    State(state): State<AppState>,
    Identity(user): Identity,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let key: String = sqlx::query_scalar(
        "SELECT p.object_key FROM photos p JOIN couple_members m ON m.couple_id = p.couple_id WHERE m.user_id = $1 AND p.id = $2",
    ).bind(user).bind(id).fetch_optional(&state.pool).await?.ok_or_else(ApiError::not_found)?;
    Ok((
        [(header::CONTENT_TYPE, "image/jpeg")],
        state.storage.get(&key).await?,
    )
        .into_response())
}

#[utoipa::path(delete, path = "/v1/photos/{id}", params(("id" = Uuid, Path)), security(("bearer" = [])),
    responses((status = 204), (status = 401), (status = 404)))]
async fn remove(
    State(state): State<AppState>,
    Identity(user): Identity,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let (key, couple): (String, Uuid) = sqlx::query_as(
        "DELETE FROM photos p USING couple_members m WHERE m.user_id = $1 AND p.owner_id = $1
         AND p.couple_id = m.couple_id AND p.id = $2 RETURNING p.object_key, p.couple_id",
    )
    .bind(user)
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    state
        .events
        .publish(super::notifications::Event::for_couple(couple, "photos"));
    // The logical deletion and its cleanup entry have already committed together.
    if crate::infrastructure::clean_object(&state.pool, &state.storage, &key)
        .await
        .is_err()
    {
        tracing::warn!("could not confirm cleanup queue acknowledgement after photo deletion");
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put, path = "/v1/me/avatar", request_body(content(("image/jpeg"), ("image/png"))), security(("bearer" = [])),
    responses((status = 204), (status = 401), (status = 413), (status = 415), (status = 422)))]
async fn put_avatar(
    State(state): State<AppState>,
    Identity(user): Identity,
    bytes: Bytes,
) -> Result<StatusCode, ApiError> {
    super::auth::service::limit(&state.pool, &format!("avatar:{user}"), 5).await?;
    let (key, size) = stage(&state, bytes).await?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("INSERT INTO photos (owner_id, object_key, byte_size) VALUES ($1, $2, $3)
         ON CONFLICT (owner_id) WHERE couple_id IS NULL DO UPDATE SET object_key = excluded.object_key,
         byte_size = excluded.byte_size, created_at = now()")
        .bind(user).bind(&key).bind(size).execute(&mut *tx).await?;
    attach(&mut tx, &key).await?;
    tx.commit().await?;
    let couple: Option<Uuid> =
        sqlx::query_scalar("SELECT couple_id FROM couple_members WHERE user_id = $1")
            .bind(user)
            .fetch_optional(&state.pool)
            .await?;
    if let Some(couple) = couple {
        state
            .events
            .publish(super::notifications::Event::for_couple(couple, "couple"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/v1/users/{id}/avatar", params(("id" = Uuid, Path)), security(("bearer" = [])),
    responses((status = 200, content(("image/jpeg"))), (status = 401), (status = 404)))]
async fn read_avatar(
    State(state): State<AppState>,
    Identity(user): Identity,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let key: String = sqlx::query_scalar(
        "SELECT object_key FROM photos WHERE owner_id = $1 AND couple_id IS NULL AND ($1 = $2 OR EXISTS (
         SELECT 1 FROM couple_members owner JOIN couple_members viewer ON viewer.couple_id = owner.couple_id
         WHERE owner.user_id = $1 AND viewer.user_id = $2))",
    ).bind(id).bind(user).fetch_optional(&state.pool).await?.ok_or_else(ApiError::not_found)?;
    Ok((
        [(header::CONTENT_TYPE, "image/jpeg")],
        state.storage.get(&key).await?,
    )
        .into_response())
}
