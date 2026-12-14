# Local validation ledger

This ledger distinguishes observed evidence from planned checks. No physical device, public deploy, or production data was used.

| Slice | Observed evidence |
|---|---|
| Environment | CachyOS Linux x86-64; Git 2.56.1; Rust/Cargo stable 1.96.0; Docker 29.10.1 and Compose 5.8.1. Shared host ports 5432 and 8080 were occupied. Ports 3000, 15432 and 19000 had no listeners at inspection time. |
| Android | `flutter doctor -v` found Flutter 3.50.0, Dart 3.14.0, Android SDK 36.0.0 with platform android-37.0, accepted licenses, two ADB binaries, and no connected Android device. `flutter emulators` listed Pixel 6 and Medium Phone API 37. Chrome missing; not an Android requirement. |
| Repository isolation | Git originally resolved to an ancestor with staged Rust exercise changes. `git init --initial-branch=feat/private-couple-mvp .` created a separate Git root at DateAPP. |
| Dependency reconnaissance | Direct HTTPS queries to crates.io and pub.dev returned supported version and runtime constraints. The configured Google Search tool was unavailable due to its account policy; official registries and Garage documentation were used. Compile and Android build are separate checks. |
| Delegation | The explorer could not register; the backend writer was rejected at admission because the session's original Git root changed. Neither child started. The independent verifier and the native review facade also refused to attach to the new repository from this session. Native assessment rated infrastructure high risk; no review was performed and no receipt was issued. |
| Local infrastructure | `docker compose config --quiet` and `docker compose up -d --wait` exited 0. PostgreSQL 18 and Garage 2.6.0 reported healthy, and Garage reported the initial `dateapp-private` bucket without website access. An unsigned HTTP request to list that bucket returned `403`. Signed S3 `PUT`, `GET` (matching bytes) and `DELETE` all passed on a disposable object. The first smoke invocation exited 127 because the Garage image has no `printenv` executable; the corrected invocation read this container's environment via Docker and did not display secrets. Application-side access is still pending. |
| Backend foundation | RED: `cargo test --all-features` exited 101: both new route tests received `404` from the stub router. GREEN: formatting check, Clippy with `-D warnings` and the full suite exited 0, 2 tests passed; SQLx created isolated databases and applied migrations. Tested the health response and its `503` behavior on a closed pool, and the OpenAPI response contract. With `cargo run --locked`, startup applied migrations on DateAPP PostgreSQL, `/health` returned `{"status":"ok"}`, and `/openapi.json` contained the documented 503 response. |
| Accounts and sessions | RED: 3 HTTP tests failed on absent routes (`404`). GREEN: `cargo fmt --all -- --check`, Clippy `-D warnings`, and `cargo test --all-features` exited 0; all 5 tests passed against isolated PostgreSQL databases. Covered registration rejection, private profile and deletion, one-winner concurrent refresh, old-token rejection, logout revocation, and per-account throttling. No independent verification: this session cannot attach a verifier to the new Git root. |

| Flutter foundation | The initial welcome test failed on the generated counter screen (RED). Three analyzer style lints were corrected without changing rules. `dart format --output=none --set-exit-if-changed .`, `flutter analyze`, and `flutter test` then exited 0 with 2 tests passed. Tests exercise the welcome/sign-in entry and verify client renewal serialization and logout storage cleanup with a test-only Dio double. They do not prove a live device flow. The Android build and device smoke are tracked separately. |

| Pairing and album | RED: the two new HTTP tests failed on `404` for absent invitation routes. Initial Clippy run detected three overly broad visibilities and the Flutter analyzer flagged an unused refresh result; fixes preserved the checks. GREEN: seven Rust integration tests passed, including single-use codes, concurrent acceptance, partner/profile isolation, date updates, unlink and account deletion releasing the survivor. Flutter formatting/analyzer and three tests passed, including rendering a real zero-day count with a test-only fixture. Live two-device testing and independent review remain open. |

## Check matrix still to run

- Verify signed S3 writes and reads through the application using the local bucket; unsigned listing has already been denied.
- Run Rust formatting, Clippy, unit and integration tests; run Dart formatting, Flutter analysis, widget tests, and Android build.
- Verify the two-user journey and run isolation checks with a second unrelated couple.
- Check location expiry, foreground lifecycle, explicit opt-out, permissions, unlink revocation, and full logout.
