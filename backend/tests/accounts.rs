use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use dateapp_api::app;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn call(
    api: &Router,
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
    let response = api
        .clone()
        .oneshot(request.body(body).expect("valid test request"))
        .await
        .expect("infallible service");
    let status = response.status();
    let body = to_bytes(response.into_body(), 8192)
        .await
        .expect("short body");
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

const PASSWORD: &str = "sample-only-passphrase";
const EMAIL: &str = "alex@example.test";

async fn register(api: &Router) -> Value {
    let (status, body) = call(
        api,
        Method::POST,
        "/v1/auth/register",
        json!({"email":" Alex@example.test ","password":PASSWORD,"display_name":"Alex"}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["email"], EMAIL);
    assert_eq!(body["display_name"], "Alex");
    assert!(body["id"].is_string());
    assert!(body.get("password").is_none());
    assert!(body.get("password_hash").is_none());
    body
}

async fn login(api: &Router) -> Value {
    let (status, body) = call(
        api,
        Method::POST,
        "/v1/auth/login",
        json!({"email":EMAIL,"password":PASSWORD}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["expires_in"], 900);
    assert_ne!(body["access_token"], body["refresh_token"]);
    body
}

#[sqlx::test]
async fn validates_registration_and_manages_only_own_profile(pool: PgPool) {
    let api = app(pool);
    assert_eq!(
        call(&api, Method::GET, "/v1/me", Value::Null, None).await,
        (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}))
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/register",
            json!({"email":EMAIL,"password":"short","display_name":"Alex"}),
            None
        )
        .await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({"error":"invalid_credentials"})
        )
    );
    let account = register(&api).await;
    let tokens = login(&api).await;
    let token = tokens["access_token"].as_str().expect("access token");
    assert_eq!(
        call(&api, Method::GET, "/v1/me", Value::Null, Some(token)).await,
        (StatusCode::OK, account.clone())
    );
    let mut renamed = account;
    renamed["display_name"] = json!("Alex Renamed");
    assert_eq!(
        call(
            &api,
            Method::PATCH,
            "/v1/me",
            json!({"display_name":" Alex Renamed "}),
            Some(token)
        )
        .await,
        (StatusCode::OK, renamed)
    );
    assert_eq!(
        call(
            &api,
            Method::DELETE,
            "/v1/me",
            json!({"password":"wrong"}),
            Some(token)
        )
        .await,
        (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}))
    );
    assert_eq!(
        call(
            &api,
            Method::DELETE,
            "/v1/me",
            json!({"password":PASSWORD}),
            Some(token)
        )
        .await,
        (StatusCode::NO_CONTENT, Value::Null)
    );
    assert_eq!(
        call(&api, Method::GET, "/v1/me", Value::Null, Some(token))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/login",
            json!({"email":EMAIL,"password":PASSWORD}),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn refresh_rotates_and_logout_revokes_access(pool: PgPool) {
    let api = app(pool);
    register(&api).await;
    let tokens = login(&api).await;
    let refresh = json!({"refresh_token":tokens["refresh_token"]});
    let rotate = || {
        call(
            &api,
            Method::POST,
            "/v1/auth/refresh",
            refresh.clone(),
            None,
        )
    };
    let (first, second) = tokio::join!(rotate(), rotate());
    let (issued, rejected) = if first.0 == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(issued.0, StatusCode::OK);
    assert_eq!(
        rejected,
        (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}))
    );
    assert_eq!(
        call(
            &api,
            Method::GET,
            "/v1/me",
            Value::Null,
            tokens["access_token"].as_str()
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &api,
            Method::GET,
            "/v1/me",
            Value::Null,
            issued.1["access_token"].as_str()
        )
        .await
        .0,
        StatusCode::OK
    );
    let body = json!({"refresh_token":issued.1["refresh_token"]});
    assert_eq!(
        call(&api, Method::POST, "/v1/auth/logout", body.clone(), None).await,
        (StatusCode::NO_CONTENT, Value::Null)
    );
    assert_eq!(
        call(
            &api,
            Method::GET,
            "/v1/me",
            Value::Null,
            issued.1["access_token"].as_str()
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&api, Method::POST, "/v1/auth/refresh", body, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn repeated_login_attempts_are_throttled_per_account(pool: PgPool) {
    let api = app(pool);
    register(&api).await;
    for _ in 0..5 {
        assert_eq!(
            call(
                &api,
                Method::POST,
                "/v1/auth/login",
                json!({"email":EMAIL,"password":"incorrect"}),
                None
            )
            .await,
            (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}))
        );
    }
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/login",
            json!({"email":" ALEX@example.test ","password":PASSWORD}),
            None
        )
        .await,
        (
            StatusCode::TOO_MANY_REQUESTS,
            json!({"error":"rate_limited"})
        )
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/login",
            json!({"email":"other@example.test","password":"incorrect"}),
            None
        )
        .await,
        (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}))
    );
}

async fn create_account(api: &Router, email: &str, name: &str) -> String {
    assert_eq!(
        call(
            api,
            Method::POST,
            "/v1/auth/register",
            json!({"email":email,"password":PASSWORD,"display_name":name}),
            None
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let (status, tokens) = call(
        api,
        Method::POST,
        "/v1/auth/login",
        json!({"email":email,"password":PASSWORD}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    tokens["access_token"]
        .as_str()
        .expect("access token")
        .to_owned()
}

async fn invite(api: &Router, token: &str) -> Value {
    let (status, body) = call(
        api,
        Method::POST,
        "/v1/couple/invitations",
        Value::Null,
        Some(token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(body["expires_at"].is_string());
    assert!(body["code"].is_string());
    json!({"code":body["code"]})
}

#[sqlx::test]
async fn pairing_is_private_one_time_and_revocable(pool: PgPool) {
    let api = app(pool);
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let c = create_account(&api, "c@example.test", "Casey").await;
    let ask =
        async |token: &str| call(&api, Method::GET, "/v1/couple", Value::Null, Some(token)).await;
    let code = invite(&api, &a).await;
    assert_eq!(
        ask(&a).await,
        (StatusCode::NOT_FOUND, json!({"error":"not_found"}))
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            code.clone(),
            Some(&a)
        )
        .await,
        (StatusCode::CONFLICT, json!({"error":"self_invitation"}))
    );
    let (status, pair) = call(
        &api,
        Method::POST,
        "/v1/couple/accept",
        code.clone(),
        Some(&b),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(pair["partner"]["display_name"], "Alex");
    assert!(pair["partner"].get("email").is_none());
    assert_eq!(
        call(&api, Method::POST, "/v1/couple/accept", code, Some(&c)).await,
        (StatusCode::NOT_FOUND, json!({"error":"not_found"}))
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/invitations",
            Value::Null,
            Some(&b)
        )
        .await,
        (StatusCode::CONFLICT, json!({"error":"already_paired"}))
    );
    assert_eq!(ask(&c).await.0, StatusCode::NOT_FOUND);
    let (status, own_pair) = call(
        &api,
        Method::PATCH,
        "/v1/couple",
        json!({"started_on":"2024-02-29"}),
        Some(&a),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(own_pair["partner"]["display_name"], "Blair");
    assert_eq!(own_pair["started_on"], "2024-02-29");
    assert!(own_pair["days_together"].as_i64().unwrap_or(-1) >= 0);
    assert_eq!(ask(&b).await.1["started_on"], "2024-02-29");
    assert_eq!(
        call(&api, Method::DELETE, "/v1/couple", Value::Null, Some(&a)).await,
        (StatusCode::NO_CONTENT, Value::Null)
    );
    assert_eq!(ask(&a).await.0, StatusCode::NOT_FOUND);
    assert_eq!(ask(&b).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn concurrent_accept_has_one_winner_and_deleting_issuer_releases_survivor(pool: PgPool) {
    let api = app(pool);
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let c = create_account(&api, "c@example.test", "Casey").await;
    let code = invite(&api, &a).await;
    let (first, second) = tokio::join!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            code.clone(),
            Some(&b)
        ),
        call(&api, Method::POST, "/v1/couple/accept", code, Some(&c)),
    );
    let (winner, rejected) = if first.0 == StatusCode::CREATED {
        (&b, second)
    } else {
        assert_eq!(second.0, StatusCode::CREATED);
        (&c, first)
    };
    assert_eq!(
        rejected,
        (StatusCode::NOT_FOUND, json!({"error":"not_found"}))
    );
    assert_eq!(
        call(
            &api,
            Method::DELETE,
            "/v1/me",
            json!({"password":PASSWORD}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&api, Method::GET, "/v1/couple", Value::Null, Some(winner))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    invite(&api, winner).await;
}
