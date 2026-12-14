# DateAPP

A private Android-first companion for couples. The MVP runs locally; see the [validation ledger](docs/validation.md) for the emulator results, remaining physical-device checks, and review limits. See [architecture and roadmap](docs/architecture.md), the [API contract](docs/api.md), the [visual direction](docs/visual-direction.md), and the [Rust learning guide](docs/rust-guide.md).

## Run the local infrastructure on Linux

Prerequisites: Docker Compose v2+, OpenSSL, Rust 1.96+ with rustfmt and Clippy. Run from the project root. For a new installation, generate **local-only** keys once and reuse them with the same Compose volumes. When the containers already exist, skip this block and load their existing credentials below. Keep all values outside Git. The initial development user owns its local database so SQLx integration tests can create isolated test databases.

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

If this checkout's Compose containers are already initialized, **reuse their credentials**, rather than generating a new set for the existing volumes. With the default `dateapp` container names, load them into your shell without printing their values:

```bash
read_container_env() {
  docker inspect --format '{{range .Config.Env}}{{println .}}{{end}}' "$1" |
    awk -F= -v key="$2" '$1 == key {sub(/^[^=]*=/, ""); print; exit}'
}
export POSTGRES_PASSWORD="$(read_container_env dateapp-postgres-1 POSTGRES_PASSWORD)"
export GARAGE_RPC_SECRET="$(read_container_env dateapp-garage-1 GARAGE_RPC_SECRET)"
export GARAGE_DEFAULT_ACCESS_KEY="$(read_container_env dateapp-garage-1 GARAGE_DEFAULT_ACCESS_KEY)"
export GARAGE_DEFAULT_SECRET_KEY="$(read_container_env dateapp-garage-1 GARAGE_DEFAULT_SECRET_KEY)"
export DATABASE_URL="postgres://dateapp:${POSTGRES_PASSWORD}@127.0.0.1:15432/dateapp"
export S3_ACCESS_KEY_ID="$GARAGE_DEFAULT_ACCESS_KEY"
export S3_SECRET_ACCESS_KEY="$GARAGE_DEFAULT_SECRET_KEY"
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

### Try the two-person flow

1. Open the app on each Android target. Create separate test accounts and sign in.
2. On Home, choose **Generate invitation** on one device and **Accept invitation** on the other. Refresh Home if the change has not appeared, then set the anniversary.
3. Take or pick a test image, review it, and tap **Send to partner**. Open Gallery or Home on the other device.
4. Open Map. Read the sharing prompt, grant foreground location permission and wait for a fix. On an emulator, use its **Extended controls → Location** to set a synthetic position. Check freshness and distance when both have opted in.
5. Disable location on one device and verify the point disappears on the other. Sign out on both from Profile.

To exercise the real API without devices, run `python3 scripts/demo.py` from the project root while the backend is running. It generates two disposable `example.test` accounts, uses an explicitly synthetic JPEG and coordinates, checks the main HTTP journey, and deletes its accounts. The WebSocket recipient and expiry cases have separate automated Rust tests. Never use real personal data for the demo.

Location is off by default. Location sharing is active only while the Android app is in the foreground and the user has allowed it. On Android, DateAPP uses the system location provider; the device's location service and foreground permission are required, but Google's optional Location Accuracy setting is not. Set `LOCATION_TTL_SECONDS` (1–86400; default 900) for shorter development runs. The map uses bundled [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/) land boundaries; there is no tile server, address lookup, or street-level detail, and no map provider receives viewport requests. Background location remains out of scope.

Do not use the development HTTP setup for personal photos or coordinates outside an isolated local test. The eventual release requires HTTPS and WSS. Nothing here deploys to a remote service.
