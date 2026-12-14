use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use dateapp_api::{AppState, app};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn get(router: Router, path: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("valid request");
    let response = router.oneshot(request).await.expect("infallible router");
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("bounded response");
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[sqlx::test]
async fn health_probes_the_database(pool: PgPool) {
    assert_eq!(
        get(
            app(AppState::from_env(pool.clone(), 900).expect("test S3 configuration")),
            "/health"
        )
        .await,
        (StatusCode::OK, json!({"status": "ok"}))
    );
    pool.close().await;
    assert_eq!(
        get(
            app(AppState::from_env(pool, 900).expect("test S3 configuration")),
            "/health"
        )
        .await,
        (
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "unavailable"})
        )
    );
}

#[sqlx::test]
async fn openapi_documents_the_health_contract(pool: PgPool) {
    let (status, body) = get(
        app(AppState::from_env(pool, 900).expect("test S3 configuration")),
        "/openapi.json",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let responses = &body["paths"]["/health"]["get"]["responses"];
    assert!(responses.get("200").is_some());
    assert!(responses.get("503").is_some());
}
