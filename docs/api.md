# DateAPP API contracts

The table is the implementation target. The running server serves the implemented OpenAPI operations at `/openapi.json`. Opaque bearer access tokens go in the `Authorization` header, never in query parameters. UUIDs are JSON strings, timestamps are UTC RFC 3339, and dates are `YYYY-MM-DD`.

| Method and path | Contract |
|---|---|
| `GET /health` | `200 {"status":"ok"}` when PostgreSQL responds, `503 {"error":"unavailable"}` otherwise. No infrastructure details. |
| `POST /v1/auth/register` | `{email,password,display_name}` → `201 {id,email,display_name}`. |
| `POST /v1/auth/login` | `{email,password}` → `200 {access_token,refresh_token,expires_in}`. |
| `POST /v1/auth/refresh` | `{refresh_token}` → rotate it and return the same token envelope. |
| `POST /v1/auth/logout` | `{refresh_token}` → `204`, revoke the session even when the access token expires. |
| `GET`, `PATCH`, `DELETE /v1/me` | Read, update `{display_name}`, or erase the authenticated account. |
| `POST /v1/couple/invitations` | Generate a short-lived single-use invitation → `{code,expires_at}`. |
| `POST /v1/couple/accept` | Accept explicitly with `{code}` to create both memberships. |
| `GET`, `PATCH`, `DELETE /v1/couple` | Read partner/profile and date; set `{started_on}`; or unlink both accounts. |
| `POST`, `GET /v1/photos` | Upload a JPEG or PNG binary body; list a descending page of metadata. |
| `GET`, `DELETE /v1/photos/{id}` | Download JPEG bytes without caching, or remove an owned photo. Other couples receive `404`. |
| `PUT /v1/me/avatar`, `GET /v1/users/{id}/avatar` | Upload a private profile image; read only the caller's or current partner's image. |
| `GET /v1/location` | Return own opt-in state and unexpired shared points for the authenticated couple. |
| `PUT /v1/location/preference` | `{enabled:bool}`; opting out invalidates the last point. |
| `PUT /v1/location` | `{latitude,longitude}` → replace latest point; requires consent and an active couple. |
| `GET /v1/events` (WebSocket) | Bearer authentication at upgrade; events carry invalidation keys, not photos or coordinates. |

Errors use `{"error":"<stable_code>"}` except protocol errors deliberately handled by framework extractors. Prefer `401` for invalid or expired credentials, `404` to avoid leaking someone else's resource, `409` for membership conflicts, `422` for invalid domain input, and `429` for throttled operations.
