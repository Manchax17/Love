mod error;
mod modules;

use axum::{
    Json, Router,
    extract::{MatchedPath, State},
    http::{HeaderValue, Request, StatusCode, header},
    routing::get,
};
use error::{ApiError, ErrorBody};
use serde::Serialize;
use sqlx::PgPool;
use tower_http::{set_header::SetResponseHeaderLayer, trace::TraceLayer};
use utoipa::{OpenApi, ToSchema};

#[derive(Serialize, ToSchema)]
struct Health {
    status: &'static str,
}

#[derive(OpenApi)]
#[openapi(paths(health), components(schemas(Health, ErrorBody)))]
struct Api;

/// Build the public HTTP interface with a shared database pool.
pub fn app(pool: PgPool) -> Router {
    Router::new()
        .route("/health", get(health))
        .route(
            "/openapi.json",
            get(|| async {
                let mut api = Api::openapi();
                api.merge(modules::auth::Doc::openapi());
                api.merge(modules::couples::Doc::openapi());
                Json(api)
            }),
        )
        .merge(modules::auth::router())
        .merge(modules::couples::router())
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(
            TraceLayer::new_for_http().make_span_with(|request: &Request<_>| {
                let route = request
                    .extensions()
                    .get::<MatchedPath>()
                    .map_or("unmatched", MatchedPath::as_str);
                tracing::info_span!("http_request", method = %request.method(), route)
            }),
        )
        .with_state(pool)
}

#[utoipa::path(
    get,
    path = "/health",
    responses(
        (status = 200, description = "Database is reachable", body = Health),
        (status = 503, description = "Database is unavailable", body = ErrorBody)
    )
)]
async fn health(State(pool): State<PgPool>) -> Result<Json<Health>, ApiError> {
    if !matches!(
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            sqlx::query("SELECT 1").execute(&pool),
        )
        .await,
        Ok(Ok(_))
    ) {
        return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "unavailable"));
    }
    Ok(Json(Health { status: "ok" }))
}
