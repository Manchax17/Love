use chrono::{NaiveDate, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{Couple, Partner};
use crate::error::ApiError;

pub(super) async fn current(pool: &PgPool, user: Uuid) -> Result<Couple, ApiError> {
    let (id, started_on, partner, display_name) = sqlx::query_as::<_, (Uuid, Option<NaiveDate>, Uuid, String)>(
        "SELECT c.id, c.started_on, u.id, u.display_name FROM couple_members mine
         JOIN couples c ON c.id = mine.couple_id AND c.ended_at IS NULL
         JOIN couple_members counterpart ON counterpart.couple_id = c.id AND counterpart.user_id != mine.user_id
         JOIN users u ON u.id = counterpart.user_id WHERE mine.user_id = $1",
    )
    .bind(user)
    .fetch_optional(pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    Ok(Couple {
        id,
        started_on,
        days_together: started_on.map(|day| (Utc::now().date_naive() - day).num_days()),
        partner: Partner {
            id: partner,
            display_name,
        },
    })
}

pub async fn lock_user(conn: &mut PgConnection, user: Uuid) -> Result<(), ApiError> {
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user)
        .fetch_optional(conn)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    Ok(())
}

pub async fn end_for(conn: &mut PgConnection, user: Uuid) -> Result<Vec<Uuid>, ApiError> {
    let couple: Option<Uuid> = sqlx::query_scalar(
        "UPDATE couples SET ended_at = now(), updated_at = now() WHERE ended_at IS NULL
         AND id = (SELECT couple_id FROM couple_members WHERE user_id = $1) RETURNING id",
    )
    .bind(user)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(couple) = couple {
        return Ok(sqlx::query_scalar(
            "DELETE FROM couple_members WHERE couple_id = $1 RETURNING user_id",
        )
        .bind(couple)
        .fetch_all(conn)
        .await?);
    }
    Ok(Vec::new())
}

pub async fn ensure_unpaired(conn: &mut PgConnection, users: &[Uuid]) -> Result<(), ApiError> {
    let has_pair: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM couple_members WHERE user_id = ANY($1))")
            .bind(users)
            .fetch_one(conn)
            .await?;
    if has_pair {
        return Err(ApiError(axum::http::StatusCode::CONFLICT, "already_paired"));
    }
    Ok(())
}
