# Local validation ledger

This ledger distinguishes observed evidence from planned checks. No physical device, public deploy, or production data was used.

| Slice | Observed evidence |
|---|---|
| Environment | CachyOS Linux x86-64; Git 2.56.1; Rust/Cargo stable 1.96.0; Docker 29.10.1 and Compose 5.8.1. Shared host ports 5432 and 8080 were occupied. Ports 3000, 15432 and 19000 had no listeners at inspection time. |
| Android | `flutter doctor -v` found Flutter 3.50.0, Dart 3.14.0, Android SDK 36.0.0 with platform android-37.0, accepted licenses, two ADB binaries, and no connected Android device. `flutter emulators` listed Pixel 6 and Medium Phone API 37. Chrome missing; not an Android requirement. |
| Repository isolation | Git originally resolved to an ancestor with staged Rust exercise changes. `git init --initial-branch=feat/private-couple-mvp .` created a separate Git root at DateAPP. |
| Dependency reconnaissance | Direct HTTPS queries to crates.io and pub.dev returned supported version and runtime constraints. The configured Google Search tool was unavailable due to its account policy; official registries and Garage documentation were used. Compile and Android build are separate checks. |
| Explorer | The configured worker could not register after the local Git identity changed. No child work was started. |

## Check matrix still to run

- Run real database and S3 processes and verify read/write under development credentials and denial without credentials.
- Run Rust formatting, Clippy, unit and integration tests; run Dart formatting, Flutter analysis, widget tests, and Android build.
- Verify the two-user journey and run isolation checks with a second unrelated couple.
- Check location expiry, foreground lifecycle, explicit opt-out, permissions, unlink revocation, and full logout.
