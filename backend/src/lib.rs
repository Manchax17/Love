mod error;
mod infrastructure;
mod modules;

use axum::{
    Json, Router,
    extract::{FromRef, MatchedPath, State},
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

#[derive(Clone)]
pub struct AppState {
    pool: PgPool,
    storage: infrastructure::Storage,
}

impl AppState {
    pub fn from_env(pool: PgPool) -> Result<Self, &'static str> {
        Ok(Self {
            pool,
            storage: infrastructure::Storage::from_env()?,
        })
    }

    pub async fn maintain(self) {
        let mut timer = tokio::time::interval(std::time::Duration::from_secs(30));
        loop {
            timer.tick().await;
            if infrastructure::clean_objects(&self.pool, &self.storage)
                .await
                .is_err()
            {
                tracing::warn!("could not scan pending object deletions");
            }
        }
    }
}

impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.pool.clone()
    }
}

/// Build the HTTP interface without opening a listener.
pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route(
            "/openapi.json",
            get(|| async {
                let mut api = Api::openapi();
                api.merge(modules::auth::Doc::openapi());
                api.merge(modules::couples::Doc::openapi());
                api.merge(modules::photos::Doc::openapi());
                Json(api)
            }),
        )
        .merge(modules::auth::router())
        .merge(modules::couples::router())
        .merge(modules::photos::router())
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
        .with_state(state)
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
