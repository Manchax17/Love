# DateAPP

A private Android-first companion for couples. The MVP is in progress; the [validation ledger](docs/validation.md) records what actually ran. See [architecture](docs/architecture.md), the [API contract](docs/api.md), and the [visual direction](docs/visual-direction.md).

## Run the local infrastructure on Linux

Prerequisites: Docker Compose v2+, OpenSSL, Rust 1.96+ with rustfmt and Clippy. Run from the project root. Generate **local-only** keys once; reuse the same values with the same Compose volumes. Keep them outside Git. The initial development user owns its local database so SQLx integration tests can create isolated test databases.

```bash
export POSTGRES_PASSWORD="$(openssl rand -hex 24)"
export GARAGE_RPC_SECRET="$(openssl rand -hex 32)"
export GARAGE_DEFAULT_ACCESS_KEY="GK$(openssl rand -hex 16)"
export GARAGE_DEFAULT_SECRET_KEY="$(openssl rand -hex 32)"
export DATABASE_URL="postgres://dateapp:${POSTGRES_PASSWORD}@127.0.0.1:15432/dateapp"
export S3_ACCESS_KEY_ID="$GARAGE_DEFAULT_ACCESS_KEY"
export S3_SECRET_ACCESS_KEY="$GARAGE_DEFAULT_SECRET_KEY"
docker compose up -d --wait
```

PostgreSQL (`15432`) and Garage S3 (`19000`) listen on loopback only. Garage initializes `dateapp-private` unless `GARAGE_DEFAULT_BUCKET` is set. No web site or public bucket is configured. `docker compose down` stops the services without removing volumes. If using a custom `POSTGRES_PORT`, update `DATABASE_URL` too.

## Backend

```bash
cd backend
cargo run --locked
```

The API binds to `127.0.0.1:3000` by default; it applies embedded versioned migrations at startup. In a second terminal, `curl --fail http://127.0.0.1:3000/health` checks database readiness. `GET /openapi.json` lists implemented operations.

Run the backend checks with working `DATABASE_URL` and the same S3 credentials. `S3_ENDPOINT` defaults to `http://127.0.0.1:19000`; `S3_REGION` defaults to `garage`. The storage client refuses non-loopback HTTP.

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

## Android development client

Use Flutter 3.50+ and a working Android SDK. With the backend running, start an emulator using `flutter emulators` followed by `flutter emulators --launch <id>`.

```bash
cd mobile
flutter pub get
flutter run --dart-define=API_ORIGIN=http://10.0.2.2:3000
```

For a USB-connected Android device with debugging enabled, use `adb devices`, then `adb reverse tcp:3000 tcp:3000` and `flutter run -d <device-id> --dart-define=API_ORIGIN=http://127.0.0.1:3000`. With two USB devices, use `adb -s <device-id> reverse tcp:3000 tcp:3000` on each. This does not expose the host to the LAN. Release builds require an explicit `https://` origin; only debug Android permits HTTP. The iOS scaffold is not device-validated.

```bash
dart format --output=none --set-exit-if-changed .
flutter analyze
flutter test
```

Location is off by default. Location sharing is active only while the Android app is in the foreground and the user has allowed it. Set `LOCATION_TTL_SECONDS` (1–86400; default 900) for shorter development runs. The map uses bundled [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/) land boundaries; there is no tile server, address lookup, or street-level detail, and no map provider receives viewport requests. Background location remains out of scope.

Do not use the development HTTP setup for personal photos or coordinates outside an isolated local test. The eventual release requires HTTPS and WSS. Nothing here deploys to a remote service.
