use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use dateapp_api::{AppState, app};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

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
    if status == StatusCode::NO_CONTENT {
        assert!(body.is_empty());
    }
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

const PASSWORD: &str = "sample-only-passphrase";
const EMAIL: &str = "alex@example.test";

async fn register(api: &Router) {
    assert_eq!(call(api, Method::POST, "/v1/auth/register",
        json!({"email":" Alex@example.test ","password":PASSWORD,"password_confirmation":PASSWORD,"display_name":"Alex"}), None).await,
        (StatusCode::NO_CONTENT, Value::Null));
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
            json!({"email":EMAIL,"password":"short","password_confirmation":"short","display_name":"Alex"}),
            None
        )
        .await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({"error":"password_too_short"})
        )
    );
    register(&api).await;
    let tokens = login(&api).await;
    let token = tokens["access_token"].as_str().expect("access token");
    let (status, account) = call(&api, Method::GET, "/v1/me", Value::Null, Some(token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(account["email"], EMAIL);
    assert_eq!(account["display_name"], "Alex");
    assert!(account["id"].is_string());
    assert!(account.get("password").is_none() && account.get("password_hash").is_none());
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
async fn registration_password_policy_matches_shared_vectors(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../fixtures/registration_passwords.json"))
            .expect("policy cases");
    for (index, case) in cases.iter().enumerate() {
        let password = case["unit"]
            .as_str()
            .expect("password unit")
            .repeat(case["repeat"].as_u64().expect("repeat count") as usize);
        let email = format!("policy-{index}@example.test");
        let result = call(&api, Method::POST, "/v1/auth/register", json!({
            "email":email,"display_name":"Policy test","password":password,"password_confirmation":password
        }), None).await;
        let login = call(
            &api,
            Method::POST,
            "/v1/auth/login",
            json!({"email":email,"password":password}),
            None,
        )
        .await;
        let error = case["length_error"]
            .as_str()
            .or_else(|| case["server_error"].as_str());
        if let Some(expected) = error {
            assert_eq!(
                result,
                (StatusCode::UNPROCESSABLE_ENTITY, json!({"error":expected})),
                "{}",
                case["case"]
            );
            assert_eq!(
                login,
                (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}))
            );
        } else {
            assert_eq!(
                result,
                (StatusCode::NO_CONTENT, Value::Null),
                "{}",
                case["case"]
            );
            assert_eq!(login.0, StatusCode::OK);
            assert_eq!(
                call(
                    &api,
                    Method::DELETE,
                    "/v1/me",
                    json!({"password":password}),
                    login.1["access_token"].as_str()
                )
                .await,
                (StatusCode::NO_CONTENT, Value::Null)
            );
        }
    }
}

#[sqlx::test]
async fn registration_fields_are_actionable_and_repeat_submission_is_neutral(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let submit = async |payload| call(&api, Method::POST, "/v1/auth/register", payload, None).await;
    let payload = json!({"email":EMAIL,"display_name":"Alex","password":PASSWORD,"password_confirmation":PASSWORD});
    for (field, invalid, code) in [
        ("display_name", " ", "invalid_display_name"),
        ("email", "alex@", "invalid_email"),
        (
            "password_confirmation",
            "different-passphrase",
            "password_confirmation_mismatch",
        ),
    ] {
        let mut attempt = payload.clone();
        attempt[field] = json!(invalid);
        assert_eq!(
            submit(attempt).await,
            (StatusCode::UNPROCESSABLE_ENTITY, json!({"error":code}))
        );
    }
    let mut missing = payload.clone();
    missing
        .as_object_mut()
        .expect("payload")
        .remove("password_confirmation");
    assert_eq!(
        submit(missing).await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({"error":"password_confirmation_mismatch"})
        )
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/login",
            json!({"email":EMAIL,"password":PASSWORD}),
            None
        )
        .await,
        (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}))
    );
    let first = submit(payload.clone()).await;
    let mut duplicate = payload;
    duplicate["display_name"] = json!("Replacement");
    duplicate["password"] = json!("different-passphrase");
    duplicate["password_confirmation"] = duplicate["password"].clone();
    assert_eq!(first, (StatusCode::NO_CONTENT, Value::Null));
    assert_eq!(submit(duplicate).await, first);
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/login",
            json!({"email":EMAIL,"password":"different-passphrase"}),
            None
        )
        .await,
        (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}))
    );
    let original = login(&api).await;
    assert_eq!(
        call(
            &api,
            Method::GET,
            "/v1/me",
            Value::Null,
            original["access_token"].as_str()
        )
        .await
        .1["display_name"],
        "Alex"
    );
}

#[sqlx::test]
async fn legacy_short_password_can_still_authenticate(pool: PgPool) {
    use argon2::{Argon2, password_hash::PasswordHasher};
    let old = "legacy-demo12";
    let hash = Argon2::default()
        .hash_password(old.as_bytes())
        .expect("legacy test hash")
        .to_string();
    sqlx::query("INSERT INTO users (email, display_name, password_hash) VALUES ($1, 'Legacy', $2)")
        .bind(EMAIL)
        .bind(hash)
        .execute(&pool)
        .await
        .expect("seed prior account");
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let result = call(
        &api,
        Method::POST,
        "/v1/auth/login",
        json!({"email":EMAIL,"password":old}),
        None,
    )
    .await;
    assert_eq!(result.0, StatusCode::OK);
    assert!(result.1["access_token"].is_string());
}

#[sqlx::test]
async fn refresh_rotates_and_logout_revokes_access(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    register(&api).await;
    let tokens = login(&api).await;
    let other_session = login(&api).await;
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
    let logout = |body| call(&api, Method::POST, "/v1/auth/logout", body, None);
    let acknowledged = (StatusCode::NO_CONTENT, Value::Null);
    assert_eq!(logout(refresh).await, acknowledged);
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
        StatusCode::OK,
        "acknowledging a rotated-away refresh does not revoke its replacement"
    );

    let body = json!({"refresh_token":issued.1["refresh_token"]});
    assert_eq!(logout(body.clone()).await, acknowledged);
    assert_eq!(logout(body.clone()).await, acknowledged);
    let unauthorized = (StatusCode::UNAUTHORIZED, json!({"error":"unauthorized"}));
    assert_eq!(
        call(
            &api,
            Method::GET,
            "/v1/me",
            Value::Null,
            issued.1["access_token"].as_str()
        )
        .await,
        unauthorized
    );
    assert_eq!(
        call(&api, Method::POST, "/v1/auth/refresh", body, None).await,
        unauthorized
    );

    let (status, profile) = call(
        &api,
        Method::GET,
        "/v1/me",
        Value::Null,
        other_session["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(profile["email"], EMAIL);
    let (status, renewed) = call(
        &api,
        Method::POST,
        "/v1/auth/refresh",
        json!({"refresh_token":other_session["refresh_token"]}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(renewed["access_token"].is_string());
    assert!(renewed["refresh_token"].is_string());
    assert_ne!(renewed["refresh_token"], other_session["refresh_token"]);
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
            json!({"email":email,"password":PASSWORD,"password_confirmation":PASSWORD,"display_name":name}),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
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
async fn photo_delete_succeeds_when_cleanup_acknowledgement_fails(pool: PgPool) {
    let state = AppState::from_env(pool.clone(), 900).expect("test S3 configuration");
    let api = app(state.clone());
    let owner = create_account(&api, "owner@example.test", "Alex").await;
    let partner = create_account(&api, "partner@example.test", "Blair").await;
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            invite(&api, &owner).await,
            Some(&partner)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let (status, _, body) = image_call(
        &api,
        Method::POST,
        "/v1/photos",
        &owner,
        include_bytes!("fixtures/synthetic-gps.jpg"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let photo: Value = serde_json::from_slice(&body).expect("photo metadata");
    let id = photo["id"].as_str().expect("photo id");
    let path = format!("/v1/photos/{id}");
    assert_eq!(
        image_call(&api, Method::GET, &path, &partner, b"").await.0,
        StatusCode::OK
    );

    // Install the fault after upload: only acknowledgement of the isolated cleanup entry fails.
    // The sequence records attempts even when the DELETE statement rolls back.
    sqlx::raw_sql(
        "CREATE SEQUENCE test_cleanup_ack_attempts;
         CREATE FUNCTION test_fail_cleanup_ack() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM nextval('test_cleanup_ack_attempts');
             RAISE EXCEPTION 'synthetic cleanup acknowledgement failure';
         END;
         $$;
         CREATE TRIGGER test_fail_cleanup_ack BEFORE DELETE ON object_cleanup
         FOR EACH ROW EXECUTE FUNCTION test_fail_cleanup_ack();",
    )
    .execute(&pool)
    .await
    .expect("install isolated acknowledgement fault");

    let (status, _, body) = image_call(&api, Method::DELETE, &path, &owner, b"").await;
    let not_found = (
        StatusCode::NOT_FOUND,
        br#"{"error":"not_found"}"#.as_slice(),
    );
    for token in [&owner, &partner] {
        assert_eq!(
            call(&api, Method::GET, "/v1/photos", Value::Null, Some(token)).await,
            (StatusCode::OK, json!({"items":[], "next_before":null}))
        );
        let (status, _, body) = image_call(&api, Method::GET, &path, token, b"").await;
        assert_eq!((status, body.as_ref()), not_found);
    }
    let (retry_status, _, retry_body) = image_call(&api, Method::DELETE, &path, &owner, b"").await;
    assert_eq!((retry_status, retry_body.as_ref()), not_found);
    let attempts: (i64, bool) =
        sqlx::query_as("SELECT last_value, is_called FROM test_cleanup_ack_attempts")
            .fetch_one(&pool)
            .await
            .expect("acknowledgement attempts");
    assert_eq!(attempts, (1, true));
    let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM object_cleanup")
        .fetch_one(&pool)
        .await
        .expect("retained cleanup entry");
    assert_eq!(queued, 1);

    // Observe the real maintenance retry through a notification delivered on commit.
    sqlx::raw_sql(
        "DROP TRIGGER test_fail_cleanup_ack ON object_cleanup;
         CREATE FUNCTION test_notify_cleanup_ack() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM pg_notify('test_cleanup_ack', '');
             RETURN OLD;
         END;
         $$;
         CREATE TRIGGER test_notify_cleanup_ack AFTER DELETE ON object_cleanup
         FOR EACH ROW EXECUTE FUNCTION test_notify_cleanup_ack();",
    )
    .execute(&pool)
    .await
    .expect("allow acknowledgement and observe commit");
    let mut listener = sqlx::postgres::PgListener::connect_with(&pool)
        .await
        .expect("connect test listener");
    listener
        .listen("test_cleanup_ack")
        .await
        .expect("listen for acknowledgement");
    let maintenance = tokio::spawn(state.maintain());
    let acknowledgement =
        tokio::time::timeout(std::time::Duration::from_secs(5), listener.recv()).await;
    maintenance.abort();
    let _ = maintenance.await;
    acknowledgement
        .expect("maintenance acknowledged retained entry")
        .expect("receive acknowledgement");
    let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM object_cleanup")
        .fetch_one(&pool)
        .await
        .expect("cleanup queue after maintenance retry");
    assert_eq!(queued, 0);

    assert_eq!(
        (status, body.as_ref()),
        (StatusCode::NO_CONTENT, b"".as_slice())
    );
}

#[sqlx::test]
async fn photo_delete_and_shared_cleanup_batch_survive_acknowledgement_failure(pool: PgPool) {
    let state = AppState::from_env(pool.clone(), 900).expect("test S3 configuration");
    let api = app(state.clone());
    let owner = create_account(&api, "owner@example.test", "Alex").await;
    let partner = create_account(&api, "partner@example.test", "Blair").await;
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            invite(&api, &owner).await,
            Some(&partner)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let (status, _, body) = image_call(
        &api,
        Method::POST,
        "/v1/photos",
        &owner,
        include_bytes!("fixtures/synthetic-gps.jpg"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = serde_json::from_slice::<Value>(&body).expect("photo metadata")["id"]
        .as_str()
        .expect("photo id")
        .to_owned();
    let object_key: String =
        sqlx::query_scalar("SELECT object_key FROM photos WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .expect("stored object key");

    sqlx::raw_sql(
        "CREATE FUNCTION test_reject_photo_ack() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'synthetic photo acknowledgement failure';
         END;
         $$;
         CREATE TRIGGER test_reject_photo_ack BEFORE DELETE ON object_cleanup
         FOR EACH ROW WHEN (OLD.object_key LIKE 'photos/%')
         EXECUTE FUNCTION test_reject_photo_ack();",
    )
    .execute(&pool)
    .await
    .expect("reject only the photo acknowledgement");

    let (status, _, _) = image_call(
        &api,
        Method::DELETE,
        &format!("/v1/photos/{id}"),
        &owner,
        b"",
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    sqlx::query("UPDATE object_cleanup SET eligible_at = now() - interval '2 minutes'")
        .execute(&pool)
        .await
        .expect("place the failed photo acknowledgement first in the batch");
    let later = format!("test-cleanup-later/{}", Uuid::new_v4());
    sqlx::query(
        "INSERT INTO object_cleanup (object_key, eligible_at)
         VALUES ($1, now() - interval '1 minute')",
    )
    .bind(&later)
    .execute(&pool)
    .await
    .expect("seed a second eligible entry after the failing one");
    sqlx::raw_sql(
        "CREATE FUNCTION test_notify_cleanup() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM pg_notify('test_cleanup_ack', OLD.object_key);
             RETURN OLD;
         END;
         $$;
         CREATE TRIGGER test_notify_cleanup AFTER DELETE ON object_cleanup
         FOR EACH ROW EXECUTE FUNCTION test_notify_cleanup();",
    )
    .execute(&pool)
    .await
    .expect("notify committed acknowledgements");
    let mut listener = sqlx::postgres::PgListener::connect_with(&pool)
        .await
        .expect("connect test listener");
    listener
        .listen("test_cleanup_ack")
        .await
        .expect("listen for acknowledgements");

    // The failing older entry must not stop the later entry in the same maintenance pass.
    let maintenance = tokio::spawn(state.clone().maintain());
    let first_ack = tokio::time::timeout(std::time::Duration::from_secs(5), listener.recv()).await;
    maintenance.abort();
    let _ = maintenance.await;
    let first_ack = first_ack
        .expect("maintenance processed the later entry")
        .expect("receive acknowledgement");
    assert_eq!(first_ack.payload(), later);
    let queued: Vec<String> =
        sqlx::query_scalar("SELECT object_key FROM object_cleanup ORDER BY eligible_at")
            .fetch_all(&pool)
            .await
            .expect("read retained queue");
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0], object_key);

    // Once the fault is gone, a later pass confirms the already deleted object.
    sqlx::query("DROP TRIGGER test_reject_photo_ack ON object_cleanup")
        .execute(&pool)
        .await
        .expect("remove acknowledgement fault");
    let maintenance = tokio::spawn(state.maintain());
    let final_ack = tokio::time::timeout(std::time::Duration::from_secs(5), listener.recv()).await;
    maintenance.abort();
    let _ = maintenance.await;
    let final_ack = final_ack
        .expect("maintenance confirmed the retained entry")
        .expect("receive final acknowledgement");
    assert_eq!(final_ack.payload(), object_key);
    let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM object_cleanup")
        .fetch_one(&pool)
        .await
        .expect("read queue after retry");
    assert_eq!(remaining, 0);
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
async fn concurrent_location_opt_out_and_update_converge_without_points(pool: PgPool) {
    let api = app(AppState::from_env(pool.clone(), 900).expect("test S3 configuration"));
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
    let opt_out = call(
        &api,
        Method::PUT,
        "/v1/location/preference",
        json!({"enabled":false}),
        Some(&a),
    );
    let update = call(
        &api,
        Method::PUT,
        "/v1/location",
        json!({"latitude":3,"longitude":4}),
        Some(&a),
    );
    let (opt_out, update) = tokio::join!(opt_out, update);
    assert_eq!(opt_out.0, StatusCode::NO_CONTENT);
    assert!(
        matches!(update.0, StatusCode::NO_CONTENT | StatusCode::CONFLICT),
        "a racing update either commits before opt-out or observes disabled consent"
    );
    let (_, sharing) = call(&api, Method::GET, "/v1/location", Value::Null, Some(&b)).await;
    assert_eq!(sharing["partner"], Value::Null);
    assert_eq!(sharing["partner_enabled"], false);
    let points: i64 = sqlx::query_scalar("SELECT count(*) FROM locations")
        .fetch_one(&pool)
        .await
        .expect("read retained points");
    assert_eq!(points, 0);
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

#[sqlx::test]
async fn couple_changes_notify_partner_without_crossing_couples(pool: PgPool) {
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
    let other_member = create_account(&api, "d@example.test", "Dana").await;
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
            Method::POST,
            "/v1/couple/accept",
            invite(&api, &outsider).await,
            Some(&other_member)
        )
        .await
        .0,
        StatusCode::CREATED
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

    let next_text = async |socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >| {
        tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(frame) = socket.next().await {
                if let Message::Text(text) = frame.expect("valid frame") {
                    return text;
                }
            }
            panic!("socket ended without invalidation");
        })
        .await
        .expect("expected invalidation")
    };

    assert_eq!(
        call(
            &api,
            Method::PATCH,
            "/v1/couple",
            json!({"started_on":"2024-02-29"}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        next_text(&mut partner).await,
        r#"{"type":"invalidate","resource":"couple"}"#
    );

    assert_eq!(
        call(
            &api,
            Method::PATCH,
            "/v1/me",
            json!({"display_name":"Alex Renamed"}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        next_text(&mut partner).await,
        r#"{"type":"invalidate","resource":"couple"}"#
    );

    let (status, _, _) = image_call(
        &api,
        Method::PUT,
        "/v1/me/avatar",
        &a,
        include_bytes!("fixtures/synthetic-gps.jpg"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        next_text(&mut partner).await,
        r#"{"type":"invalidate","resource":"couple"}"#
    );

    // The outsider belongs to another couple. A later event for that couple is
    // the synchronization point: events reach every socket in publication
    // order, so a couple invalidation would arrive before it if it leaked.
    assert_eq!(
        call(
            &api,
            Method::PUT,
            "/v1/location/preference",
            json!({"enabled":true}),
            Some(&other_member)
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
            json!({"latitude":1.0,"longitude":2.0}),
            Some(&other_member)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let mut outsider_frames = Vec::new();
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(2), other.next())
            .await
            .expect("synchronization event")
            .expect("message")
            .expect("valid message");
        if let Message::Text(text) = frame {
            let synchronized = text == r#"{"type":"invalidate","resource":"location"}"#;
            outsider_frames.push(text);
            if synchronized {
                break;
            }
        }
    }
    assert!(
        !outsider_frames
            .iter()
            .any(|frame| frame.as_str() == r#"{"type":"invalidate","resource":"couple"}"#),
        "an unrelated account must not receive couple invalidations"
    );
    server.abort();
}

#[sqlx::test]
async fn websocket_reconnect_after_restart_resyncs_from_database(pool: PgPool) {
    use futures_util::StreamExt;
    use std::time::Duration;
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{Message, client::IntoClientRequest},
    };
    let state = AppState::from_env(pool.clone(), 900).expect("test S3 configuration");
    let api = app(state.clone());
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
    let first = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback");
    let first_url = format!(
        "ws://{}/v1/events",
        first.local_addr().expect("bound address")
    );
    let first_router = api.clone();
    let first_server = tokio::spawn(async move {
        axum::serve(first, first_router)
            .await
            .expect("first websocket server");
    });
    let connect = async |url: &str| {
        let mut request = url.into_client_request().expect("valid URL");
        request.headers_mut().insert(
            header::AUTHORIZATION,
            format!("Bearer {b}").parse().expect("header"),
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
    let first_socket = connect(&first_url).await;
    drop(first_socket);
    first_server.abort();
    let _ = first_server.await;

    // A new process has a fresh in-memory event bus but keeps sessions in PostgreSQL.
    let restarted = app(AppState::from_env(pool, 900).expect("restarted S3 configuration"));
    assert_eq!(
        call(
            &restarted,
            Method::PUT,
            "/v1/location",
            json!({"latitude":3,"longitude":4}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let second = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback");
    let second_url = format!(
        "ws://{}/v1/events",
        second.local_addr().expect("bound address")
    );
    let second_router = restarted.clone();
    let second_server = tokio::spawn(async move {
        axum::serve(second, second_router)
            .await
            .expect("restarted websocket server");
    });
    let mut socket = connect(&second_url).await;
    let (status, sharing) = call(
        &restarted,
        Method::GET,
        "/v1/location",
        Value::Null,
        Some(&b),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        sharing["partner"]["longitude"], 4.0,
        "the client recovers the state changed while disconnected"
    );
    assert_eq!(
        call(
            &restarted,
            Method::PUT,
            "/v1/location",
            json!({"latitude":5,"longitude":6}),
            Some(&a)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let event = tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(frame) = socket.next().await {
            if let Message::Text(text) = frame.expect("valid frame") {
                return text;
            }
        }
        panic!("socket ended without invalidation");
    })
    .await
    .expect("invalidation after restart");
    assert_eq!(event, r#"{"type":"invalidate","resource":"location"}"#);
    second_server.abort();
}

async fn me_status(api: &Router, token: &str) -> StatusCode {
    call(api, Method::GET, "/v1/me", Value::Null, Some(token))
        .await
        .0
}

async fn paired(api: &Router, token: &str) -> bool {
    call(api, Method::GET, "/v1/couple", Value::Null, Some(token))
        .await
        .0
        == StatusCode::OK
}

#[sqlx::test]
async fn replaced_unknown_and_case_mismatched_invitations_do_not_pair(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let c = create_account(&api, "c@example.test", "Casey").await;
    let first = invite(&api, &a).await["code"]
        .as_str()
        .expect("code")
        .to_owned();
    let second = invite(&api, &a).await["code"]
        .as_str()
        .expect("code")
        .to_owned();
    assert_ne!(first, second);
    let not_found = (StatusCode::NOT_FOUND, json!({"error": "not_found"}));
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": first}),
            Some(&b)
        )
        .await,
        not_found
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": "AAAAAAAAAAAAAAAAAAAAAAAA"}),
            Some(&b)
        )
        .await,
        not_found
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": "too-short"}),
            Some(&b)
        )
        .await,
        not_found
    );
    let mut flipped = second.clone();
    let (position, letter) = flipped
        .char_indices()
        .find(|(_, ch)| ch.is_ascii_alphabetic())
        .expect("invitation contains a letter");
    let swapped = if letter.is_ascii_lowercase() {
        letter.to_ascii_uppercase().to_string()
    } else {
        letter.to_ascii_lowercase().to_string()
    };
    flipped.replace_range(position..position + letter.len_utf8(), &swapped);
    assert_ne!(flipped, second);
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": flipped}),
            Some(&b)
        )
        .await,
        not_found
    );
    assert!(!paired(&api, &a).await && !paired(&api, &b).await);
    // Surrounding whitespace from a copied code is trimmed before lookup.
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": format!("  {second}\n")}),
            Some(&b)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert!(paired(&api, &a).await && paired(&api, &b).await);
    // A consumed code is gone for everyone, including the account that used it.
    for token in [&b, &c] {
        assert_eq!(
            call(
                &api,
                Method::POST,
                "/v1/couple/accept",
                json!({"code": second}),
                Some(token)
            )
            .await,
            not_found
        );
    }
    assert!(!paired(&api, &c).await);
}

#[sqlx::test]
async fn expired_invitation_stays_invalid_until_its_deadline_moves(pool: PgPool) {
    let api = app(AppState::from_env(pool.clone(), 900).expect("test S3 configuration"));
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let c = create_account(&api, "c@example.test", "Casey").await;
    let code = invite(&api, &a).await["code"]
        .as_str()
        .expect("code")
        .to_owned();
    sqlx::query("UPDATE couple_invitations SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .expect("expire invitation");
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": code}),
            Some(&b)
        )
        .await,
        (StatusCode::NOT_FOUND, json!({"error": "not_found"}))
    );
    assert!(!paired(&api, &a).await && !paired(&api, &b).await);
    sqlx::query("UPDATE couple_invitations SET expires_at = now() + interval '10 minutes'")
        .execute(&pool)
        .await
        .expect("revive invitation");
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": code}),
            Some(&b)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": code}),
            Some(&c)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn paired_accepter_conflict_does_not_consume_the_invitation(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let c = create_account(&api, "c@example.test", "Casey").await;
    let d = create_account(&api, "d@example.test", "Drew").await;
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
    let code = invite(&api, &c).await["code"]
        .as_str()
        .expect("code")
        .to_owned();
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": code}),
            Some(&b)
        )
        .await,
        (StatusCode::CONFLICT, json!({"error": "already_paired"}))
    );
    // The failed acceptance changed nothing observable.
    let (_, pair) = call(&api, Method::GET, "/v1/couple", Value::Null, Some(&a)).await;
    assert_eq!(pair["partner"]["display_name"], "Blair");
    assert!(!paired(&api, &c).await);
    // And the invitation survived for a genuinely unpaired account.
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            json!({"code": code}),
            Some(&d)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let (_, pair) = call(&api, Method::GET, "/v1/couple", Value::Null, Some(&c)).await;
    assert_eq!(pair["partner"]["display_name"], "Drew");
}

#[sqlx::test]
async fn concurrent_membership_transitions_have_one_consistent_winner(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let accept = |code: Value, token: &'static str| {
        let api = api.clone();
        async move {
            call(&api, Method::POST, "/v1/couple/accept", code, Some(token))
                .await
                .0
        }
    };
    // One account accepting two different invitations at once pairs exactly once.
    let e = create_account(&api, "e@example.test", "Erin").await;
    let f = create_account(&api, "f@example.test", "Fran").await;
    let g = create_account(&api, "g@example.test", "Gail").await;
    let g_static = Box::leak(g.clone().into_boxed_str());
    let code_e = invite(&api, &e).await;
    let code_f = invite(&api, &f).await;
    let (first, second) = tokio::join!(accept(code_e, g_static), accept(code_f, g_static));
    let mut statuses = [first, second];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
    assert!(paired(&api, &g).await);
    assert!(paired(&api, &e).await != paired(&api, &f).await);
    // Generation racing itself leaves exactly the latest code usable.
    let n = create_account(&api, "n@example.test", "Nora").await;
    let o = create_account(&api, "o@example.test", "Olga").await;
    let p = create_account(&api, "p@example.test", "Paul").await;
    let generate = |token: &'static str| {
        let api = api.clone();
        async move {
            let (status, body) = call(
                &api,
                Method::POST,
                "/v1/couple/invitations",
                Value::Null,
                Some(token),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED);
            body["code"].as_str().expect("code").to_owned()
        }
    };
    let n_static = Box::leak(n.clone().into_boxed_str());
    let (code_a, code_b) = tokio::join!(generate(n_static), generate(n_static));
    assert_ne!(code_a, code_b);
    let by_o = call(
        &api,
        Method::POST,
        "/v1/couple/accept",
        json!({"code": code_a}),
        Some(&o),
    )
    .await
    .0;
    let by_p = call(
        &api,
        Method::POST,
        "/v1/couple/accept",
        json!({"code": code_b}),
        Some(&p),
    )
    .await
    .0;
    let (winner, loser) = if by_o == StatusCode::CREATED {
        assert_eq!(by_p, StatusCode::NOT_FOUND);
        (&o, &p)
    } else {
        assert_eq!((by_o, by_p), (StatusCode::NOT_FOUND, StatusCode::CREATED));
        (&p, &o)
    };
    assert!(paired(&api, &n).await && paired(&api, winner).await && !paired(&api, loser).await);
    // Both partners unlinking at once produces exactly one unlink and no couples.
    let h = create_account(&api, "h@example.test", "Hugo").await;
    let i = create_account(&api, "i@example.test", "Iris").await;
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            invite(&api, &h).await,
            Some(&i)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let unlink = |token: &'static str| {
        let api = api.clone();
        async move {
            call(&api, Method::DELETE, "/v1/couple", Value::Null, Some(token))
                .await
                .0
        }
    };
    let (hs, is) = (
        Box::leak(h.clone().into_boxed_str()) as &'static str,
        Box::leak(i.clone().into_boxed_str()) as &'static str,
    );
    let (first, second) = tokio::join!(unlink(hs), unlink(is));
    let mut statuses = [first, second];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::NO_CONTENT, StatusCode::NOT_FOUND]);
    assert!(!paired(&api, &h).await && !paired(&api, &i).await);
    // Unlink racing an acceptance: whichever serializes second, public state agrees.
    let j = create_account(&api, "j@example.test", "Juan").await;
    let k = create_account(&api, "k@example.test", "Kira").await;
    let l = create_account(&api, "l@example.test", "Lena").await;
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            invite(&api, &j).await,
            Some(&k)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let code_l = invite(&api, &l).await["code"]
        .as_str()
        .expect("code")
        .to_owned();
    let (js, ks) = (
        Box::leak(j.clone().into_boxed_str()) as &'static str,
        Box::leak(k.clone().into_boxed_str()) as &'static str,
    );
    let (unlink_status, accept_status) =
        tokio::join!(unlink(js), accept(json!({"code": code_l}), ks),);
    assert_eq!(unlink_status, StatusCode::NO_CONTENT);
    assert!(!paired(&api, &j).await);
    if accept_status == StatusCode::CREATED {
        let (_, pair) = call(&api, Method::GET, "/v1/couple", Value::Null, Some(&k)).await;
        assert_eq!(pair["partner"]["display_name"], "Lena");
        assert!(paired(&api, &l).await);
    } else {
        assert_eq!(accept_status, StatusCode::CONFLICT);
        assert!(!paired(&api, &k).await && !paired(&api, &l).await);
        let m = create_account(&api, "m@example.test", "Marta").await;
        assert_eq!(
            call(
                &api,
                Method::POST,
                "/v1/couple/accept",
                json!({"code": code_l}),
                Some(&m)
            )
            .await
            .0,
            StatusCode::CREATED
        );
    }
}

#[sqlx::test]
async fn session_expiry_boundaries_and_rotation_reuse_are_enforced(pool: PgPool) {
    let api = app(AppState::from_env(pool.clone(), 900).expect("test S3 configuration"));
    register(&api).await;
    let tokens = login(&api).await;
    let access = tokens["access_token"].as_str().expect("access");
    let refresh = tokens["refresh_token"]
        .as_str()
        .expect("refresh")
        .to_owned();
    let user: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(EMAIL)
        .fetch_one(&pool)
        .await
        .expect("user");
    assert_eq!(me_status(&api, access).await, StatusCode::OK);
    // Access expiry alone rejects API access but leaves the session refreshable.
    sqlx::query(
        "UPDATE sessions SET access_expires_at = now() - interval '1 second' WHERE user_id = $1",
    )
    .bind(user)
    .execute(&pool)
    .await
    .expect("expire access");
    assert_eq!(me_status(&api, access).await, StatusCode::UNAUTHORIZED);
    let (status, rotated) = call(
        &api,
        Method::POST,
        "/v1/auth/refresh",
        json!({"refresh_token": refresh}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let rotated_access = rotated["access_token"]
        .as_str()
        .expect("rotated access")
        .to_owned();
    let rotated_refresh = rotated["refresh_token"]
        .as_str()
        .expect("rotated refresh")
        .to_owned();
    assert_eq!(me_status(&api, &rotated_access).await, StatusCode::OK);
    assert_eq!(me_status(&api, access).await, StatusCode::UNAUTHORIZED);
    // The rotated-away refresh secret is dead even though it was valid moments ago.
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/refresh",
            json!({"refresh_token": refresh}),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    // Near the absolute deadline, a rotation grants no life beyond it.
    sqlx::query(
        "UPDATE sessions SET expires_at = now() + interval '120 seconds', \
         access_expires_at = now() + interval '120 seconds' WHERE user_id = $1",
    )
    .bind(user)
    .execute(&pool)
    .await
    .expect("near absolute expiry");
    let (status, near) = call(
        &api,
        Method::POST,
        "/v1/auth/refresh",
        json!({"refresh_token": rotated_refresh}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(matches!(near["expires_in"].as_i64(), Some(1..=120)));
    let near_refresh = near["refresh_token"]
        .as_str()
        .expect("near refresh")
        .to_owned();
    assert_eq!(
        me_status(&api, near["access_token"].as_str().expect("near access")).await,
        StatusCode::OK
    );
    // Logout revokes, repeats harmlessly, and kills both credential kinds.
    let logout = json!({"refresh_token": near_refresh});
    assert_eq!(
        call(&api, Method::POST, "/v1/auth/logout", logout.clone(), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&api, Method::POST, "/v1/auth/logout", logout.clone(), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&api, Method::POST, "/v1/auth/refresh", logout, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        me_status(&api, near["access_token"].as_str().expect("near access")).await,
        StatusCode::UNAUTHORIZED
    );
    // Past the absolute deadline neither credential works.
    let fresh = login(&api).await;
    sqlx::query(
        "UPDATE sessions SET expires_at = now() - interval '1 second', \
         access_expires_at = now() - interval '1 second' WHERE user_id = $1",
    )
    .bind(user)
    .execute(&pool)
    .await
    .expect("expire session absolutely");
    assert_eq!(
        me_status(&api, fresh["access_token"].as_str().expect("fresh access")).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/refresh",
            json!({"refresh_token": fresh["refresh_token"]}),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
async fn login_throttle_window_resets_only_after_its_deadline(pool: PgPool) {
    let api = app(AppState::from_env(pool.clone(), 900).expect("test S3 configuration"));
    register(&api).await;
    for _ in 0..5 {
        assert_eq!(
            call(
                &api,
                Method::POST,
                "/v1/auth/login",
                json!({"email": EMAIL, "password": "incorrect"}),
                None
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/auth/login",
            json!({"email": EMAIL, "password": PASSWORD}),
            None
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    sqlx::query("UPDATE auth_limits SET window_expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .expect("expire throttle windows");
    assert!(login(&api).await["access_token"].is_string());
}

#[sqlx::test]
async fn concurrent_login_attempts_stop_at_the_per_account_limit(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    register(&api).await;
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let api = api.clone();
        tasks.spawn(async move {
            call(
                &api,
                Method::POST,
                "/v1/auth/login",
                json!({"email": EMAIL, "password": "incorrect"}),
                None,
            )
            .await
            .0
        });
    }
    let mut statuses = Vec::new();
    while let Some(joined) = tasks.join_next().await {
        statuses.push(joined.expect("login task"));
    }
    statuses.sort();
    let unauthorized = statuses
        .iter()
        .filter(|s| **s == StatusCode::UNAUTHORIZED)
        .count();
    let throttled = statuses
        .iter()
        .filter(|s| **s == StatusCode::TOO_MANY_REQUESTS)
        .count();
    assert_eq!((unauthorized, throttled), (5, 5));
}

#[sqlx::test]
async fn unlink_revokes_shared_access_and_a_new_pair_inherits_nothing(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
    let a = create_account(&api, "a@example.test", "Alex").await;
    let b = create_account(&api, "b@example.test", "Blair").await;
    let c = create_account(&api, "c@example.test", "Casey").await;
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
    let (_, account) = call(&api, Method::GET, "/v1/me", Value::Null, Some(&a)).await;
    let a_id = account["id"].as_str().expect("account id").to_owned();
    let bytes = include_bytes!("fixtures/synthetic-gps.jpg");
    let (status, _, body) = image_call(&api, Method::POST, "/v1/photos", &a, bytes).await;
    assert_eq!(status, StatusCode::CREATED);
    let photo_id = serde_json::from_slice::<Value>(&body).expect("photo")["id"]
        .as_str()
        .expect("photo id")
        .to_owned();
    let photo_path = format!("/v1/photos/{photo_id}");
    assert_eq!(
        image_call(&api, Method::PUT, "/v1/me/avatar", &a, bytes)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let avatar_path = format!("/v1/users/{a_id}/avatar");
    assert_eq!(
        image_call(&api, Method::GET, &photo_path, &b, b"").await.0,
        StatusCode::OK
    );
    assert_eq!(
        image_call(&api, Method::GET, &avatar_path, &b, b"").await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &api,
            Method::PUT,
            "/v1/location/preference",
            json!({"enabled": true}),
            Some(&b)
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
            json!({"latitude": 3.0, "longitude": 4.0}),
            Some(&b)
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&api, Method::GET, "/v1/location", Value::Null, Some(&a))
            .await
            .1["partner"]["longitude"],
        4.0
    );
    assert_eq!(
        call(&api, Method::DELETE, "/v1/couple", Value::Null, Some(&a))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    // The backend, not just the UI, closes every shared door.
    assert_eq!(
        call(&api, Method::GET, "/v1/couple", Value::Null, Some(&b))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&api, Method::GET, "/v1/photos", Value::Null, Some(&b))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        image_call(&api, Method::GET, &photo_path, &b, b"").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        image_call(&api, Method::GET, &avatar_path, &b, b"").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &api,
            Method::PATCH,
            "/v1/couple",
            json!({"started_on": "2024-01-01"}),
            Some(&b)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &api,
            Method::PUT,
            "/v1/location",
            json!({"latitude": 3.0, "longitude": 4.0}),
            Some(&b)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&api, Method::DELETE, "/v1/couple", Value::Null, Some(&b))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // Conservation is untouched: the owner still reaches their own avatar.
    assert_eq!(
        image_call(&api, Method::GET, &avatar_path, &a, b"").await.0,
        StatusCode::OK
    );
    // A later pair starts empty: no photo, avatar or location leaks across.
    assert_eq!(
        call(
            &api,
            Method::POST,
            "/v1/couple/accept",
            invite(&api, &c).await,
            Some(&b)
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(&api, Method::GET, "/v1/photos", Value::Null, Some(&b)).await,
        (StatusCode::OK, json!({"items": [], "next_before": null}))
    );
    assert_eq!(
        image_call(&api, Method::GET, &photo_path, &b, b"").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        image_call(&api, Method::GET, &photo_path, &c, b"").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        image_call(&api, Method::GET, &avatar_path, &c, b"").await.0,
        StatusCode::NOT_FOUND
    );
    let (_, sharing) = call(&api, Method::GET, "/v1/location", Value::Null, Some(&c)).await;
    assert_eq!(sharing["enabled"], false);
    assert_eq!(sharing["partner"], Value::Null);
    assert_eq!(sharing["own"], Value::Null);
}

#[sqlx::test]
async fn gallery_pagination_is_stable_with_ties_cursors_and_mutations(pool: PgPool) {
    let api = app(AppState::from_env(pool.clone(), 900).expect("test S3 configuration"));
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
    let (id_a, id_b): (Uuid, Uuid) = sqlx::query_as(
        "SELECT (SELECT id FROM users WHERE email = 'a@example.test'), \
                (SELECT id FROM users WHERE email = 'b@example.test')",
    )
    .fetch_one(&pool)
    .await
    .expect("seeded user ids");
    let token_of = |owner: Uuid| if owner == id_a { &a } else { &b };

    // 35 rows; the six oldest share one timestamp so the 30-item page
    // boundary cuts through a tie group resolved by id.
    for i in 0..35 {
        let owner = if i % 2 == 0 { id_a } else { id_b };
        let minutes = i.min(5);
        sqlx::query(
            "INSERT INTO photos (owner_id, couple_id, object_key, byte_size, created_at) \
             VALUES ($1, (SELECT couple_id FROM couple_members WHERE user_id = $1), \
                     'test-page/' || gen_random_uuid()::text, 100, \
                     timestamptz '2026-01-01 00:00:00+00' + ($2 || ' minutes')::interval)",
        )
        .bind(owner)
        .bind(minutes)
        .execute(&pool)
        .await
        .expect("seed page photo");
    }
    let truth: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.id FROM photos p JOIN couple_members m ON m.couple_id = p.couple_id \
         WHERE m.user_id = $1 ORDER BY p.created_at DESC, p.id DESC",
    )
    .bind(id_a)
    .fetch_all(&pool)
    .await
    .expect("ground truth order");
    assert_eq!(truth.len(), 35);

    let encode = |raw: &str| {
        raw.bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b':' => {
                    (byte as char).to_string()
                }
                _ => format!("%{byte:02X}"),
            })
            .collect::<String>()
    };
    let page = |path: String| {
        let api = api.clone();
        let token = a.clone();
        async move { call(&api, Method::GET, &path, Value::Null, Some(&token)).await }
    };

    let (status, first) = page("/v1/photos".to_owned()).await;
    assert_eq!(status, StatusCode::OK);
    let first_ids: Vec<Uuid> = first["items"]
        .as_array()
        .expect("first page items")
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .expect("photo id")
                .parse()
                .expect("uuid")
        })
        .collect();
    assert_eq!(first_ids, truth[..30]);
    let cursor = first["next_before"]
        .as_str()
        .expect("page cursor")
        .to_owned();

    for bad in ["garbage", "x|y", "2026-01-01|not-a-uuid", ""] {
        let (status, body) = page(format!("/v1/photos?before={}", encode(bad))).await;
        assert_eq!(
            (status, body),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({"error": "invalid_cursor"})
            ),
            "cursor {bad:?}"
        );
    }

    // Insertions newer than the cursor and deletions not yet fetched happen
    // between pages: the second page must reflect neither as a duplicate.
    sqlx::query(
        "INSERT INTO photos (owner_id, couple_id, object_key, byte_size, created_at) \
         VALUES ($1, (SELECT couple_id FROM couple_members WHERE user_id = $1), \
                 'test-page/' || gen_random_uuid()::text, 100, timestamptz '2027-01-01 00:00:00+00')",
    )
    .bind(id_a)
    .execute(&pool)
    .await
    .expect("insert newer photo during paging");
    let deleted = truth[33];
    let deleted_owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM photos WHERE id = $1")
        .bind(deleted)
        .fetch_one(&pool)
        .await
        .expect("owner of deleted photo");
    assert_eq!(
        call(
            &api,
            Method::DELETE,
            &format!("/v1/photos/{deleted}"),
            Value::Null,
            Some(token_of(deleted_owner))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (status, second) = page(format!("/v1/photos?before={}", encode(&cursor))).await;
    assert_eq!(status, StatusCode::OK);
    let second_ids: Vec<Uuid> = second["items"]
        .as_array()
        .expect("second page items")
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .expect("photo id")
                .parse()
                .expect("uuid")
        })
        .collect();
    let expected_second: Vec<Uuid> = truth[30..]
        .iter()
        .copied()
        .filter(|id| *id != deleted)
        .collect();
    assert_eq!(second_ids, expected_second);
    assert_eq!(second["next_before"], Value::Null);
    assert!(first_ids.iter().all(|id| !second_ids.contains(id)));

    let (status, received) = page("/v1/photos?received=true".to_owned()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        received["items"]
            .as_array()
            .expect("received items")
            .iter()
            .all(|item| item["owner_id"] == id_b.to_string())
    );
}

#[sqlx::test]
async fn image_validation_rejects_empty_truncated_and_oversized_inputs(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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
    let expect_error = async |data: &'static [u8], status: StatusCode, code: &str| {
        let (got, _, body) = image_call(&api, Method::POST, "/v1/photos", &a, data).await;
        assert_eq!(
            (
                got,
                serde_json::from_slice::<Value>(&body).expect("error JSON")
            ),
            (status, json!({"error": code}))
        );
    };
    expect_error(b"", StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_image").await;
    expect_error(
        &include_bytes!("fixtures/synthetic-gps.jpg")[..64],
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_image",
    )
    .await;
    expect_error(
        &include_bytes!("fixtures/synthetic-gps.jpg")[..700],
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_image",
    )
    .await;
    expect_error(
        &include_bytes!("fixtures/synthetic-gps.jpg")[..781],
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_image",
    )
    .await;
    expect_error(
        &include_bytes!("fixtures/synthetic.png")[..63],
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_image",
    )
    .await;
    expect_error(
        include_bytes!("fixtures/synthetic-oversized.png"),
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_image",
    )
    .await;
    let oversized: &'static [u8] = Box::leak(vec![0xff; 8 * 1024 * 1024 + 1].into_boxed_slice());
    let (status, _, _) = image_call(&api, Method::POST, "/v1/photos", &a, oversized).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    // A valid PNG is accepted by content and stored re-encoded as JPEG.
    let (status, _, body) = image_call(
        &api,
        Method::POST,
        "/v1/photos",
        &a,
        include_bytes!("fixtures/synthetic.png"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = serde_json::from_slice::<Value>(&body).expect("photo metadata")["id"]
        .as_str()
        .expect("photo id")
        .to_owned();
    let (status, kind, image) =
        image_call(&api, Method::GET, &format!("/v1/photos/{id}"), &b, b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kind.as_deref(), Some("image/jpeg"));
    assert!(image.starts_with(&[0xff, 0xd8]));
}

#[sqlx::test]
async fn avatar_failure_keeps_previous_and_concurrent_replacements_converge(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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
    let fixture: &'static [u8] = include_bytes!("fixtures/synthetic-gps.jpg");
    let avatar_path = format!("/v1/users/{}/avatar", {
        call(&api, Method::GET, "/v1/me", Value::Null, Some(&a))
            .await
            .1["id"]
            .as_str()
            .expect("own id")
            .to_owned()
    });
    assert_eq!(
        image_call(&api, Method::PUT, "/v1/me/avatar", &a, fixture)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let (_, _, first) = image_call(&api, Method::GET, &avatar_path, &b, b"").await;
    assert!(first.starts_with(&[0xff, 0xd8]));

    // A replacement that fails validation never disturbs the current avatar.
    assert_eq!(
        image_call(&api, Method::PUT, "/v1/me/avatar", &a, b"not an image")
            .await
            .0,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    let (status, _, after_failure) = image_call(&api, Method::GET, &avatar_path, &b, b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after_failure, first);

    // Simultaneous replacements both commit; the avatar that remains is one
    // of them, readable by the partner, never a missing object.
    let png: &'static [u8] = include_bytes!("fixtures/synthetic.png");
    let (one, two) = tokio::join!(
        image_call(&api, Method::PUT, "/v1/me/avatar", &a, fixture),
        image_call(&api, Method::PUT, "/v1/me/avatar", &a, png),
    );
    assert_eq!(one.0, StatusCode::NO_CONTENT);
    assert_eq!(two.0, StatusCode::NO_CONTENT);
    let (status, _, current) = image_call(&api, Method::GET, &avatar_path, &b, b"").await;
    assert_eq!(status, StatusCode::OK);
    assert!(current.starts_with(&[0xff, 0xd8]));
}

#[sqlx::test]
async fn simultaneous_photo_uploads_publish_distinct_objects(pool: PgPool) {
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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
    let fixture: &'static [u8] = include_bytes!("fixtures/synthetic-gps.jpg");
    let png: &'static [u8] = include_bytes!("fixtures/synthetic.png");
    let (one, two) = tokio::join!(
        image_call(&api, Method::POST, "/v1/photos", &a, fixture),
        image_call(&api, Method::POST, "/v1/photos", &a, png),
    );
    assert_eq!(one.0, StatusCode::CREATED);
    assert_eq!(two.0, StatusCode::CREATED);
    let id_one = serde_json::from_slice::<Value>(&one.2).expect("first metadata")["id"]
        .as_str()
        .expect("first id")
        .to_owned();
    let id_two = serde_json::from_slice::<Value>(&two.2).expect("second metadata")["id"]
        .as_str()
        .expect("second id")
        .to_owned();
    assert_ne!(id_one, id_two);
    for id in [&id_one, &id_two] {
        assert_eq!(
            image_call(&api, Method::GET, &format!("/v1/photos/{id}"), &b, b"")
                .await
                .0,
            StatusCode::OK
        );
    }
    let (_, listing) = call(&api, Method::GET, "/v1/photos", Value::Null, Some(&b)).await;
    assert_eq!(listing["items"].as_array().expect("items").len(), 2);
}

#[sqlx::test]
async fn exif_orientation_is_applied_to_the_stored_image(pool: PgPool) {
    fn jpeg_dimensions(bytes: &[u8]) -> (usize, usize) {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            assert_eq!(bytes[i], 0xff, "expected marker at {i}");
            let marker = bytes[i + 1];
            if marker == 0xc0 || marker == 0xc2 {
                let height = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as usize;
                let width = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as usize;
                return (width, height);
            }
            let skip = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            i += 2 + skip;
        }
        panic!("no start-of-frame marker");
    }
    let api = app(AppState::from_env(pool, 900).expect("test S3 configuration"));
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
    // Source is 6x2 with EXIF orientation 6: stored output must be 2x6.
    let rotated: &'static [u8] = include_bytes!("fixtures/synthetic-rotated.jpg");
    assert_eq!(jpeg_dimensions(rotated), (6, 2));
    let (status, _, body) = image_call(&api, Method::POST, "/v1/photos", &a, rotated).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = serde_json::from_slice::<Value>(&body).expect("photo metadata")["id"]
        .as_str()
        .expect("photo id")
        .to_owned();
    let (status, _, stored) =
        image_call(&api, Method::GET, &format!("/v1/photos/{id}"), &b, b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(jpeg_dimensions(&stored), (2, 6));
    assert!(!stored.windows(6).any(|w| w == b"Exif\0\0"));
}
