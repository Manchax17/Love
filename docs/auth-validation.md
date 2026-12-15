# DateAPP authentication validation

DateAPP accepts passphrases and provides field-specific feedback without disclosing whether an email is registered. Rust owns enrollment policy; Flutter gives early feedback but never replaces the server checks.

## Previous behavior and observed failures

| Layer | Previous policy or behavior | Consequence |
| --- | --- | --- |
| Flutter `AuthPage._submit` and password validator (`auth_pages.dart`, before this change, lines 90–91 and 163–178) | Flutter returned **“Enter a valid password.”** when empty or under 12 Unicode code points at enrollment. The form validator returned before any HTTP request. No live indicators, upper bound or confirmation. | The reported generic message was **client-side**. A long Unicode password could pass Flutter and then be rejected by the server. |
| Rust `register` (`backend/src/modules/auth/mod.rs`, previously lines 153–178) | Minimum 12 Unicode code points, maximum 128 **UTF-8 bytes**. Invalid password and malformed email both returned 422 `invalid_credentials`. Duplicate returned 409 `email_registered`; creation returned a profile. | The **server** also rejected values that Flutter allowed, without distinguishing the field. Duplicate response disclosed whether an email was in use. |
| Flutter `DateApi` | Generic `safeError` chose by HTTP status; successful registration immediately called login. | Server field details were lost and the extra login could distinguish the registration outcome. |

## Current policy

- New passwords: **15–128 Unicode code points**. A code point is not a UTF-8 byte or a grapheme cluster; for example `🌙` counts as one. Spaces and passphrases are allowed. There is no requirement for digits, uppercase, lowercase or special characters.
- The full value is used exactly as entered: no trimming, truncation or rewriting. Confirmation must match exactly. A small local blocklist rejects known easily guessed **full values**, not words contained in a passphrase. Those checks run on the server without sending secrets to an external service. Not a comprehensive breached-password dataset.
- Salted Argon2id hashing and existing request/login limits remain in place. Existing accounts retain their stored hashes and password bytes; they do not have to meet the new enrollment minimum or blocklist. Credential verification can accept up to 128 code points, including newly valid Unicode passwords above the old byte cap. No migration or account reset.
- Sign-up returns empty `204` for both a new account and a registered address; both go through Argon2id and an insert with conflict ignored. The app gives a neutral response and directs the user to sign in separately. Login errors for unknown accounts and incorrect passwords stay neutral. This removes the direct registration disclosure, not all enumeration: without verified email ownership, someone can still try to register an address with a chosen password and then try to sign in. The endpoint also makes no constant-time database guarantee.
- The form shows the length rules from the start and updates icons plus accessibility labels while typing. Password visibility is user-controlled, matching is specific, autofill and paste are supported, and the field feedback reserves space. Network/5xx messages never display internal responses.

This follows the length, composition, autofill, feedback, and neutral-response guidance of [NIST SP 800-63B-4, Password Verifiers](https://pages.nist.gov/800-63-4/sp800-63b.html#passwordver) and the [OWASP Authentication Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Authentication_Cheat_Sheet.html). It is **not** a claim of full conformance: the blocklist is a starter set, there is no email verification, and NFC normalization was not silently introduced because older hashes verify exact UTF-8 bytes. Real accounts require protected transport as documented in the runbook.

## Request limits and trusted origins

PostgreSQL enforces separate service-wide fixed windows for registration, login, and refresh. Login also has a fixed window per normalized email. These are admission limits, not counters of incorrect passwords: an admitted login attempt counts before password verification, and a valid registration request follows the same hashing path whether or not the account already exists. A rejected limit returns `429 {"error":"rate_limited"}` without `Retry-After`. The service-wide limits protect the pilot from excess work but share capacity across accounts. They do not enforce fairness or bound concurrent Argon2id jobs. Expired counters stop affecting admission, but expired rows are removed as registration and login traffic permits, not on a retention deadline.

The app server does not use request origin for these limits. If a production deployment adds origin-aware limits, prefer enforcing them at the controlled edge using the transport peer address. If forwarding origin to the app server, restrict ingress to authorized proxies, strip or overwrite client-supplied forwarding headers at the edge, and use only origin metadata from the configured trusted hops. Never trust raw `X-Forwarded-For` or other client-controlled headers. Account and service-wide controls still matter behind shared networks. Changing thresholds, storage, or failure behavior requires deployment capacity and product decisions.

## Session rotation and sign-out

A successful refresh replaces both credentials without extending the session’s absolute deadline. Logout revokes only the session whose current refresh secret matches. A well-formed stale secret, a matching secret, and a repeat after revocation all receive the same empty `204`; that response acknowledges processing, not revocation of a session family or cancellation of work already authorized. A separate login to the same account has its own session.

On Android, when sign-out cannot advance the local generation floor, the app tries to overwrite the secure-store record with a marker containing no credentials, even if deletion reported success. This is a fallback, not confirmation of durable cleanup. The app still signs out immediately in memory, warns that it could not confirm local cleanup, and reports server acknowledgement separately. If no persistent protection takes effect, the app cannot guarantee what a fresh process will read. Mocked storage tests verify the app’s response to that uncertainty; they do not establish Android crash or disk behavior.

## Contract and verification surfaces

- Backend: `backend/src/modules/auth/{mod.rs,password_policy.rs}` keeps policy server-side and emits structured field errors. See [API contracts](api.md) for the `password_confirmation` and empty `204` changes. Older enrollment clients must update; existing sign-in wire format is unchanged.
- Flutter: `mobile/lib/features/auth/{auth_pages.dart,auth_validation.dart}` handles validation/feedback; `mobile/lib/core/{date_api.dart,session.dart}` sends the confirmation and no longer automatically signs in on enrollment.
- Regression tests: `backend/tests/accounts.rs` verifies acceptance/rejection through HTTP, legacy login, >128-byte Unicode login/delete and duplicate isolation. `fixtures/registration_passwords.json` is used by Rust and Dart. `mobile/test/auth_registration_test.dart` exercises the form and request; `mobile/test/auth_validation_test.dart` checks the shared password cases and API messages. `scripts/demo.py` uses the new request/response contract.

### Observed results

- **RED, Rust:** the server accepted the 14-character case and returned a profile (`201`) instead of rejecting it; the proposed enrollment contract tests failed as expected. **GREEN:** `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo test --all-features` exited 0 with **15 tests** against isolated PostgreSQL databases and real Garage.
- **RED, Flutter:** the password field rendered the old generic message, and requirements and confirmation were absent. After correcting analyzer lints and the order of releasing the test's accessibility handle, `dart format --output=none --set-exit-if-changed .`, `flutter analyze`, and `flutter test` exited 0 with **10 tests**. The confirmation error was verified without moving the submit action at the tested viewport.
- **Differential against `main`:** two scratch copies with separate SQLx test databases produced identical responses for a legacy account: wrong short and 256-byte Unicode passwords returned the same HTTP `401` and left the profile available; the valid legacy password returned empty `204` and revoked access. Both probes exited 0.
- The existing Android install and running local services were not replaced in this validation. The Python demo's request was updated and its syntax checked; this change was not exercised through a new Android APK or GitHub Actions run.
- Local `develop` contains the coordinated Rust/Flutter contract change `3e5c8cc`. Independent verification and required native review could not attach because the coding session's Git identity predates DateAPP's separate root. No push or merge was performed. Open a new session rooted at DateAPP to finish review before publishing `develop`.
