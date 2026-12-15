# DateAPP: private by default, one deployable backend

DateAPP is a foreground-first Android app for two people at a time. Multiple couples share the process and database, not each other's data. This is the MVP design; consult [validation](validation.md) for observed status, and [API](api.md) for the proposed wire contract.

```mermaid
flowchart LR
    A[Flutter: Android first] -->|HTTPS JSON and protected image bytes| B[Axum modular monolith]
    B -->|WebSocket: invalidate only| A
    B -->|SQLx transactions| P[(PostgreSQL)]
    B -->|Signed private S3 requests| S[(Garage local)]
    B --> E[In-process event channel]
    E -. Future integration .-> F[FCM adapter]
```

## Decisions and boundaries

| Decision | Reason |
|---|---|
| Axum handlers parse input, services own rules, SQLx owns persistence | Add a repository file only when a module has queries worth separating. Avoid generic repositories and dependency injection frameworks. |
| Opaque access and refresh secrets | Generate each from 256 OS-random bits, persist SHA-256 digests only, and look up the active session each request. No JWT revocation lag. Access lasts 15 minutes; a rotated refresh secret has a 30-day absolute session deadline. Each rotation invalidates the previous access and refresh values atomically. The client serializes refresh requests within a sign-in lifetime and discards stale responses and retries when that lifetime ends, even when the same account signs in again. Treat a lost rotation response as requiring sign-in. |
| Atomic refresh and couple transitions | Use conditional updates and stable lock ordering for two accounts. Membership, consumed invite, and disabled locations change transactionally. |
| Authenticated image bytes instead of presigned download links | Once a couple unlinks, a new request must not retain a reusable URL granting access. Already downloaded data cannot be recalled. |
| Re-encode decoded JPEG/PNG | Cap input, dimensions, and decode allocations; copy no metadata. Object keys are random, never supplied by clients. |
| In-process invalidations, not data on the socket | Recheck session and audience on each event; close expired sessions through a heartbeat. Couple date, profile name, avatar replacement, photo and location changes publish invalidations to the current partner. A new connection starts with `all`, so reconnect or backend restart triggers a full re-fetch from PostgreSQL, and a lagging listener falls back to `all` as well. Mobile refreshes authorized data and shows gallery updates inside the foreground app. The local event boundary can gain an FCM adapter later; there are no device tokens, external messages or push promises. With the current in-process channel, separate backend processes do not share events; see the deployment limits below. |
| Explicit opt-in plus OS permission | No background service or Android background location permission. Turning sharing off deletes the point; expiry limits reads and a periodic purge removes expired rows. The mobile client ignores fixes older than 60 seconds, timestamps more than five seconds ahead of its clock, duplicate or out-of-order fixes, and limits attempts to one per 10 seconds while it is foregrounded. The server still stores `updated_at` as its receipt time; captured-at metadata would require an explicit API change. |
| No external map service by default | Bundle a local map style for plotting actual authorized positions; documented tile providers can add geographic detail but see viewport requests. Enable one knowingly. The initial Natural Earth style offers land and water, not addresses or street detail. |
| Garage 2.6.0 only for local S3 | Single node, durable development volumes, signed requests and no website/admin surface exposed. Production needs managed security, encrypted backups and a tested retention policy. |

Session restore leaves credentials intact on temporary failures when reading the profile; use **Retry** to try again. Before sending a refresh on Android, the app synchronously commits an increased generation floor in its private preferences. The preference and its internal channel carry only a counter, not credentials. A secure-store record must match that floor to be restored (older records without a generation count as zero). This excludes the old credential even when replacing or deleting it fails. Non-Android clients still use a non-secret marker in the secure-store slot; that is not an equivalent native durability guarantee.

Only a known pre-send failure or a rate-limit rejection permits saving the old credential at the new generation, within the same live session. If the process stops before doing that or before saving replacement credentials, sign-in can be required even if the refresh never reached the server. The Android fence relies on the OS reporting a successful synchronous commit; it is not a guarantee against disk failure or app data loss. If refresh is rejected as unauthorized or the client cannot recover the replacement credentials, sign in again. This does not confirm remote revocation.

**Sign out** in Profile is local first, including when offline. The app returns to Welcome, invalidates work from the old session, stops its foreground location and event connections, and clears its secure-store credentials without waiting for a server reply. Android advances the same generation floor without waiting for any secure-store write already in flight. After the floor commits, a stale record cannot be restored even if serialized credential deletion fails. The app warns when local credential cleanup could not be confirmed; restart protection is not guaranteed if the OS cannot commit the fence and the secure-store cleanup also fails.

When the app has a known refresh credential, it makes one logout request. HTTP 204 acknowledges that idempotent request; it does not prove a particular session row was revoked. If no acknowledgement arrives or a pending rotation makes the previous refresh credential uncertain, the app says remote revocation could not be confirmed. It does not keep a credential to retry logout.

### Server authorization and consistency points

| Operation | Point at which the server checks access or commits a change |
|---|---|
| Bearer session | The request's session lookup checks revocation and both expiries before the handler runs. Refresh and logout change the matching session at the commit of a conditional SQL update; expiry and later session checks do not cancel a handler that already passed its check. Live events recheck session and audience before sending event-driven invalidations, which carry no private content. |
| Photo download and avatar read | A separate SQL statement resolves the key only through current couple membership for photos, and owner or current partner for avatars. The Garage read follows that statement without an open SQL transaction or a check at delivery. An already authorized download may complete after unlink or deletion; physical removal may instead make the fetch fail. |
| Photo upload, photo deletion and avatar replacement | A photo upload rechecks and locks the same membership before committing the photo and removing its staged cleanup entry. Avatar upload is scoped to the authenticated owner; replacement and queuing of the old key commit together. Both perform the Garage upload before the SQL transaction. Owned photo deletion checks membership in the deleting statement, and SQL commits the logical deletion and cleanup entry together before attempting Garage cleanup. |
| Location | One SQL statement reads current membership, consent and points fresh at statement start. Writes lock the membership row; point updates also lock and check consent. Disabling consent and deleting the point commit together. A read that obtained a point before opt-out, expiry or unlink may still return it. |
| Unlink | The caller's membership selects the active couple to end. The transaction commits the end of the couple, removal of both memberships and cascading removal of location preferences and points together. Later membership checks cannot reach the old album or the former partner's avatar via that relationship. Unlink does not itself purge historical photos. |
| Account deletion | The request checks its session and verifies the account password before the transaction. Under a user-row lock, the transaction ends any active couple and deletes the account; it cascades to sessions and owned photos (including the avatar), and queues those objects. The commit is the logical deletion point; `204` does not certify object removal. |

These checks are not a single authorization check at response time. They do not cancel every in-flight request or recover data already delivered to a device. No PostgreSQL transaction is held open across a Garage request in these paths.

## Availability and degradation

`GET /health` is a PostgreSQL readiness probe bounded by a two-second timeout. It returns `200 {"status":"ok"}` when the database answers, and `503 {"error":"unavailable"}` when it is unreachable, closed, or its pool cannot provide a connection in time. It intentionally does not probe Garage and stays `200` during an object-store outage. The current local deployment has no process supervisor or load balancer consuming a separate liveness probe, so no extra endpoint is exposed merely by convention.

Events are best-effort invalidations from one backend process: PostgreSQL stores the authoritative state, and clients recover through the `all` frame after reconnect. Changes made while a client is disconnected are not queued; they are fetched again when it reconnects. Multi-instance deployments would need shared fan-out (for example PostgreSQL LISTEN/NOTIFY or a message service) before relying on live updates across processes.

When Garage is unavailable, PostgreSQL-backed flows continue: registration, sign-in, refresh, logout, profile and couple management, location preference and sharing, and WebSocket invalidations. Private media operations degrade explicitly: photo and avatar uploads fail with `503 {"error":"storage_unavailable"}` before the database commits private media, reads of stored objects fail with the same error, and maintenance keeps failed cleanup entries queued for a later pass. A failed upload may leave a staged cleanup entry for an object that was never stored; the normal queue pass acknowledges that absent object later. These failures do not make `/health` unready, and readiness does not claim media availability.

## Entity relationships

```mermaid
erDiagram
    users ||--o{ sessions : owns
    users ||--o| couple_members : active_in
    couples ||--|{ couple_members : contains_two
    users ||--o{ couple_invitations : creates
    couples ||--o{ photos : scopes
    users ||--o{ photos : sends
    couple_members ||--o| location_preferences : can_enable
    couple_members ||--o| locations : shares_latest
```

| Table | Invariants and lifecycle |
|---|---|
| `users`, `sessions` | Random UUID IDs; unique normalized email. Session token digests are separately unique; timestamps bound access and refresh; a user deletion cascades to sessions. |
| `couples`, `couple_members` | Each active user occupies exactly one row at most; two slots per couple enforced by a unique pair and slot check. Join creates both memberships together. Unlink removes both, never reuses an old couple ID and hides historical shared data. |
| `couple_invitations` | Unique code digest, one invite per issuer, expiry and transactional consumption. Possession of a code and a distinct signed-in account are required; invite codes are not bound to a recipient email. |
| `photos`, `object_cleanup` | Owner FK, optional couple scope for profiles, unique private object key, indexed chronological feed. PostgreSQL records upload staging and deletion candidates. Committing an owned photo deletion removes visibility for new reads and queues its object in the same PostgreSQL statement. The maintenance pass retries pending cleanup; a successful HTTP deletion does not confirm that S3 removal or queue acknowledgement completed. |
| `locations`, `location_preferences` | One row per active member per table. Disable and unlink remove coordinates. Coordinate constraints and latest-only updates; reads filter by expiry even before physical purge. |
| `memories`, `notifications`, `device_tokens` | No speculative migration. Extend by couple-scoped memories and a notification adapter once a consumer exists. |

## Technical risks before using real personal data

- The API can read images and coordinates. This is **not end-to-end encrypted**. Password verifiers and session digests are not decryptable credentials. Local storage volumes are not application-encrypted. Limit host access; real use requires HTTPS/WSS, encrypted storage and backups, isolation, monitoring, and retention policies.
- Loopback HTTP is for Linux development with synthetic accounts only. For physical devices prefer `adb reverse`; never publish database or object ports. A production TLS terminator must not put credentials or resource payloads in access logs.
- Authentication controls use account and service-wide fixed windows. These limits suit a private pilot; a production TLS proxy also needs network-aware abuse protection. Registration does not verify email ownership; fresh and duplicate registrations have the same empty response and follow the same hashing path. This does not promise indistinguishable database timing or substitute for verified email ownership.
- Concurrency: exercise racing accepts, refresh, unlink, and opt-out. A committed opt-out stops new authorized reads, not responses already delivered or already in flight.
- Maintenance selects up to 32 eligible cleanup entries per pass, oldest `eligible_at` first (no explicit tie-breaker). A failed Garage deletion other than “not found” leaves its entry queued; an SQL acknowledgement error is reported without object identifiers and does not stop the other selected entries. A later pass can acknowledge an object already absent from Garage. This does not guarantee backlog progress during a sustained outage: if failed entries keep filling the oldest 32 slots, newer entries can wait indefinitely. Verify backlog monitoring and prolonged object-store failure before inviting real users.

## Roadmap

1. Health, database migrations, and local storage; then registration and revocable sessions.
2. Flutter shell and authentication; then link, relationship date, and shared home.
3. Photo upload, private view, gallery and profile picture; then opt-in location, map and invalidations.
4. Validate with PostgreSQL and S3, including two unrelated couples; run Android on emulator and two devices if available.
5. Later: calendar and memories, authenticated push, iOS device tests, and platform-specific opt-in background location only if the battery, retention, and platform restrictions justify it.
