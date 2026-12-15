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
    events: modules::notifications::Events,
    location_ttl_seconds: i32,
}

impl AppState {
    pub fn from_env(pool: PgPool, location_ttl_seconds: i32) -> Result<Self, &'static str> {
        if !(1..=86_400).contains(&location_ttl_seconds) {
            return Err("LOCATION_TTL_SECONDS must be between 1 and 86400");
        }
        Ok(Self {
            pool,
            location_ttl_seconds,
            events: modules::notifications::Events::new(),
            storage: infrastructure::Storage::from_env()?,
        })
    }

    pub async fn maintain(self) {
        let mut timer = tokio::time::interval(std::time::Duration::from_secs(30));
        loop {
            timer.tick().await;
            if sqlx::query("DELETE FROM locations WHERE expires_at <= now()")
                .execute(&self.pool)
                .await
                .is_err()
            {
                tracing::warn!("could not purge expired locations");
            }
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
                api.merge(modules::locations::Doc::openapi());
                api.merge(modules::notifications::Doc::openapi());
                Json(api)
            }),
        )
        .merge(modules::auth::router())
        .merge(modules::couples::router())
        .merge(modules::photos::router())
        .merge(modules::locations::router())
        .merge(modules::notifications::router())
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use sqlx::postgres::PgPoolOptions;
    use std::time::{Duration, Instant};
    use tower::ServiceExt;

    async fn call(
        router: &Router,
        method: Method,
        path: &str,
        data: Value,
        token: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let body = if data.is_null() {
            Body::empty()
        } else {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(data.to_string())
        };
        let response = router
            .clone()
            .oneshot(request.body(body).expect("valid test request"))
            .await
            .expect("infallible service");
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("bounded body");
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    fn test_state(pool: PgPool) -> AppState {
        AppState {
            pool,
            storage: infrastructure::Storage::unavailable_for_tests(),
            events: modules::notifications::Events::new(),
            location_ttl_seconds: 900,
        }
    }

    #[sqlx::test]
    async fn health_ignores_unavailable_storage_while_photo_storage_degrades(pool: PgPool) {
        let state = test_state(pool.clone());
        let router = app(state.clone());
        assert_eq!(
            call(&router, Method::GET, "/health", Value::Null, None).await,
            (StatusCode::OK, json!({"status": "ok"}))
        );
        let password = "sample-only-passphrase";
        for (email, name) in [
            ("owner@example.test", "Alex"),
            ("partner@example.test", "Blair"),
        ] {
            assert_eq!(
                call(
                    &router,
                    Method::POST,
                    "/v1/auth/register",
                    json!({"email":email,"password":password,"password_confirmation":password,"display_name":name}),
                    None
                )
                .await
                .0,
                StatusCode::NO_CONTENT
            );
        }
        let login = async |email: &str| {
            call(
                &router,
                Method::POST,
                "/v1/auth/login",
                json!({"email":email,"password":password}),
                None,
            )
            .await
            .1["access_token"]
                .as_str()
                .expect("access token")
                .to_owned()
        };
        let owner = login("owner@example.test").await;
        let partner = login("partner@example.test").await;
        let invite = call(
            &router,
            Method::POST,
            "/v1/couple/invitations",
            Value::Null,
            Some(&owner),
        )
        .await
        .1;
        assert_eq!(
            call(
                &router,
                Method::POST,
                "/v1/couple/accept",
                json!({"code": invite["code"]}),
                Some(&partner)
            )
            .await
            .0,
            StatusCode::CREATED
        );
        assert_eq!(
            call(
                &router,
                Method::PUT,
                "/v1/location/preference",
                json!({"enabled":true}),
                Some(&owner)
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            call(
                &router,
                Method::PUT,
                "/v1/location",
                json!({"latitude":0.0,"longitude":0.0}),
                Some(&owner)
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
        let fixture = include_bytes!("../tests/fixtures/synthetic-gps.jpg");
        let request = Request::builder()
            .method(Method::POST)
            .uri("/v1/photos")
            .header(header::AUTHORIZATION, format!("Bearer {owner}"))
            .header(header::CONTENT_TYPE, "image/jpeg")
            .body(Body::from(fixture.to_vec()))
            .expect("image request");
        let response = router
            .clone()
            .oneshot(request)
            .await
            .expect("infallible service");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = to_bytes(response.into_body(), 4096)
            .await
            .expect("bounded error");
        assert_eq!(
            serde_json::from_slice::<Value>(&body).expect("error JSON"),
            json!({"error":"storage_unavailable"})
        );

        // The staged cleanup row remains available for a later pass, and a failed
        // object-store deletion retains it instead of acknowledging a false cleanup.
        let staged: i64 = sqlx::query_scalar("SELECT count(*) FROM object_cleanup")
            .fetch_one(&pool)
            .await
            .expect("staged cleanup entry");
        assert_eq!(staged, 1);
        sqlx::query("UPDATE object_cleanup SET eligible_at = now() - interval '1 second'")
            .execute(&pool)
            .await
            .expect("make staged entry eligible");
        infrastructure::clean_objects(&pool, &state.storage)
            .await
            .expect("cleanup batch reports scan success");
        let retained: i64 = sqlx::query_scalar("SELECT count(*) FROM object_cleanup")
            .fetch_one(&pool)
            .await
            .expect("retained cleanup entry");
        assert_eq!(retained, 1);
        // PostgreSQL-backed health remains ready after the storage failure.
        assert_eq!(
            call(&router, Method::GET, "/health", Value::Null, None).await,
            (StatusCode::OK, json!({"status": "ok"}))
        );
    }

    #[sqlx::test]
    async fn health_times_out_when_database_pool_is_exhausted(pool: PgPool) {
        let options = (*pool.connect_options()).clone();
        let small = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .expect("bounded test pool");
        let held = small.acquire().await.expect("hold the only connection");
        let router = app(test_state(small.clone()));
        let started = Instant::now();
        let (status, body) = call(&router, Method::GET, "/health", Value::Null, None).await;
        let elapsed = started.elapsed();
        assert_eq!(
            (status, body),
            (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error":"unavailable"})
            )
        );
        assert!(
            elapsed >= Duration::from_millis(1800) && elapsed < Duration::from_secs(5),
            "health must bound the dependency wait (observed {elapsed:?})"
        );
        drop(held);
        assert_eq!(
            call(&router, Method::GET, "/health", Value::Null, None).await,
            (StatusCode::OK, json!({"status": "ok"}))
        );
        small.close().await;
    }
}
