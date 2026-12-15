# DateAPP API contracts

The table is the implementation target. The running server serves the implemented OpenAPI operations at `/openapi.json`. Opaque bearer access tokens go in the `Authorization` header, never in query parameters. UUIDs are JSON strings, timestamps are UTC RFC 3339, and dates are `YYYY-MM-DD`.

| Method and path | Contract |
|---|---|
| `GET /health` | `200 {"status":"ok"}` when PostgreSQL responds within two seconds, `503 {"error":"unavailable"}` otherwise. It does not probe object storage. No infrastructure details. |
| `POST /v1/auth/register` | `{email,password,password_confirmation,display_name}` → empty `204` both for a newly enrolled account and an already registered email. Submit login separately; registration does not reveal account existence. |
| `POST /v1/auth/login` | `{email,password}` → `200 {access_token,refresh_token,expires_in}`. |
| `POST /v1/auth/refresh` | `{refresh_token}` → rotate it and return the same token envelope. |
| `POST /v1/auth/logout` | `{refresh_token}` → `204`, revoke the session even when the access token expires. |
| `GET`, `PATCH`, `DELETE /v1/me` | Read, update `{display_name}`, or erase the authenticated account after confirming `{password}`. |
| `POST /v1/couple/invitations` | Generate a case-sensitive, single-use invitation valid for 15 minutes → `201 {code,expires_at}`. A new code replaces the caller's previous one. |
| `POST /v1/couple/accept` | Accept explicitly with `{code}` to create both memberships. Expired or consumed codes return `404`. One account cannot accept its own code or join another active couple. |
| `GET`, `PATCH`, `DELETE /v1/couple` | Read `{id,started_on,days_together,partner:{id,display_name}}`; set `{started_on}` (no future date); or unlink both accounts. Without an active couple return `404`. Partner email is never included. |
| `POST`, `GET /v1/photos` | Upload a JPEG or PNG binary body (8 MiB, max 4096 px per axis, re-encoded JPEG). List `{items:[{id,owner_id,created_at}],next_before}` descending, up to 30. Pass `?before=<encoded cursor>` for the next page or `?received=true` to omit your own uploads. |
| `GET`, `DELETE /v1/photos/{id}` | Download JPEG bytes without caching, or remove an owned photo. An empty `204` confirms the logical deletion, not physical removal from private object storage. Other couples receive `404`. |
| `PUT /v1/me/avatar`, `GET /v1/users/{id}/avatar` | Upload a private profile image; read only the caller's or current partner's image. |
| `GET /v1/location` | `{enabled,partner_enabled,own,partner,distance_m}` for the authenticated couple. Nullable points contain `{latitude,longitude,updated_at,expires_at}`; expired or disabled points are omitted as `null`. Distance exists only if both points are fresh. |
| `PUT /v1/location/preference` | `{enabled:bool}`; opting out invalidates the last point. |
| `PUT /v1/location` | `{latitude,longitude}` → replace latest point; requires consent and an active couple. |
| `GET /v1/events` (WebSocket) | Bearer authentication at upgrade and before each event, plus periodic expiry checks. A frame such as `{"type":"invalidate","resource":"location"}` instructs the client to re-fetch; no coordinates, user IDs, or photos travel in a frame. `all`, `couple`, `photos` and `location` are the current resource keys. |

Registration accepts 15–128 Unicode code points, preserves spaces, requires an exact confirmation, and rejects a small local blocklist of commonly guessed full values. A `422` has one of `invalid_display_name`, `invalid_email`, `password_too_short`, `password_too_long`, `password_blocklisted`, or `password_confirmation_mismatch`. Existing passwords do not need to meet the new enrollment minimum. Login allows five attempts per normalized account per minute, including incorrect attempts, plus a service-wide limit. Unauthorized login does not distinguish an unknown account from a wrong password. Login and refresh return secrets once and are not cacheable. Use the latest refresh secret for logout; the same logout request is safe to repeat.

Errors use `{"error":"<stable_code>"}` except protocol errors deliberately handled by framework extractors. Prefer `401` for invalid or expired credentials, `404` to avoid leaking someone else's resource, `409` for membership conflicts, `422` for invalid domain input, and `429` for throttled operations.
