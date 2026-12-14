# Learn Rust by tracing DateAPP

Start with [`backend/src/main.rs`](../backend/src/main.rs), then follow one request from [`lib.rs`](../backend/src/lib.rs) into its module. Run the tests against the local Docker services while you read. The examples below are features already present in the repository, not pseudocode for a planned rewrite.

## 1. Follow `GET /health` from process to response

- `main` loads a `Config` **struct**, moves a PostgreSQL `PgPool` into `AppState`, applies migrations, and passes the router to `axum::serve`. After the move there is one clear owner for each binding: the previous binding cannot be used again.
- `app(state)` gives Axum owned state. `state.clone()` for the maintenance task does not duplicate the database or its connections. `PgPool` is a reference-counted handle; copying the handle shares the pool. `Arc<T>` is Rust's atomic reference count for shared ownership across threads, not a lock for arbitrary mutation. DateAPP uses library handles with internal sharing rather than putting everything behind `Arc<Mutex<_>>`.
- `State(pool): State<PgPool>` destructures an Axum **extractor**. `FromRef<AppState>` defines how to borrow a reference to the app state and get the pool handle. In FastAPI, think `Depends(get_db)`; in Spring, think constructor-injected dependencies plus handler argument binding.
- `sqlx::query("SELECT 1").execute(&pool)` **borrows** `pool` rather than consuming it. `&T` is a shared reference; `&mut T` gives temporary exclusive access, as when a transaction passes `&mut *tx` into SQLx. The compiler ensures a reference cannot outlive its owner.
- Read the `TraceLayer` in `app`. It is Tower **middleware**, analogous to an ASGI middleware or Spring filter. It uses `MatchedPath`, so a log identifies `/v1/photos/{id}` rather than recording a personal photo identifier or a bearer token.

## 2. Read login and token rotation

Open [`modules/auth/mod.rs`](../backend/src/modules/auth/mod.rs), then [`service.rs`](../backend/src/modules/auth/service.rs) and [`credentials.rs`](../backend/src/modules/auth/credentials.rs).

- `Option<T>` is an **enum** with `Some(T)` and `None`. A missing database row is not the same as an SQL error: `fetch_optional` yields a `Result<Option<T>, sqlx::Error>`. `?` propagates the error; `ok_or_else(ApiError::unauthorized)` converts missing credentials into an intentional 401. In Python terms, the `None` branch and the exception branch are separate types here.
- `Result<T, E>` is an enum containing `Ok(T)` or `Err(E)`. [`ApiError`](../backend/src/error.rs) implements the `IntoResponse` **trait**: it promises that Axum can turn a domain/API error into an HTTP response. A trait resembles a Java interface, but a generic trait bound also lets the compiler prove at compile time that a handler can use a capability.
- In `display_name(value: &str) -> Result<&str, ApiError>`, the returned slice points into the input string. Rust infers the **lifetime** relationship because there is just one input reference. Expanded, its borrowed portion is `fn display_name<'a>(value: &'a str) -> Result<&'a str, ApiError>`. No allocation, no manual free, and the caller cannot keep the slice after dropping the original string.
- **Async/await**: SQLx and Axum work on Tokio. A Rust `async fn` creates a `Future`; `.await` lets Tokio schedule other work while waiting for I/O. CPU-bound Argon2id does not yield; `spawn_blocking(move || …)` moves the owned password to a blocking worker. This is closer to `asyncio.to_thread` than to adding `await` to a synchronous Python function.
- `rotate` uses a single parameterized `UPDATE … WHERE refresh_hash = $3 RETURNING …` to consume the old secret and write the new one. SQLx bind parameters are data, not SQL text. The concurrent test in [`tests/accounts.rs`](../backend/tests/accounts.rs) demonstrates that one old refresh credential has at most one winner. Compare with `UPDATE … WHERE` through JDBC, not two calls to an ORM.

## 3. Understand the modular monolith and relationships

Rust declares modules explicitly: `mod modules` in `lib.rs`, a list in [`modules/mod.rs`](../backend/src/modules/mod.rs), and visibility such as `pub(super)` when a capability must stay within its parent. The compiler enforces that boundary. Like packages in Java, modules group code, but in Rust they also control what sibling code can name.

The couple acceptance handler locks both user rows in UUID order, then checks and consumes the invitation within the same **transaction** before writing two memberships. [`0003_couples.sql`](../backend/migrations/0003_couples.sql) backs up the application logic with a uniqueness constraint on each active user. Read that SQL alongside the handler; if you remove the database constraint, the type checker cannot save your data model.

In [`photos/mod.rs`](../backend/src/modules/photos/mod.rs), follow a byte buffer as it moves into `spawn_blocking`, then into the S3 client's owned upload payload. PostgreSQL stores authorization and metadata. The cleanup table explicitly handles work that a single SQL transaction cannot include because the object store is a different system.

## 4. Trace updates in real time without pushing coordinates

[`notifications.rs`](../backend/src/modules/notifications.rs) upgrades an authorized request to a **WebSocket**. A Tokio broadcast sender fans out internal events; a bounded receiver can lag. `tokio::select!` waits for the first ready branch among inbound frames, session heartbeat, and event stream. The `Audience` enum separates a couple-scoped event from an account-scoped event. A match selects the authorization rule, and the client receives only an invalidation key. The current coordinates are fetched in a new authorized request from [`locations.rs`](../backend/src/modules/locations.rs), where `Option<Point>` explicitly represents absent or expired data.

## Practice on disposable data

1. Predict which method owns the password, and which one borrows the PHC string; then inspect `credentials.rs`.
2. Trace a 204 logout and a subsequent 401. Identify which SQL condition prevents the old credentials from returning a profile.
3. Trace a location opt-out request. Explain why the transaction and membership foreign keys matter for concurrent publication and unlink.
4. Run the API demo from the README. Compare the DTOs with `/openapi.json` and explain why none of the WebSocket frames include a private storage URL or a coordinate.
