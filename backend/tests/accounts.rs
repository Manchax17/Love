use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use dateapp_api::{AppState, app};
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
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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

async fn image_call(
    api: &Router,
    method: Method,
    path: &str,
    token: &str,
    data: &'static [u8],
) -> (StatusCode, Option<String>, axum::body::Bytes) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "image/jpeg")
        .body(Body::from(data))
        .expect("valid image request");
    let response = api
        .clone()
        .oneshot(request)
        .await
        .expect("infallible service");
    let status = response.status();
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    (
        status,
        kind,
        to_bytes(response.into_body(), 8192)
            .await
            .expect("small fixture response"),
    )
}

#[sqlx::test]
async fn photos_use_private_storage_and_remove_gps_metadata(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let c = create_account(&api, "c@example.test", "Casey").await;
    let d = create_account(&api, "d@example.test", "Drew").await;
    for (owner, partner) in [(&a, &b), (&c, &d)] {
        assert_eq!(
            call(
                &api,
                Method::POST,
                "/v1/couple/accept",
                invite(&api, owner).await,
                Some(partner)
            )
            .await
            .0,
            StatusCode::CREATED
        );
    }
    let bytes = include_bytes!("fixtures/synthetic-gps.jpg");
    assert!(bytes.windows(6).any(|w| w == b"Exif\0\0"));
    let (status, _, body) = image_call(&api, Method::POST, "/v1/photos", &a, b"not an image").await;
    assert_eq!(
        (
            status,
            serde_json::from_slice::<Value>(&body).expect("error JSON")
        ),
        (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({"error":"unsupported_image"})
        )
    );
    let (status, _, body) = image_call(&api, Method::POST, "/v1/photos", &a, bytes).await;
    assert_eq!(status, StatusCode::CREATED);
    let photo: Value = serde_json::from_slice(&body).expect("photo metadata");
    let id = photo["id"].as_str().expect("photo id");
    let path = format!("/v1/photos/{id}");
    let (status, kind, image) = image_call(&api, Method::GET, &path, &b, b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kind.as_deref(), Some("image/jpeg"));
    assert!(image.starts_with(&[0xff, 0xd8]));
    assert!(!image.windows(6).any(|w| w == b"Exif\0\0"));
    assert_eq!(
        call(&api, Method::GET, "/v1/photos", Value::Null, Some(&b))
            .await
            .1["items"][0]["id"],
        id
    );
    assert_eq!(
        call(&api, Method::GET, "/v1/photos", Value::Null, Some(&c))
            .await
            .1,
        json!({"items":[], "next_before":null})
    );
    assert_eq!(
        call(&api, Method::GET, &path, Value::Null, Some(&c)).await,
        (StatusCode::NOT_FOUND, json!({"error":"not_found"}))
    );
    assert_eq!(
        call(&api, Method::DELETE, &path, Value::Null, Some(&b))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        image_call(&api, Method::GET, &path, &b, b"").await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&api, Method::DELETE, &path, Value::Null, Some(&a))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&api, Method::GET, &path, Value::Null, Some(&b))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn location_requires_consent_and_never_crosses_couples(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let c = create_account(&api, "c@example.test", "Casey").await;
    let d = create_account(&api, "d@example.test", "Drew").await;
    for (owner, partner) in [(&a, &b), (&c, &d)] {
        assert_eq!(
            call(
                &api,
                Method::POST,
                "/v1/couple/accept",
                invite(&api, owner).await,
                Some(partner)
            )
            .await
            .0,
            StatusCode::CREATED
        );
    }
    let put = async |token: &str, point| {
        call(&api, Method::PUT, "/v1/location", point, Some(token)).await
    };
    let consent = async |token: &str, enabled| {
        call(
            &api,
            Method::PUT,
            "/v1/location/preference",
            json!({"enabled":enabled}),
            Some(token),
        )
        .await
    };
    let read =
        async |token: &str| call(&api, Method::GET, "/v1/location", Value::Null, Some(token)).await;
    let point = json!({"latitude":0.0,"longitude":0.0});
    assert_eq!(
        put(&a, point.clone()).await,
        (StatusCode::CONFLICT, json!({"error":"location_disabled"}))
    );
    assert_eq!(consent(&a, true).await.0, StatusCode::NO_CONTENT);
    assert_eq!(
        put(&a, json!({"latitude":120,"longitude":0})).await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({"error":"invalid_coordinates"})
        )
    );
    assert_eq!(put(&a, point.clone()).await.0, StatusCode::NO_CONTENT);
    assert_eq!(
        read(&c).await,
        (
            StatusCode::OK,
            json!({"enabled":false,"partner_enabled":false,"own":null,"partner":null,"distance_m":null})
        )
    );
    let (status, shared) = read(&b).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shared["partner"]["latitude"], 0.0);
    assert_eq!(shared["partner"]["longitude"], 0.0);
    assert!(shared["partner"]["expires_at"].is_string());
    assert_eq!(consent(&b, true).await.0, StatusCode::NO_CONTENT);
    assert_eq!(
        put(&b, json!({"latitude":0.0,"longitude":1.0})).await.0,
        StatusCode::NO_CONTENT
    );
    let distance = read(&a).await.1["distance_m"]
        .as_f64()
        .expect("two fresh points");
    assert!((111_100.0..111_300.0).contains(&distance));
    assert_eq!(consent(&a, false).await.0, StatusCode::NO_CONTENT);
    assert_eq!(read(&b).await.1["partner"], Value::Null);
    assert_eq!(put(&a, point).await.0, StatusCode::CONFLICT);
    assert_eq!(consent(&a, true).await.0, StatusCode::NO_CONTENT);
    assert_eq!(read(&b).await.1["partner"], Value::Null);
    assert_eq!(
        call(&api, Method::DELETE, "/v1/couple", Value::Null, Some(&b))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(read(&a).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn location_expiry_removes_the_point_from_public_reads(pool: PgPool) {
    let api = app(AppState::from_env(pool, 2).expect("test S3 configuration"));
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            invite(&api, &a).await,
            Some(&b)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(
            &api,
            Method::PUT,
            "/v1/location/preference",
            json!({"enabled":true}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &api,
            Method::PUT,
            "/v1/location",
            json!({"latitude":1,"longitude":2}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let read = || call(&api, Method::GET, "/v1/location", Value::Null, Some(&b));
    assert_eq!(read().await.1["partner"]["longitude"], 2.0);
    tokio::time::sleep(std::time::Duration::from_millis(2200)).await;
    let (status, value) = read().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["partner"], Value::Null);
    assert_eq!(value["partner_enabled"], true);
}

#[sqlx::test]
async fn websocket_carries_only_authorized_invalidations(pool: PgPool) {
    use futures_util::StreamExt;
    use std::time::Duration;
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{Message, client::IntoClientRequest},
    };
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let outsider = create_account(&api, "c@example.test", "Casey").await;
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            invite(&api, &a).await,
            Some(&b)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(
            &api,
            Method::PUT,
            "/v1/location/preference",
            json!({"enabled":true}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback");
    let url = format!("ws://{}/v1/events", listener.local_addr().expect("bound"));
    let router = api.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, router)
            .await
            .expect("websocket server");
    });
    assert!(connect_async(&url).await.is_err());
    let connect = async |token: &str| {
        let mut request = url.as_str().into_client_request().expect("valid URL");
        request.headers_mut().insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().expect("header"),
        );
        let mut socket = connect_async(request)
            .await
            .expect("authorized WebSocket")
            .0;
        let hello = tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .expect("initial event")
            .expect("message")
            .expect("valid message");
        assert_eq!(
            hello.into_text().expect("text"),
            r#"{"type":"invalidate","resource":"all"}"#
        );
        socket
    };
    let mut partner = connect(&b).await;
    let mut other = connect(&outsider).await;
    assert_eq!(
        call(
            &api,
            Method::PUT,
            "/v1/location",
            json!({"latitude":1,"longitude":2}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let event = tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(frame) = partner.next().await {
            if let Message::Text(text) = frame.expect("valid frame") {
                return text;
            }
        }
        panic!("socket ended without invalidation");
    })
    .await
    .expect("partner invalidation");
    assert_eq!(event, r#"{"type":"invalidate","resource":"location"}"#);
    assert!(
        tokio::time::timeout(Duration::from_millis(400), async {
            while let Some(frame) = other.next().await {
                if let Message::Text(_) = frame.expect("valid frame") {
                    return;
                }
            }
            panic!("outsider socket closed");
        })
        .await
        .is_err()
    );
    server.abort();
}
