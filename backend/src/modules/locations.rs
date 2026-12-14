use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::{auth::Identity, notifications::Event};
use crate::{AppState, error::ApiError};

#[derive(Deserialize, ToSchema)]
struct Preference {
    enabled: bool,
}

#[derive(Deserialize, ToSchema)]
struct Coordinates {
    latitude: f64,
    longitude: f64,
}

#[derive(Serialize, ToSchema)]
struct Point {
    latitude: f64,
    longitude: f64,
    updated_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
struct Sharing {
    enabled: bool,
    partner_enabled: bool,
    own: Option<Point>,
    partner: Option<Point>,
    distance_m: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct MemberLocation {
    user_id: Uuid,
    enabled: bool,
    latitude: Option<f64>,
    longitude: Option<f64>,
    updated_at: Option<DateTime<Utc>>,
    expires_at: Option<DateTime<Utc>>,
}

impl MemberLocation {
    fn point(&self) -> Option<Point> {
        Some(Point {
            latitude: self.latitude?,
            longitude: self.longitude?,
            updated_at: self.updated_at?,
            expires_at: self.expires_at?,
        })
    }
}

fn distance(a: &Point, b: &Point) -> f64 {
    let lat_a = a.latitude.to_radians();
    let lat_b = b.latitude.to_radians();
    let delta_lat = lat_b - lat_a;
    let delta_lon = (b.longitude - a.longitude).to_radians();
    let h = (delta_lat / 2.0).sin().powi(2)
        + lat_a.cos() * lat_b.cos() * (delta_lon / 2.0).sin().powi(2);
    2.0 * 6_371_008.8 * h.clamp(0.0, 1.0).sqrt().asin()
}

#[derive(OpenApi)]
#[openapi(
    paths(read, preference, update),
    components(schemas(Preference, Coordinates, Point, Sharing))
)]
pub(crate) struct Doc;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/v1/location", get(read).put(update))
        .route("/v1/location/preference", axum::routing::put(preference))
        .layer(DefaultBodyLimit::max(4096))
}

#[utoipa::path(get, path = "/v1/location", security(("bearer" = [])), responses((status = 200, body = Sharing), (status = 401), (status = 404)))]
async fn read(
    State(pool): State<PgPool>,
    Identity(user): Identity,
) -> Result<Json<Sharing>, ApiError> {
    let mut rows = sqlx::query_as::<_, MemberLocation>(
        "SELECT member.user_id, COALESCE(p.enabled, false) AS enabled, l.latitude, l.longitude, l.updated_at, l.expires_at
         FROM couple_members mine JOIN couple_members member ON member.couple_id = mine.couple_id
         LEFT JOIN location_preferences p ON p.user_id = member.user_id
         LEFT JOIN locations l ON l.user_id = member.user_id AND p.enabled AND l.expires_at > statement_timestamp()
         WHERE mine.user_id = $1",
    ).bind(user).fetch_all(&pool).await?;
    if rows.len() != 2 {
        return Err(ApiError::not_found());
    }
    if rows[0].user_id != user {
        rows.swap(0, 1);
    }
    let own = rows[0].point();
    let partner = rows[1].point();
    let distance_m = own
        .as_ref()
        .zip(partner.as_ref())
        .map(|(a, b)| distance(a, b));
    Ok(Json(Sharing {
        enabled: rows[0].enabled,
        partner_enabled: rows[1].enabled,
        own,
        partner,
        distance_m,
    }))
}

async fn membership(conn: &mut PgConnection, user: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT couple_id FROM couple_members WHERE user_id = $1 FOR SHARE")
        .bind(user)
        .fetch_optional(conn)
        .await?
        .ok_or_else(ApiError::not_found)
}

#[utoipa::path(put, path = "/v1/location/preference", request_body = Preference, security(("bearer" = [])), responses((status = 204), (status = 401), (status = 404)))]
async fn preference(
    State(state): State<AppState>,
    Identity(user): Identity,
    Json(input): Json<Preference>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.pool.begin().await?;
    let couple = membership(&mut tx, user).await?;
    sqlx::query(
        "INSERT INTO location_preferences (user_id, enabled) VALUES ($1, $2)
        ON CONFLICT (user_id) DO UPDATE SET enabled = excluded.enabled, updated_at = now()",
    )
    .bind(user)
    .bind(input.enabled)
    .execute(&mut *tx)
    .await?;
    if !input.enabled {
        sqlx::query("DELETE FROM locations WHERE user_id = $1")
            .bind(user)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    state.events.publish(Event::for_couple(couple, "location"));
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put, path = "/v1/location", request_body = Coordinates, security(("bearer" = [])), responses((status = 204), (status = 401), (status = 404), (status = 409), (status = 422)))]
async fn update(
    State(state): State<AppState>,
    Identity(user): Identity,
    Json(point): Json<Coordinates>,
) -> Result<StatusCode, ApiError> {
    if !(-90.0..=90.0).contains(&point.latitude) || !(-180.0..=180.0).contains(&point.longitude) {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_coordinates",
        ));
    }
    let mut tx = state.pool.begin().await?;
    let couple = membership(&mut tx, user).await?;
    let enabled: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM location_preferences WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?;
    if enabled != Some(true) {
        return Err(ApiError(StatusCode::CONFLICT, "location_disabled"));
    }
    sqlx::query("INSERT INTO locations (user_id, latitude, longitude, updated_at, expires_at)
          VALUES ($1, $2, $3, statement_timestamp(), statement_timestamp() + make_interval(secs => $4::double precision))
          ON CONFLICT (user_id) DO UPDATE SET latitude = excluded.latitude, longitude = excluded.longitude,
             updated_at = excluded.updated_at, expires_at = excluded.expires_at")
        .bind(user).bind(point.latitude).bind(point.longitude).bind(f64::from(state.location_ttl_seconds)).execute(&mut *tx).await?;
    tx.commit().await?;
    state.events.publish(Event::for_couple(couple, "location"));
    Ok(StatusCode::NO_CONTENT)
}
