# Spec: REST API and auth (protocol-rest-auth)

Scope: every `/api/*` route the React web client (`web/src`) calls, cross-checked
against the Axum handlers in `backend/api/src`, plus what a native Rust client
must send to use the existing cookie auth today. No UI layout in this file;
German strings appear only where the REST/auth flow produces them.

Conventions in this file

- Paths are relative to the API origin. The web client prefixes every call with
  `API_BASE = "/api"` (`web/src/api/client.ts`). In the web code `api("/servers")` means
  `GET /api/servers`. This spec always writes the full `/api/...` path.
- `uuid` = lower-case hyphenated UUID string (serde `uuid` default).
- `ts` = RFC 3339 UTC timestamp as chrono serialises `DateTime<Utc>`:
  `2026-11-05T10:20:30.123456Z` (Z suffix, fractional seconds as stored,
  Postgres keeps microseconds). Exception: the `before`/`after` strings of the
  message-context route use `to_rfc3339()` = `+00:00` offset
  (`backend/api/src/messages/workflows.rs:536-539`).
- "nullable" = key always present, value may be `null` (Rust `Option<T>` without
  `skip_serializing_if`). "optional" = key may be absent (`skip_serializing_if`).
- `Body<T>` (`backend/api/src/json.rs:1-50`) = request needs
  `Content-Type: application/json`; missing type, bad syntax, wrong shape or
  read error all map to `400 bad_request` (never 422). Request body fields with
  `#[serde(default)]` may be omitted.
- Path UUIDs that fail to parse answer `404 not_found`, not 400
  (`backend/api/src/path.rs:1-36`).
- The server is the authority for all validation; the web mirrors the rules
  (`web/src/auth/rules.ts`, `web/src/servers/rules.ts`, `web/src/messages/rules.ts`)
  to show errors before a round-trip. The native client should mirror them too
  (constants listed per endpoint).

---

## 1. Transport, headers, cookies, CSRF

### 1.1 Router layout (`backend/api/src/lib.rs:47-77`)

| Layer (outer → inner) | Applies to | Effect |
|---|---|---|
| `hsts` | everything | With `API_COOKIE_SECURE=true` adds `Strict-Transport-Security: max-age=31536000` (`lib.rs:80-101`) |
| `metrics::track`, `TraceLayer` | everything | logging only |
| `limits::gate` | `/api/*`, non-safe methods only | rate limits (§1.6), runs **before** CSRF |
| `csrf::require` | `/api/*`, non-safe methods only | CSRF check (§1.4) |
| `bots::authenticate` (v0.32, GEL-292) | everything, first of all | `Authorization: Bot <token>` opens the routes of `bot-api.md` to a bot and answers `403 forbidden` on every other; no CSRF token. Requests without such a header pass unchanged |
| `webhooks` (v0.32, GEL-337) | `POST /api/webhooks/{id}/{token}` only | outside `limits::gate` and `csrf::require`: the token in the path is the sign-in, no cookie is read, and the route counts its own limits (§1.6). The request log leaves the token out |
| handlers | `/api/*` | — |
| outside `/api` | `/health`, `/ready`, `/metrics`, `/ws` | no CSRF, no rate gate. `/ws` = GET upgrade with session cookie (`gateway/mod.rs:43-73`) |

Safe methods = `GET`, `HEAD`, `OPTIONS` (`csrf.rs:35-37`, `limits.rs:433-435`).

### 1.2 What the web client sends on every request (`web/src/api/client.ts:605-644`)

| Item | Value |
|---|---|
| URL | `${API_BASE}${path}` (same origin as the page) |
| `Accept` | `application/json` (always) |
| `Content-Type` | `application/json` when a JSON body is present; for a `Blob` body (avatar, banner, server icon) the blob's type, fallback `application/octet-stream` |
| `X-Gelabber-Knows` | `forums` (v0.32, GEL-272), always: without it the server leaves forums, posts and what is in them out of every answer (§6.6; remove in v0.33) |
| `X-CSRF-Token` | in-memory token, on every method except `GET` (only when a token is known) |
| credentials | `same-origin` → browser attaches `gelabber_session` and `gelabber_csrf` cookies |
| body | `JSON.stringify(body)` or raw Blob; no body when `body === undefined` |
| timeout | `REQUEST_TIMEOUT_MS = 10_000` per request (`client.ts:69`), via `AbortSignal.timeout`; uploads to the presigned URL use 120 000 ms (`web/src/messages/api.ts:64`) |
| Browser-added | `Origin` (on non-GET), `Sec-Fetch-Site: same-origin`, `Accept-Language` (used by GIF locale, §12) |

Response handling (`client.ts:591-604, 646-671`):

- Every response's `Date` header updates a clock offset; `serverNow() = Date.now() - (localNow - Date)`; second precision. Used for mute countdowns etc.
- Body read as text; empty or non-JSON → `null`.
- Any successful JSON body that contains a string `csrf_token` replaces the in-memory token (`rememberCsrf`, `client.ts:646-655`).
- Non-2xx → `ApiError(code, status, message, fields, retryAfter)` where `code` is the envelope's `error` if it is one of the known codes (§1.5), else `"internal"`. Fetch failure → code `"network"` (status 0); timeout → code `"timeout"` (status 0); caller abort → re-thrown `AbortError`.
- Default TanStack Query policy (`web/src/queryClient.ts:10-14`): mutations never retried; queries use the library default (3 retries, exponential backoff 1 s, 2 s, 4 s; refetch on window focus), with per-query overrides: server detail / DM / profile do not retry `not_found`/`forbidden` and retry at most 2 times (`web/src/servers/queries.ts:95-101`). Stale times: servers & DMs 60 000 ms (`servers/queries.ts:57`, `dms/queries.ts:36`), messages 30 000 ms (`messages/queries.ts:81`), profile cards 15 000 ms (`profile/queries.ts:19`), notification settings and notification privacy 60 000 ms (`messages/notificationSettings.ts:65`, `messages/notificationPrivacy.ts:42`; privacy does not retry a `404` = old server without the route), read state (`GET /api/messages/unread`) 15 000 ms with `retry: false` and no refetch on window focus (`messages/readState.ts:96-99`), `/api/auth/mail` and `/api/gifs` `Infinity` (`auth/mail.ts:21-22` with `retry: false`, `gifs/queries.ts:15`). Search and context queries use `staleTime: 0`.

### 1.3 Cookies (`backend/api/src/cookies.rs`, `auth/mod.rs:49-51, 325-379, 577-579`)

| Cookie | Value | Attributes | Set by | Cleared by |
|---|---|---|---|---|
| `gelabber_session` | 64 lower-case hex chars (32 random bytes, `token.rs:9-13`). Server stores only SHA-256. | `Path=/; Max-Age=34560000; HttpOnly; SameSite=Lax` + `; Secure` when `API_COOKIE_SECURE=true` (v0.15: 400 days whatever the session settings; before, `Max-Age` was the absolute TTL) | login, register (no mail), change-password, verify-email, password-reset confirm; v0.10: the web callback, `oidc/complete` and `oidc/desktop/exchange` (§2.3); v0.15: any response to a request that renewed the session, with the same value (GEL-83) | logout, register-with-mail (`Max-Age=0`, empty value) |
| `gelabber_parked_1` … `gelabber_parked_4` (v0.22, GEL-281) | a session token like `gelabber_session`'s: an account signed in on this browser but not in use (§2.6) | as `gelabber_session` | `POST /api/auth/accounts/add`, `POST /api/auth/accounts/switch` | `accounts/switch` (the slot it empties), `accounts/logout`, `GET /api/auth/accounts` (a slot whose session is gone or holds an account already listed) |
| `gelabber_csrf` | 64 hex chars | `Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax` (+`Secure`) | `GET /api/auth/session` when the browser has none or an invalid one; **rotated** by every sign-in/sign-out response above | never cleared, only replaced |
| `gelabber_oidc` (v0.10) | 64 hex chars; the server stores only its SHA-256 in the flow | `Path=/api/auth/oidc; Max-Age=1800; HttpOnly; SameSite=Lax` (+`Secure`) | `POST /api/auth/oidc/{provider}/start` without `desktop` (§2.3) | every web callback answer except the redirect to the name step, and `oidc/complete` of a web result (`Max-Age=0`, same path) |

Exact header text: `gelabber_session=<tok>; Path=/; Max-Age=34560000; HttpOnly; SameSite=Lax[; Secure]` (`cookies.rs:71-80`); a clear is `gelabber_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax[; Secure]` (`cookies.rs:62-64`, test `cookies.rs:149-155`). The CSRF cookie `Max-Age` is `365*24*3600 = 31536000` (`auth/mod.rs:51`). The "valid" check for an existing CSRF cookie is `len == 64 && all ASCII hex digits` (upper-case accepted; `token.rs:16-20`). Cookie parsing on the server: first occurrence of the name in any `Cookie` header wins; exact name match (`cookies.rs:13-24`).

Session lifetimes (`config.rs:80-81, 113-118`; `auth/session.rs:72-141`):

| Setting | Env | Default |
|---|---|---|
| Absolute TTL (row upper bound for renewals) | `API_SESSION_TTL_HOURS` | none (v0.15, GEL-83; 720 h before): a session in use never ends on a schedule |
| Idle window (sliding) | `API_SESSION_IDLE_HOURS` | 336 h (14 days), `min(336 h, TTL)` with a TTL set; an explicit value > TTL is a startup error |
| Renewal step | — | `min(idle/12, 1 h)`: the row's `expires_at` is pushed to `now+idle` (and no further than `created_at+ttl` with a TTL set) on any authenticated request once it would move by ≥ that step; such a response sends the session cookie again (§1.3) |
| Voice seat hold (v0.15) | — | while a gateway socket of the session holds a voice seat, the row's `expires_at` is kept at least 60 s ahead (moved to `now+120 s`), past the idle window and the TTL alike; the session ends at most 120 s after the call is left |

Any authenticated request (REST or `/ws` upgrade) renews the session; no explicit refresh call exists. An expired/revoked session answers `401 unauthenticated` on routes that need a user; `GET /api/auth/session` answers `user: null`. A client learns why its session ended from the gateway's close frame (`docs/native/protocol-gateway.md` §1.5); a 401 without one means it expired.

### 1.4 CSRF rule (`backend/api/src/csrf.rs:26-59`)

For every `POST/PUT/PATCH/DELETE` under `/api`:

1. If header `Sec-Fetch-Site` equals `cross-site` (case-insensitive) → `403 csrf_invalid`. Absent header passes.
2. Cookie `gelabber_csrf` must be present, else `403 csrf_invalid`.
3. Header `X-CSRF-Token` must be present and valid ASCII, else `403 csrf_invalid`.
4. Cookie value non-empty and constant-time equal to the header → pass. Otherwise `403 csrf_invalid`.

Not checked: `Origin`, `Referer`, `Host`, the token's format (any non-empty equal pair passes the check itself; only `/api/auth/session` re-mints a cookie that is not 64 hex).

This applies to **login and register too**: an anonymous client must first call `GET /api/auth/session` to receive the CSRF cookie + token.

Web retry on CSRF failure (`client.ts:498-563`): when a non-GET answers `403` with `error: "csrf_invalid"`, the client does `GET /api/auth/session`, and if that answer is a valid session payload (`user` null or object with non-empty `id`,`email`,`name`; `csrf_token` non-empty string) it adopts the new token and resends the original request **once**. A second failure is surfaced. For non-auth mutations the retry is aborted (`AbortError`, "The session changed. Try again.") if the bootstrap reveals a different user id than the one that started the mutation.

### 1.5 Error envelope (`backend/api/src/error.rs`)

```json
{"error":"validation_failed","message":"Some fields are invalid.","fields":{"email":"invalid"},"retry_after":12}
```

| Field | Type | Presence |
|---|---|---|
| `error` | string code (table below) | always |
| `message` | English fallback string | always |
| `fields` | object `{field: field_code}` | only when non-empty (`skip_serializing_if = BTreeMap::is_empty`) |
| `retry_after` | integer seconds | only for `rate_limited` and `upstream_quota`, where the same value is also sent as `Retry-After` header; and (v0.10) for `join_request_declined`, (v0.11) `friend_request_declined`, (v0.22) `username_change_limit`, in the body only |
| `servers` | `[{id, name, member_count}]` | only for `owns_servers` (v0.10, §3.4) |
| `request_id` | string, 16 lowercase hex characters | (v0.17) only on 5xx answers; the same id is in the `x-request-id` header and in the API's log lines for the request |

Every answer of the API (v0.17) carries its request's id in the `x-request-id` header; the API makes the id itself and ignores an `x-request-id` the client sends. A 5xx answer that is not an `ApiError` (`/ready`'s 503, a draining `/ws`) has the header only. Clients show the id as the error's reference (`web/src/auth/rules.ts` `shownReference`, desktop `rules.rs` `shown_reference`) where the code has no sentence of its own, so `upstream_unavailable`, `upstream_quota` and `oidc_unavailable` keep theirs. A server before v0.17 sends neither.

| `error` | HTTP | `message` (server, English) | German UI text (`web/src/auth/rules.ts:369-413`) |
|---|---|---|---|
| `validation_failed` | 422 | Some fields are invalid. | Bitte die markierten Felder prüfen. |
| `bad_request` | 400 | Request body could not be read. | Da ist etwas schiefgelaufen. Bitte noch einmal versuchen. |
| `unauthenticated` | 401 | Sign in required. | Bitte melde dich erneut an. |
| `invalid_credentials` | 401 | E-mail or password is wrong. | E-Mail oder Passwort ist falsch. |
| `csrf_invalid` | 403 | Missing or invalid CSRF token. | Sicherheits-Token abgelaufen. Bitte noch einmal versuchen. |
| `insecure_transport` | 403 | Sign-in needs HTTPS. Open the app over https:// (or http://localhost on this machine). | Anmelden geht nur über eine verschlüsselte Verbindung. Öffne Gelabber mit https:// (oder auf diesem Rechner über http://localhost). |
| `forbidden` | 403 | per call site, e.g. `You need the manage_server permission.` (`servers/membership.rs:64-75`) | Dafür fehlt dir die Berechtigung. |
| `not_found` | 404 | Not found. | Das gibt es nicht (mehr). |
| `email_taken` | 409 | This e-mail address is already registered. (also `fields.email = "taken"`) | Diese E-Mail-Adresse ist schon registriert. |
| `email_unverified` | 403 | Confirm your e-mail address first. We sent you a new link. | Bitte bestätige zuerst deine E-Mail-Adresse. Wir haben dir gerade einen neuen Link geschickt. |
| `token_invalid` | 410 | This link has expired or has already been used. | Dieser Link ist abgelaufen oder wurde schon benutzt. |
| `theme_conflict` | 409 | Themes changed on another device. Reload and try again. | Auf einem anderen Gerät geändert. Bitte erneut versuchen. |
| `invite_invalid` | 410 | This invite link has expired or been used up. | Diese Einladung ist abgelaufen oder aufgebraucht. |
| `template_invalid` | 410 | This template link does not work. | Dieser Vorlagenlink funktioniert nicht. |
| `banned` | 403 | You are banned from this server. | Du bist auf diesem Server gesperrt. |
| `rate_limited` | 429 | Too many requests. Try again in a moment. | Zu viele Anfragen. Bitte kurz warten und noch einmal versuchen. |
| `quota_exceeded` | 429 | Daily upload quota reached. | Tageslimit für Uploads erreicht. |
| `upstream_unavailable` | 502 | The GIF service did not answer. Try again in a moment. | Der GIF-Dienst antwortet gerade nicht. Bitte gleich noch einmal versuchen. |
| `upstream_quota` | 503 | This server has used up its GIF requests for now. Try again later. | Dieser Server hat sein GIF-Kontingent gerade aufgebraucht. Bitte später noch einmal versuchen. |
| `internal` | 500 | Something went wrong on our side. | Da ist etwas schiefgelaufen. Bitte noch einmal versuchen. |
| `account_disabled` | 403 | This account has been disabled. | v0.10: catalog `auth` `error.accountDisabled` |
| `account_deactivated` | 403 | This account is deactivated. / v0.22 (GEL-291): This account is scheduled for deletion. (then also `until`: ts, when it is deleted) | v0.22 (GEL-287, §3.4): the sign-in page offers "Restore account", which sends the sign-in again with `"restore": true` |
| `peer_deleted` | 409 | This account was deleted. | v0.22 (GEL-291, §3.4): writing or reacting in a DM whose other person deleted their account |
| `user_deactivated` | 409 | This account is deactivated. | v0.22 (GEL-287): opening a DM, a friend request or a server transfer to a deactivated account; `auth` `error.userDeactivated` |
| `invitation_required` | 403 | Registration needs an invitation. (also `fields.invitation = "required"`) | v0.10: `auth` `error.invitationRequired` |
| `invitation_invalid` | 410 | This invitation is unknown, expired or already used. (also `fields.invitation = "invalid"`) | v0.10: `auth` `error.invitationInvalid` |
| `server_blocked` | 403 | This server has been blocked by the operator. | v0.10: `auth` `error.serverBlocked` |
| `oidc_unavailable` | 502 | The sign-in provider did not answer. Try again in a moment. | v0.10: `auth` `error.oidcUnavailable` |
| `oidc_email_unverified` | 403 | The provider has not verified this e-mail address. | v0.10: `auth` `error.oidcEmailUnverified` |
| `oidc_account_unverified` | 409 | An account with this address exists but was never confirmed. Sign in with its password and connect the provider there. | v0.10: `auth` `error.oidcAccountUnverified` |
| `identity_taken` | 409 | This provider account is already connected to an account. | v0.10: `auth` `error.identityTaken` |
| `password_required` | 409 | Set a password before disconnecting the last sign-in method. | v0.10: `auth` `error.passwordRequired` |
| `reauth_required` | 403 | Sign in again to confirm it is you. | v0.10: `auth` `error.reauthRequired` |
| `oidc_wrong_origin` | 409 | Open this instance at its public address to sign in. | v0.10: `auth` `error.oidcWrongOrigin` |
| `session_changed` | 409 | You signed in to another account meanwhile. Try again. | v0.10: `auth` `error.sessionChanged` |
| `join_request_required` | 409 | This server takes requests to join. | v0.10: `auth` `error.joinRequestRequired`; from v0.30 also an invite join where new members need approval (§4.4) |
| `join_request_declined` | 409 | Your request to join was not accepted. You can ask again later. (also `retry_after`: seconds until the cooldown ends) | v0.10: `auth` `error.joinRequestDeclined`, or `error.joinRequestDeclinedUntil` with the date |
| `join_requests_full` | 409 | Too many open requests to join. Try again later. | v0.10: `auth` `error.joinRequestsFull` |
| `already_member` | 409 | You are already a member of this server. | v0.10: `auth` `error.alreadyMember` |
| `owns_servers` | 409 | Transfer or delete your servers first. (also `servers: [{id, name, member_count}]`, §3.4) | v0.10: the delete-account dialog lists the servers |
| `export_pending` | 409 | Your data export is still being built. | v0.10: standard inline error |
| `dm_not_allowed` | 403 | You can message friends and people you share a server with. Send a friend request instead. | v0.11 (#563, §5): `auth` `error.dmNotAllowed` |
| `message_request_pending` | 403 | Accept the message request to reply. | v0.11: `auth` `error.messageRequestPending` |
| `message_request_limit` | 409 | Wait until your message request is accepted to send more. | v0.11: `auth` `error.messageRequestLimit` |
| `already_friends` | 409 | You are already friends. | v0.11: `auth` `error.alreadyFriends` |
| `friend_request_declined` | 409 | You can send a new friend request later. (also `retry_after`: seconds until the cooldown ends, body only) | v0.11: `auth` `error.friendRequestDeclined` |
| `username_change_limit` | 409 | You can change your username again later. (also `retry_after`: seconds until then, body only) | v0.22 (GEL-269, §3.1a): `auth` `error.usernameChangeLimitUntil`, shown at the username field |
| `friend_requests_full` | 409 | Too many open friend requests. Wait for some answers first. | v0.11: `auth` `error.friendRequestsFull` |
| `blocked` | 403 | You blocked this person. Unblock them to write. | v0.11 (#565, §5.4): `auth` `error.blocked` |
| `dm_closed` | 403 | You can't send messages in this conversation. | v0.11: `auth` `error.dmClosed`; since v0.12 (#619) only for an edit of a message the blocker has seen; no longer sent since v0.13 (GEL-21). Clients keep the code for older servers |
| `blocks_full` | 409 | You already block as many people as you can. | v0.11: `auth` `error.blocksFull` |
| `gif_favourites_full` | 409 | You already have 100 favourite GIFs. Remove one first. | v0.23: `auth` `error.gifFavouritesFull` |
| `scheduled_full` | 409 | You already have 25 scheduled messages. Send or delete one first. | v0.23 (§6.3a): `chat` `error.scheduledFull` |
| `post_closed` | 409 | This post is closed and takes no replies. | v0.32 (§6.6) |
| `forum_tags_full` | 409 | This forum already has 20 tags. Delete one first. | v0.32 (§6.6) |
| `pins_full` | 409 | This channel already has 50 pinned messages. Unpin one first. | v0.24 (§6.3b): `chat` `error.pinsFull` |
| `bookmarks_full` | 409 | You can save up to 500 messages. Remove some first. | v0.24 (§6.3c): `chat` `error.bookmarksFull` |
| `events_full` | 409 | This server already has 100 planned events. Cancel one first. | v0.32 (§4.9): `servers` `error.eventsFull` |
| `accounts_full` | 409 | As many accounts as allowed are signed in here. | v0.22 (GEL-281, §2.6): `shell` `accounts.full` |
| `update_required` | 426 | v0.15 (GEL-419): the desktop app is older than the server supports (§2.4); `message` is in the request's `Accept-Language` (`de` without one), since older apps show it as it is: "Diese Version der Gelabber-App ist zu alt für diesen Server. Bitte lade die neue Version herunter." / "This version of the Gelabber app is too old for this server. Please download the new version." | The app shows one notice "Update nötig" with the download link in place of its pages |
| `role_hierarchy` | 403 | This role or member is ranked at or above your highest role. | v0.19 (GEL-317, §4.2a): `auth` `error.roleHierarchy` |
| `permission_not_held` | 403 | You can only grant permissions you hold. | v0.19 (GEL-317, §4.2a): `auth` `error.permissionNotHeld` |
| `bots_full` | 409 | This server already has 10 bots. Delete one first. | v0.32 (GEL-292, §4.11): `auth` `error.botsFull` |
| `webhooks_full` | 409 | A channel can have 10 webhooks and a server 50. Delete one first. | v0.32 (GEL-337, §4.12): `auth` `error.webhooksFull` |
| `too_large` | 413 | says what is too long | v0.32 (GEL-337): only `POST /api/webhooks/{id}/{token}`, never to a client |
| `own_manage_server` | 403 | You cannot take manage_server away from yourself. | v0.19 (GEL-317, §4.2a): `auth` `error.ownManageServer` |
| `timed_out` | 403 | You have a timeout in this server. (also `until`: when it ends, RFC 3339) | v0.20 (GEL-113, §4.3): sending, editing, uploading, reacting and the media ticket in a server where the caller has a timeout. Clients show "Du hast eine Auszeit bis {Zeit}." |
| `waiting_period` | 403 | You can write in this server soon. (also `until`: when it ends, RFC 3339) | v0.20 (GEL-157, §4.3): sending, editing, uploading, reacting and the media ticket in a server where the caller waits as a new member. `timed_out` wins while a timeout runs too |
| `rules_not_accepted` | 403 | Accept the rules of this server to take part. | v0.30 (GEL-160, §4.3): as `waiting_period`, where the caller has not accepted the server's rules. `timed_out` wins over it, it wins over `waiting_period` |
| `joins_paused` | 403 | This server is not accepting new members right now. | v0.20 (GEL-157, §4.3): an invite's preview and join, a directory join, a request to join and accepting one while a moderator paused joins |
| `dms_paused` | 403 | New direct messages are paused right now. | v0.20 (GEL-157, §5.1): opening a DM, and the sender writing or reacting in their own pending request, when the two are no friends and share only servers whose pause covers DMs |
| `two_factor_on` | 409 | Two-factor sign-in is already on. | v0.22 (GEL-258, §2.5): `auth` `error.twoFactorOn` |
| `passkey_rejected` | 401 | This passkey belongs to no account here or was removed. | v0.22 (GEL-262, §2.8): "Dieser Passkey gehört zu keinem Konto hier oder wurde entfernt." |
| `last_sign_in_method` | 409 | This is your last way to sign in. Set a password or add another passkey first. | v0.22 (GEL-262, §2.8): "Das ist deine letzte Möglichkeit, dich anzumelden. Lege zuerst ein Passwort fest oder füge einen weiteren Passkey hinzu." |
| `passkey_limit` | 409 | You already have 20 passkeys. Remove one first. | v0.22 (GEL-262, §2.8): "Du hast schon 20 Passkeys. Entferne zuerst einen." |
| client-only `network` | 0 | Network error. | Keine Verbindung zum Server. |
| client-only `timeout` | 0 | Request timed out. | Der Server antwortet nicht. Bitte noch einmal versuchen. |

Non-JSON error bodies exist: `DefaultBodyLimit` overflow on raw-byte routes (avatar/banner/icon) and axum's own 405/404-for-unknown-route answer plain text; the web maps any unknown/unparseable body to code `internal` with the real HTTP status (`client.ts:349-353, 453-462`, test `client.test.ts:119-124`).

Forms (`web/src/auth/useFormErrors.ts:19-23, 65-95`): `rate_limited` with a non-zero `retry_after` → form text `Zu viele Versuche. Bitte ${ceil(seconds)} Sekunden warten.`, no field errors, and a cooldown of that many seconds that disables submit; otherwise field codes → per-field text. Form line by number of field errors: **0** → `apiErrorMessage(error)`: `errorMessage(code)` (table above), or for a server fault with a reference (§1.5, `shownReference`) `Auf dem Server ist etwas schiefgelaufen. Referenz: ${request_id}` with a button `Referenz kopieren` beside it; **exactly 1** → no form line at all (focus moves to the invalid field); **> 1** → `Bitte die markierten Felder prüfen.`. A thrown non-`ApiError` → form line `Da ist etwas schiefgelaufen. Bitte noch einmal versuchen.`; an `AbortError` → errors left unchanged.

Field codes (`web/src/api/client.ts:8-20`): `required`, `invalid`, `too_short`, `too_long`, `taken`, `wrong`, `stale`, `exclusive`, `unavailable`, `not_editable`, `too_large`, `mismatch`; the server also emits `limit` (reactions) and the fields `attachment_ids.N` (N = 0..9). German per-field copy (`web/src/auth/rules.ts:281-366`):

| Code | Text |
|---|---|
| `required` | invitation: `Zum Registrieren brauchst du eine Einladung.`; size: `Die Datei ist leer.`; else `${label}: Angabe fehlt.` |
| `too_short` | password: `Mindestens 8 Zeichen.`; else `${label}: zu kurz.` |
| `too_long` | size: `Die Datei ist zu groß (max. ${file_max}).` when the client checked it against the server's limit (§9), `Die Datei ist größer, als dieser Server erlaubt.` when the server refused it; attachment_ids: `Höchstens 10 Dateien pro Nachricht.`; attachment_ids.N: `Das Bild hat zu viele Pixel (max. 16384 px pro Seite, 64 Megapixel).`; else `${label}: zu lang.` |
| `too_large` | `Alle Dateien zusammen sind zu groß (max. ${message_max}).` when the client checked it (§9), `Alle Dateien zusammen sind größer, als dieser Server erlaubt.` when the server refused it. The limit reads like the upload quota: `25 MB`, `100 MB`, `1 GB`. |
| `mismatch` | `Der Inhalt der Datei passt nicht zu ihrem Typ.` |
| `taken` | `Diese E-Mail-Adresse ist schon registriert.` |
| `wrong` | code (v0.22, §2.5): `Der Code stimmt nicht.`; else `Das Passwort stimmt nicht.` |
| `used` | code (v0.22): `Diesen Code hast du schon benutzt. Warte auf den nächsten.` |
| `stale` | `Dein Bild wurde inzwischen woanders geändert. Lade die Seite neu.` |
| `exclusive` | `Ein GIF wird ohne Dateien gesendet.` |
| `unavailable` | `GIFs sind auf diesem Server nicht eingerichtet.` |
| `not_editable` | `Ein GIF lässt sich nicht bearbeiten.` |
| `invalid` | email: `Das sieht nicht wie eine E-Mail-Adresse aus.`; avatar_url: `Bitte eine vollständige https-URL angeben.`; accent_color/banner_color: `Bitte eine Farbe im Format #rrggbb wählen.`; bio: `Nur Text und Zeilenumbrüche, keine Steuerzeichen.`; pronouns/status_text: `Nur eine Zeile Text, keine Steuerzeichen.`; content_type: `Dieser Dateityp ist nicht erlaubt.`; else `${label}: ungültige Angabe.` |

Labels: email `E-Mail-Adresse`, password `Passwort`, current_password `Aktuelles Passwort`, name `Name`, avatar_url `Avatar-URL`, bio `Über mich`, pronouns `Pronomen`, status_text `Statustext`, accent_color `Akzentfarbe`, banner_color `Bannerfarbe`, banner_url `Banner`, avatar_decoration `Avatar-Rahmen`, profile_effect `Effekt`, card_frame `Kartenrahmen`, card_tinted `Karte einfärben`, kind `Kanaltyp`, category_id `Kategorie`, member_permissions `Rechte`, max_uses `Wie oft nutzbar`, expires_in_hours `Läuft ab nach`, expires_in_days `Gültig`, content/message/text `Nachricht`, details `Details`, reason `Grund`, description `Beschreibung`, language `Sprache`, note `Notiz`, filename `Dateiname`, content_type `Dateityp`, size `Datei`, attachment_ids `Anhang`, gif `GIF`, q `Suche`, token `Link`. Fields no form shows get a sentence without a label: before/after/limit/offset/filter → `Diese Liste konnte nicht geladen werden.`; user_id → `Diese Person wurde nicht gefunden.`; any other field → `Die Anfrage war ungültig.`.

Not-found semantics: a server/channel/message the caller cannot see is `404`, never `403` (`error.rs:14-16`). `403 forbidden` only appears once membership is proven.

### 1.6 Rate limits (`backend/api/src/limits.rs`)

All on non-safe methods unless noted; windows are in-process per API node. Values are the defaults (`limits.rs:34-56`); each is overridable by env (`API_RATE_AUTH_PER_MIN`, `API_RATE_API_PER_MIN`, `API_RATE_MSG_PER_MIN`, `API_RATE_UPLOAD_PER_HOUR`, `API_RATE_GIF_PER_MIN`, `API_RATE_GIF_MEDIA_PER_MIN`, `API_RATE_PREVIEW_PER_MIN`; `config.rs:40-65, 770-800`), and `0` disables a bucket. The gate matches by path shape (`limits.rs:330-335`): `up` = any `POST …/attachments` or `PUT /api/me/avatar|banner|/api/servers/*/icon`, (v0.10) `POST /api/feedback/images` (v0.29) `PUT /api/servers/*/members/me/avatar|banner` and (v0.30) `PUT /api/servers/*/banner`; `msg` = any `POST …/messages`. Logout, `/auth/password` and (v0.22) `/auth/email` are **not** in the `auth` bucket; they count against `api`. `/auth/email/confirm` is.

| Bucket | Key | Limit | Routes |
|---|---|---|---|
| `auth` | client IP (IPv6 /64; last `X-Forwarded-For` entry, else peer) | 20 / min | POST `/api/auth/login`, `/register`, `/verify-email`, `/password-reset`, `/password-reset/confirm` (`limits.rs:422-431`), and (v0.13) `/verify-email/resend`, (v0.22) `/login/mfa` and every POST under `/api/auth/passkey/` (§2.8); v0.10: every non-GET under `/api/auth/oidc/` (start, pending, complete, desktop exchange, and `DELETE /api/auth/oidc/{provider}`), and the GET callback, which counts itself (`limits::anonymous_hit`) |
| `login` (failures) | account e-mail and client IP (as `auth`, but IPv6 per /56, v0.13) | 10 failures / 15 min → 429, also for the right password | login, verify-email wrong password |
| `login_session` (failures, v0.13) | account e-mail, shared by all of its sessions | 10 failures / 15 min → 429, also for the right password; sign-in is not affected | change-password, `DELETE /api/me`, linking a provider, (v0.15) signing out other devices: wrong password |
| `login_all` (failures, v0.13) | account e-mail | 100 failures / 15 min from all IPs together → 429 (`API_RATE_LOGIN_FAILURES_ACCOUNT_CEILING`) | login, verify-email wrong password; not counted for an IP that signed in to the account with its password within the session lifetime plus 30 days (`API_SESSION_TTL_HOURS`, 720 h when unset, + 720 h: 60 days by default), counted from its latest such sign-in (in memory) |
| `mfa` (v0.22) | user | 5 wrong codes in a row → `429` for 15 min from the last one, also for the right code; a right one starts the count over | every place that takes a two-factor code (§2.5) |
| `api` | `u:{user_id}` if cookie is a live session, else IP | 180 / min | every other mutation |
| `msg` | same | 60 / min (plus `api`) | `POST …/messages`; a scheduled message as it goes out (§6.3a) |
| `board` (v0.32) | same | 600 / min, instead of `api` | writing one element of a whiteboard (§4.10) |
| `bot_api`, `bot_msg` (v0.32, GEL-292) | bot | the numbers of `api` and `msg` | every mutation with a bot's token, and its `POST …/messages` |
| `webhook_ip`, `webhook` (v0.32, GEL-337) | IP; webhook | 60 / min; 30 / min | every `POST /api/webhooks/{id}/{token}`, before anything is looked up; each valid one of them. Counted in Redis, for all API processes together |
| `up` | same | 60 / hour (plus `api`) | `POST …/attachments`, `PUT /api/me/avatar`, `PUT /api/me/banner`, `PUT /api/servers/{id}/icon`, `POST /api/feedback/images` (v0.10), `PUT /api/servers/{id}/members/me/avatar` and `…/banner` (v0.29), `PUT /api/servers/{id}/banner` (v0.30) |
| upload bytes | user, Postgres | 1 GiB / day → `429 quota_exceeded` | presign, avatar, banner, icon, feedback images (v0.10), a server profile's avatar and banner (v0.29), a server's banner (v0.30) |
| `read_bulk` | user | 20 / min | `PUT /api/servers/{id}/read`, `PUT /api/categories/{id}/read` (v0.31), `PUT /api/messages/read-all` (`messages/workflows.rs:363-378`) |
| `gif` | user | 30 / min, **also on GET** | `/api/gifs/trending`, `/api/gifs/search`, GIF sends, a new favourite |
| `gif_media` | user | 240 / min, GET | `/api/gifs/media` |
| account mail | address | 5 / hour (silently not sent) | register, login of unverified, password-reset; v0.13: `POST /api/auth/verify-email/resend`, and `POST /api/operator/accounts/{id}/resend-confirmation`, which answers `429` instead (§4.6). Confirmation links share one budget whoever asks; reset links have their own |
| `report` | user | 10 / hour → `429 rate_limited`, shared by all four routes | `POST /api/servers/{id}/reports` (v0.10), `POST /api/messages/{id}/reports`, `POST /api/users/{id}/reports`, `POST /api/messages/{id}/flags` (v0.20) |
| `mail_invite` | invited address | 5 / hour (silently not sent; the invitation is still created) | `POST /api/operator/invitations` with `send_mail` (v0.10) |
| `dir_join` | user | 10 / hour → `429 rate_limited`, shared by all three routes | `POST /api/directory/listings/{id}/join` and `/request` (v0.10, §4.7), `POST /api/invites/{code}/request` (v0.30, §4.4) |
| `dir_search` | user | 60 / min → `429 rate_limited`, **also on GET** | `GET /api/directory/listings` (v0.10, §4.7), `GET /api/directory/listings/{id}` (v0.29) |
| `shared` | user | 120 / min → `429 rate_limited`, shared by both routes, **also on GET** | `GET /api/channels/{id}/attachments` and `GET /api/channels/{id}/links` (v0.24, §6.3d); `POST …/attachments` counts in its own buckets as before |
| `invite_preview`, `invite_picture`, `invite_banner` | client IP (IPv6 /64) | 30 / min each → `429 rate_limited`, **on GET** | `GET /api/invites/{code}/public`, `…/public/picture` and `…/public/banner` (v0.30, §4.4) |
| `template` | user | 30 / min → `429 rate_limited`, **also on GET** | `GET /api/templates/{code}` and `POST /api/servers` with a code (v0.30, §4.4a) |
| `feedback` | user | 5 / hour → `429 rate_limited` | `POST /api/feedback`; `POST /api/feedback/images` is refused while it is full (v0.10, §3.5) |
| `feedback_reply` | user | 30 / hour → `429 rate_limited` | `POST /api/feedback/{id}/messages` (v0.10, §3.5) |
| `feedback_public` | client IP (IPv6 /64) | 5 / hour → error page | `POST /api/public/feedback`, the static form (v0.10, web only) |
| `feedback_form_hour`, `feedback_form_day` | instance, Postgres | 20 / hour and 100 / 24 hours of accepted posts → error page | `POST /api/public/feedback` (v0.10, web only) |
| `mail_new_sign_in` | address | 1 / hour (silently not sent) | the mail about a sign-in from a new device, whichever route signed in (v0.22) |
| `mail_email_changed` | old address | 5 / hour (silently not sent) | the notice to the address an account left (v0.22, §2.6); the link to the new address comes out of the account mail budget above |
| `mail_feedback`, `mail_notice` | address | 5 / hour, 30 / hour (silently not sent) | confirmation mails of the public form; feedback notices and "there is an answer" mails (v0.10) |

A native client must not send `X-Forwarded-For` (the API trusts the last entry).

---

## 2. Session bootstrap, login, register, logout (web flow)

Source: `web/src/auth/session.ts`, `web/src/api/client.ts`, backend `auth/mod.rs`.

### 2.1 State machine the native client should reproduce

| State | Meaning |
|---|---|
| `unknown` | not yet asked, or a check failed |
| `authenticated` | `user` object known |
| `anonymous` | server said `user: null`, or any request got `401 unauthenticated` |

1. **App start** (`session.ts:189-233`): `GET /api/auth/session`. Store `csrf_token`. If `user` non-null → `authenticated` (and load workspace); else `anonymous` → login screen.
2. **Check failed** (network, timeout, 5xx): stay `unknown`, show `Deine Sitzung konnte nicht geprüft werden. Prüfe deine Verbindung und versuche es erneut.` (`session.ts:221`) and retry automatically after `SESSION_RETRY_MS = [2000, 5000, 15000, 30000]` ms (index = `min(max(failures,1),4) - 1`, i.e. capped at 30 s; `session.ts:44-49`) and immediately on "online"/window visible (`session.ts:44-105`). Recovery notice copy (`components/SessionRecoveryNotice.tsx:70-106`): h1 `Server antwortet nicht` (online) / `Keine Verbindung zu Gelabber` (offline); lead `Gelabber ist nicht erreichbar. Möglicherweise startet der Server neu.` / `Dein Gerät ist offline. Sobald es wieder verbunden ist, geht es weiter.`; visible status `Wird geprüft…` while checking, else `Neuer Versuch in ${seconds} s` (live countdown) or nothing at 0; screen-reader status `Neuer Versuch in ${planned} Sekunden`; primary large button `Jetzt erneut versuchen` (pending label `Wird geprüft…`) that retries at once.
3. **Login** (`session.ts:248-269`): `POST /api/auth/login {email, password}` → `SessionResponse`; adopt `user` and the rotated `csrf_token`; drop every cache of a different previous user.
4. **Register** (`session.ts:275-281`): `POST /api/auth/register {email, password, name, username, locale}`; `locale` is the language the device shows (`de` \| `en`, from v0.10). `201` = signed in (like login). `202` with `verification_sent: true` and `user: null` = account mail is on, nobody signed in; show "Postfach prüfen" screen (`pages/RegisterPage.tsx:165-222`). From v0.10 the body may also carry `invitation` and `server_invite` (invitation-only instances, see §2.2 and `GET /api/auth/registration`).
5. **Logout** (`session.ts:317-352`): optimistic — switch to `anonymous` first, then `POST /api/auth/logout` (no body). On failure show `Die Abmeldung auf dem Server konnte nicht bestätigt werden. Bitte versuche es erneut.` and remember the user id to retry. The other devices are signed out with `POST /api/auth/sessions/revoke-others` (§2.4); `POST /api/auth/logout-all` (sign out everywhere, this device too) is gone since v0.16.
6. **Any 401 `unauthenticated`** on a normal request → switch to `anonymous` (`client.ts:478-484`). Login page then may show `Sitzung abgelaufen. Melde dich erneut an.` (`pages/LoginPage.tsx:70-74`, reason `expired`).
7. **Change password** (`session.ts:358-367`): `POST /api/auth/password {current_password, password}` → `SessionResponse` with a fresh session cookie for this client; all other sessions of the account (and their `/ws` sockets and media tickets) are revoked. Caches stay (same account).
8. **Profile edits** are optimistic with rollback (`session.ts:406-442`); one profile write in flight at a time (`claimProfileWrite`, `session.ts:384-404`).

Browser-only machinery that a native client does **not** need: the `localStorage` key `gelabber:auth-generation` fence and `navigator.locks` lock `gelabber:auth-cookies` (`client.ts:103-220`) coordinate tabs sharing one cookie jar. A native client should still serialise auth-changing requests (`/auth/session`, login, register, verify-email, password-reset/confirm, `/auth/password`, logout) and discard responses of a request started under a previous identity.

### 2.2 Auth endpoints

`SessionResponse` (`auth/mod.rs:178-182`): `{ "user": User | null, "csrf_token": string, "operator": bool, "server_version": string }`. `server_version` (v0.15, GEL-283) is the server's version (`0.15.0`), signed out too; servers older than v0.15 omit it, and the clients then show nothing. The web client offers a reload when it differs from its own version and puts a card in place of the page when it is older than the server's previous minor version; the desktop app says which side has to update when they are more than one minor version apart. `operator` (v0.10) is `true` when the signed-in account is an instance operator (`API_OPERATOR_EMAILS`; with account mail on, only once its address is confirmed); the clients then offer "Betrieb" (§4.6). Servers older than v0.10 omit it: read a missing key as `false`. The `202` register answer has no `operator`.
`User` (`auth/user.rs:11-38`, flattened card): see §3.1.

| Method & path | Web caller | Request | Success | Errors |
|---|---|---|---|---|
| `GET /api/auth/session` | `session.ts:210`, CSRF retry `client.ts:528` | — (cookies) | `200 SessionResponse`. Sets `gelabber_csrf` only when the request had no valid (64-hex) one (`auth/mod.rs:555-575`). Never 401. | — |
| `GET /api/auth/registration` | v0.10 register page | — (no session needed) | `200 {"mode": "open" \| "invitation", "min_age": int \| null}` (`API_REGISTRATION`; v0.22: `min_age` from `API_MIN_AGE`). `invitation`: a new account needs a beta invitation or the invite code of a server that is not blocked | — (`404` from servers older than v0.10: treat as `open`) |
| `GET /api/auth/mail` | `auth/mail.ts:20` (login page, `staleTime: Infinity`, no retry) | — | `200 {"enabled": bool}` — login page (`pages/LoginPage.tsx:136-148`): `true` → link `Passwort vergessen?` to the forgot-password screen (prefilled with the typed e-mail); `false` → plain text `Passwort vergessen? Frag die Person, die diesen Gelabber-Server betreibt.`; unknown/failed → nothing | — |
| `POST /api/auth/register` | `session.ts:280` | `{email, password, name, username}` all strings, default `""` (`auth/mod.rs`); `username` (v0.22) as in §3.1a; optional `locale` (`"de"` \| `"en"`); optional `invitation` (beta invitation code) and `server_invite` (a server invite code, e.g. from an `/invite/{code}` redirect), both ignored while registration is `open`; v0.22 (GEL-251): `accept_terms` (bool, `true` when the form showed the published terms or privacy policy; stores `users.terms_accepted_at`) and `age_confirmed` (bool; with `API_MIN_AGE` set, anything but `true` answers `422 age_confirmed: required`, `true` stores `users.age_confirmed_at`). In `invitation` mode a valid beta invitation is used up by the new account (with mail on: only by a new or taken-over pending registration, never by a confirmed address); a server invite admits without being used up, and joining still takes `POST /api/invites/{code}/join`. Without `locale` the `Accept-Language` header decides (first range by `q` whose primary subtag is `de` or `en`; only other languages → `en`), without a usable header `de` (clients older than v0.10). Taking over a pending registration (mail on) overwrites its `locale` like its name and password; a confirmed account keeps its own | no mail: `201 SessionResponse` + both cookies. Mail on: `202 {"user":null,"csrf_token":…,"verification_sent":true}`, session cookie cleared, CSRF rotated — identical answer whether the address existed or not | `422` fields `email` required/too_long/invalid, `name` required/too_long/invalid, `password` required/too_short/too_long, `locale` invalid (present but not `de`/`en`); `403 invitation_required` (invitation mode, no code); `410 invitation_invalid` (unknown, used, revoked, expired or for another address; a server invite that is expired, used up or of a blocked server) — both after the `422` checks and before any account lookup; v0.22: then `422 username: taken`, also before any look at the address; `409 email_taken` (no mail only); `403 insecure_transport`; `429` |
| `POST /api/auth/login` | `session.ts:268` | `{email, password}` | `200 SessionResponse` + cookies | `422` email codes / `password: required`; `401 invalid_credentials` (also for unknown e-mail and for password > 128 chars); `403 account_disabled` (v0.10: an operator disabled the account; only after the correct password, before `email_unverified`, no mail is sent); `403 email_unverified` (mail on, after correct password; a new link is mailed); `429` (`login_blocked` or `auth` bucket); `403 insecure_transport` |
| `POST /api/auth/logout` | `session.ts:335` | none | `200 {"csrf_token": string}`; clears session cookie, rotates CSRF. Works without a session. | `403 csrf_invalid` |
| `POST /api/auth/password` | `session.ts:362` | `{current_password, password}`; v0.10: an account without a password (§2.3) sets its first one with `{password}` alone, and any `current_password` is ignored | `200 SessionResponse` + new cookies | `422 current_password: required\|wrong` (only for an account that has a password), `password` register rules; `401`; `429`; `403 insecure_transport`; `403 reauth_required` (v0.10: no password yet and the session was signed in 10 minutes ago or more, `REAUTH_WINDOW`) |
| `POST /api/auth/verify-email` | `session.ts:291` (route `/verify-email#token=<64hex>`, token parsed by `/(?:^#\|&)token=([0-9a-f]{64})(?:&\|$)/i` and lower-cased, `auth/mail.ts:27-33`) | `{token, password}` | `200 SessionResponse` + cookies | checked in this order (`auth/mod.rs:447-480`): `403 insecure_transport`; `410 token_invalid` (unknown/used/expired token — checked **before** the password); `422 password: required`; `429` (login lockout of the account for this IP, or its ceiling); `422 password: wrong` (> 128 chars also `wrong`); `410` again if the token was replaced meanwhile; `403 account_disabled` (v0.10: the address is confirmed and the token used, but nobody is signed in) |
| `POST /api/auth/verify-email/resend` (v0.13) | `session.ts` `requestConfirmationMail` (login page help, see below) | `{email}` | `202 {}` always (unknown or confirmed address too); a new confirmation link is mailed only to an account that is unconfirmed and not disabled, from the address's confirmation budget (5 mails/h, shared with register and login). The link still needs the account's password (`verify-email`). Nobody is signed in | `404 not_found` when instance has no mail (checked first); `422 email …`; `429` auth bucket. **No** transport check. |
| `POST /api/auth/password-reset` | `session.ts:310` | `{email}` | `202 {}` always (unknown address too); a link is mailed only for an existing account and within 5 mails/h | `404 not_found` when instance has no mail (checked first); `422 email …`; `429` auth bucket. **No** transport check. |
| `POST /api/auth/password-reset/confirm` | `session.ts:302` (route `/reset-password#token=<64hex>`, `mail.rs:193`) | `{token, password}` | `200 SessionResponse` + cookies; all other sessions revoked, address counts as confirmed | `403 insecure_transport`; `422 token: required` and/or `password required\|too_short\|too_long`; `410 token_invalid`; `403 account_disabled` (v0.10: after the token check, before anything is written; the password stays unchanged); `429` auth bucket |

Validation constants (`auth/validate.rs`; web mirror `web/src/auth/rules.ts:8-16`):

| Field | Rule |
|---|---|
| email | trimmed + lower-cased; ≤ 254 chars; exactly one `@`, non-empty local part, domain contains `.`, does not start/end with `.`, no whitespace/control chars |
| password | 8..=128 Unicode scalar values (not trimmed); v0.22: not one of the 10,000 most common passwords, compared lower-cased (`backend/shared/data/common-passwords`), else `too_common` at register, password change and password reset |
| name (user) | trimmed, 1..=64 chars, no control chars |

`transport_allowed` (`auth/mod.rs:543-552`): routes register, login, password, email (v0.22), verify-email, password-reset/confirm answer `403 insecure_transport` when **both** `API_COOKIE_SECURE` and `API_ALLOW_PLAIN_HTTP` are false **and** the request has a `Host` header that is not loopback (`localhost`, `*.localhost`, `127.0.0.0/8`, `[::1]`, any port, case-insensitive; `cookies.rs:26-41`). No `Host` header → allowed. The check runs **before** body validation (an empty login on a LAN IP answers 403, not 422). `logout`, `session`, `mail`, `password-reset` (request) and `verify-email/resend` (v0.13) have no transport check.

Check order in `login` (`auth/mod.rs:273-320`): transport → `422` (email rules, `password: required`) → `429` login lockout for the address → password > 128 chars = `401 invalid_credentials` (counts as a failure) → Argon2 verify (unknown address runs against a dummy hash; failure counts) → `403 account_disabled` (v0.10) → `403 email_unverified` (mail on only; mails a new link if within 5/h) → `200`. In `register`: transport → `422` → `403 invitation_required` / `410 invitation_invalid` (v0.10, invitation mode only) → (no mail) insert → `409 email_taken` or `201`. Every sign-in ends in `signed_in`, which refuses a disabled account with `403 account_disabled`; a disabled account's sessions are deleted, so its old cookie answers like no session (`user: null`, `401`). A previous session cookie the request carried is revoked on every sign-in (`signed_in`, `auth/mod.rs:325-351`).

### 2.3 Sign-in through a provider (v0.10, `backend/api/src/auth/oidc/`)

OpenID Connect with Google as the only provider (`id` `google`, `name` `Google`). Off unless the operator sets `OIDC_GOOGLE_CLIENT_ID` and `OIDC_GOOGLE_CLIENT_SECRET` (deploy/README.md, "Sign-in with Google"). The provider's redirect URI is `{APP_PUBLIC_URL}/api/auth/oidc/{provider}/callback`. Every session issued here goes through `signed_in` (§2.2), after the code step of an account with two-factor on (§2.5), so `403 account_disabled` and the revocation of the previous session cookie apply. Servers older than v0.10 answer `404` (or `405`) on all of these routes; treat that as "no providers".

An account may have no password (created through a provider). Its password login answers `401 invalid_credentials` with the usual timing, `verify-email` answers `422 password: wrong`, a password reset mail sets a first password, and `POST /api/auth/password` sets one without `current_password` from a session younger than 10 minutes (§2.2). A password reset also disconnects every provider account whose last address is not the account's, and all of them when the account's address was not confirmed before the reset: whoever knew or chose the old password may have connected them.

| Method & path | Auth | Request | Success | Errors |
|---|---|---|---|---|
| `GET /api/auth/providers` | none | — | `200 {"providers":[{"id":"google","name":"Google"}], "passkeys": bool}`; `[]` while off. `passkeys` (v0.22, §2.8): the sign-in pages offer a passkey | — |
| `POST /api/auth/oidc/{provider}/start` | CSRF; `link` needs a session | `{"purpose":"sign_in"\|"link", "redirect"?: string, "current_password"?: string, "invitation"?: string, "desktop"?: {"port": int, "state": string, "challenge": string}}` | `200 {"url": "<authorization URL>"}`; open it in the system browser (web: `window.location.assign`). Without `desktop` also sets `gelabber_oidc` (§1.3) | `404 not_found` (unknown provider or off); `403 insecure_transport`; `422` `purpose` required\|invalid, `invitation` invalid, `desktop.port` invalid (1024..=65535), `desktop.state` invalid (43..=128 of `[A-Za-z0-9._~-]`), `desktop.challenge` invalid (43 base64url chars); `401 unauthenticated` (`link` without session); `409 identity_taken` (`link`: this account already has this provider); `422 current_password: required\|wrong` (`link`, account has a password; counted like a failed login in `login_session`, `429` once that is full); `409 oidc_wrong_origin` (no `desktop` and `Host` is not `APP_PUBLIC_URL`'s host and port); `502 oidc_unavailable` (discovery failed); `429` |
| `GET /api/auth/oidc/{provider}/callback` | none (the provider redirects the browser here) | `?code=&state=` or `?error=&state=` | every outcome of the flow, errors included, is a `303` with `Cache-Control: no-store` and `Referrer-Policy: no-referrer`, see below | `429` JSON with `Retry-After` (the `auth` bucket, counted before the flow is looked at); `500` on a server fault |
| `POST /api/auth/oidc/pending` | CSRF | `{"token": "<64 hex>"}` | `200 {"provider":{"id","name"},"email": string,"name": string\|null}`; does not use the token up | `410 token_invalid` (unknown, expired, not a name-step result, provider off) |
| `POST /api/auth/oidc/complete` | CSRF; web: `gelabber_oidc`; desktop: `verifier` | `{"token", "name", "username": string (v0.22, §3.1a), "verifier"?: string, "locale"?: "de"\|"en", "accept_terms"?: bool, "age_confirmed"?: bool}` (v0.22, as in `register`) | `201` (also when an existing account was joined or signed in meanwhile): `SessionResponse` plus `"redirect": string\|null`, cookies | `403 insecure_transport`; `410 token_invalid` (also a missing or wrong binding); `422` `name` and `username` rules, `locale` invalid, `age_confirmed: required`; `403 invitation_required` / `410 invitation_invalid` (the result stays usable until it expires); `403 oidc_email_unverified`; `409 oidc_account_unverified`; `403 account_disabled`; `429` |
| `POST /api/auth/oidc/desktop/exchange` | CSRF; `link` needs the session that started it | `{"code": "<64 hex>", "verifier": "<43 chars>"}` | `200`, by `result`: `{"result":"signed_in", …SessionResponse}` + cookies; `{"result":"needs_name","provider":{…},"email","name"}` (call `complete` with the same code as `token` and the verifier, within 30 min); `{"result":"linked", …methods body}` | `403 insecure_transport`; `410 token_invalid` (unknown or expired code, wrong verifier: a wrong verifier does not use the code up); `409 session_changed` (link); `403 oidc_email_unverified`; `409 oidc_account_unverified`; `409 identity_taken`; `403 invitation_required` / `410 invitation_invalid`; `403 account_disabled`; `429` |
| `GET /api/auth/methods` | session | — | `200 {"password": bool, "providers":[{"id","name","configured": bool,"connected": {"email": string,"since": ts}\|null}]}`: configured providers in config order, then providers still connected after the operator turned them off (`configured: false`). `since` is when it was connected | `401` |
| `DELETE /api/auth/oidc/{provider}` | session, CSRF | — | `200` methods body; the identity is gone, every session stays | `401`; `404 not_found` (not connected); `409 password_required` (no password, and from v0.22 also no other connected provider and no passkey, §2.6); `429` |

`redirect` follows the web `safeRedirect` rule (a path starting with `/`, not `//` or `/\`, no control characters, at most 2048 chars); anything else is dropped. A `redirect` of the form `/invite/{code}` also carries a server invite for the admission gate, like `server_invite` at registration.

**Callback destinations (web flow).** The flow is single use, and its `gelabber_oidc` cookie must match:

- Signed in: session and CSRF cookies set, `gelabber_oidc` cleared, `Location: {redirect or /}`.
- New account: `Location: /sign-in/name#token=<64 hex>` (a result valid 30 min; `pending`, then `complete`).
- Link done: `Location: /settings/security?connected={provider}`.
- Sign-in error: `/login?oidc_error={code}`; refused by the admission gate: `/register?oidc_error=invitation_required|invitation_invalid` with `invitation` kept. Both keep the flow's `redirect`. Link error: `/settings/security?oidc_error={code}`.
- Codes: `cancelled` (the person declined at the provider), `expired` (unknown, used or expired state, or a missing or foreign `gelabber_oidc`), `failed` (provider error, token exchange or `id_token` check failed, provider turned off meanwhile), `email_unverified`, `account_unverified`, `identity_taken`, `invitation_required`, `invitation_invalid`, `account_disabled`, `account_deactivated` (v0.22, with `provider={id}`), `insecure_transport`, `session_changed`.

**Desktop flow** (no cookie; the app proves with PKCE that it started the flow):

1. Bind a listener on `127.0.0.1:0` (never `localhost` or `0.0.0.0`). Make a verifier (32 random bytes, base64url without padding, 43 chars), its `S256` challenge, and a `state` of 43..=128 URL-safe chars.
2. `POST …/start` with `desktop: {port, state, challenge}`, then open `url` in the system browser.
3. The callback redirects the browser to `http://127.0.0.1:{port}/callback?state={state}&code={64 hex}` (a result valid 5 min), or `…&error={code}` with the codes above. A flow lost before that (unknown state) has no port to go to; the app times out. Accept only `GET /callback` with the matching `state`.
4. `POST …/desktop/exchange {code, verifier}`. A link needs the session that started it, else `409 session_changed`.

**Which account a sign-in opens** (`auth/oidc/link.rs`), in this order: a known provider identity signs its account in; without an address the provider marks verified → `oidc_email_unverified`, nothing created; a confirmed account with the address gets the identity (with account mail on, a `provider_connected` mail); an unconfirmed pending registration is taken over at `complete` (its password, tokens and sessions dropped); an account never confirmed (registered while mail was off) → `oidc_account_unverified`; otherwise a new account after the admission gate (`API_REGISTRATION`). A disabled account is refused with `account_disabled` and never taken over. A link attaches the identity to the signed-in account (no-op when already there) and confirms its address when the provider's verified address is the account's own.

### 2.4 Signed-in devices (v0.10, `backend/api/src/auth/devices.rs`, `auth/device.rs`)

Every session records the device it was issued to, parsed from the `User-Agent` of the request that receives the session cookie (in `signed_in`: login, register, password change, verify-email, password reset, and a provider sign-in, where the desktop app's own `exchange`/`complete` request counts, not the system browser). Only the two codes and, from v0.22 (GEL-277), a short version are stored; the raw `User-Agent`, an address or a location is never stored or logged. A session from before v0.10 has `unknown`/`other` until its next renewal (§2.2, `session::touch`) fills them from that request; a known device is never overwritten, only its version follows at each renewal by a request of the same client, so a session from before v0.22 gets one too.

- **Native app:** `User-Agent: Gelabber-Desktop/{version} ({os})`, `{os}` one of `linux`, `windows`, `macos` (compile-time target) → `desktop` and that OS. Without the parenthesis (apps older than v0.10) → `desktop` / `other`.
- **Supported versions** (v0.15, GEL-419, `client_version.rs`): every `/api` request and the `/ws` upgrade of an app whose `{version}` is older than the server's previous minor version (a v0.15 server: older than v0.14.0) is answered `426 update_required` before anything else. Requests without that `User-Agent`, and an app whose version does not start with `major.minor`, are answered as before; `/health`, `/ready` and `/metrics` are never refused. A `x.0` server refuses nothing. The header is a hint, not a security check.
- **Browsers**, first match wins: `Edg/` → `edge`; `Firefox/` → `firefox`; `Chrome/` or `Chromium/` → `chrome`; `Safari/` without `Chrome` → `safari`; any other `Mozilla/…` → `browser`; anything else (or no header) → `unknown` / `other`.
- **Version** (v0.22): a browser's major number after the token that named it (`Version/` for Safari, none for another browser) → `"133"`; the native app's `major.minor` → `"0.22"`; `null` when it cannot be read.
- **OS of a browser**, first match wins: `Android` → `android`; `iPhone`/`iPad`/`iPod` → `ios`; `Windows` → `windows`; `Mac OS X`/`Macintosh` → `macos`; `Linux`/`X11` → `linux`; else `other`.

`DeviceSession`: `{id: uuid, client: "desktop"|"firefox"|"chrome"|"edge"|"safari"|"browser"|"unknown", os: "linux"|"windows"|"macos"|"android"|"ios"|"other", version: string|null, created_at: ts, last_used_at: ts, current: bool, new: bool}` (`version` and `new` from v0.22). `created_at` is the sign-in; clients show its day ("Angemeldet am 3. Mai 2026"). `last_used_at` moves with the sliding expiry, so it is accurate to one renewal step (idle/12, at most an hour); clients show day-level words only, and "just now" for `current`. `new` marks a device (`client` and `os` together) the account had not used in the 90 days before it signed in, for 24 hours after that sign-in ("Neu"); the account's first sign-in is never new. With account mail on, such a sign-in also mails the owner (at most once an hour).

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/auth/sessions` | — | `200 {"sessions": DeviceSession[]}`: live sessions (`expires_at > now`) of the account, the caller's own first, then `last_used_at` DESC, `id`; at most 50 | `401` |
| `DELETE /api/auth/sessions/{id}` | another session (v0.15, GEL-139): `{current_password}`; the caller's own: nothing (CSRF) | another session of the account: `204`; its sockets close and its media tickets end, its push subscriptions go with it. The caller's own session: the same as `POST /api/auth/logout`, `200 {"csrf_token"}` with the session cookie cleared and CSRF rotated | `401`; `403 csrf_invalid`; `404 not_found` for an unknown or expired id, another account's session, or an id that is not a UUID (checked before the password); another session (v0.15): `422 current_password: required\|wrong` (no body at all counts as empty, as an app of v0.14 sends it), `403 reauth_required` for an account without a password and a sign-in older than 10 minutes, `429` (`login_session` bucket) |
| `POST /api/auth/sessions/revoke-others` (v0.15, GEL-139) | `{current_password}` (CSRF); an account without a password sends `{}` | `204`, also with no other session: every session of the account but the caller's ends, as above; the caller stays signed in | `401`; `403 csrf_invalid`; `422 current_password: required\|wrong`; `403 reauth_required` (account without a password, sign-in older than 10 minutes); `429` (`login_session` bucket) |

### 2.5 Two-factor sign-in (v0.22, GEL-258, `backend/api/src/auth/two_factor/`)

An account can ask for a code of an authenticator app (TOTP: SHA-1, 6 digits, 30 seconds, one step early or late counts) or one of ten one-time recovery codes. Setting it up needs `API_TOTP_KEY` on the server.

**Signing in.** While it is on, `login`, `verify-email`, `password-reset/confirm`, `oidc/complete` and `oidc/desktop/exchange` set no cookie and answer, in place of the `SessionResponse` fields, `{"mfa_required": true, "ticket": "<64 hex>"}` with their usual status and their own extra fields (`providers_removed`, `redirect`); the exchange says `{"result": "mfa_required", "ticket"}`. The web callback of a provider goes to `/sign-in/code?redirect=…#ticket=<64 hex>`. The ticket lives 5 minutes, works once and opens nothing but `login/mfa`, or a passkey in place of the code (§2.8). From v0.22 (GEL-262) the answer also has `"passkey": bool`: the account has a passkey and the server has passkeys on; the callback then ends the fragment with `&passkey=1`.

A `code` is six digits or a recovery code (`XXXX-XXXX-XXXX-XXXX`); case, spaces and dashes do not matter. Wherever one is asked for, the answers are `422 code: required | wrong | used` (`used`: an app code that already worked once, the next one will do) and `429` after five wrong ones in a row (§1.6). A request refused for another reason leaves the code usable.

| Method & path | Auth | Request | Success | Errors |
|---|---|---|---|---|
| `POST /api/auth/login/mfa` | CSRF | `{"ticket", "code"}` | `200 SessionResponse` + cookies | `422 code`; `410 token_invalid` (ticket unknown, used, expired, or the password changed): start over; `403 account_disabled`, `insecure_transport`; `429` |
| `POST /api/auth/totp/setup` | session, CSRF | `{"current_password"?}` | `200 {"secret": "<base32>", "uri": "otpauth://totp/…"}`; nothing is on yet, and a second call starts over. The client draws the QR code itself | `404 not_found` (no `API_TOTP_KEY`); `422 current_password: required\|wrong`, or for an account without a password `403 reauth_required` as in §2.2; `409 two_factor_on`; `429` |
| `POST /api/auth/totp/confirm` | session, CSRF | `{"code"}` of the app | `200 {"recovery_codes": [10 strings]}`: two-factor is on, and the codes are shown only here | `422 code`; `404` (no setup started); `409 two_factor_on`; `429` |
| `DELETE /api/auth/totp` | session, CSRF | `{"code"}` | `200` methods body (§2.3); also when it was off already | `422 code`; `429` |
| `POST /api/auth/recovery-codes` | session, CSRF | `{"code"}` | `201 {"recovery_codes": [10 strings]}`; the old ones stop working | `422 code`; `404` (off); `429` |

`POST /api/auth/password` and `DELETE /api/me` take `code` too while it is on, checked after the password. The methods body (§2.3) has `"two_factor": {"available": bool, "since": ts\|null, "recovery_codes_left": int}`; `since` is null while it is off.

### 2.6 Changing the account's address (v0.22, GEL-273, `backend/api/src/auth/email.rs`)

With account mail (`GET /api/auth/mail` → `enabled`), the account moves to a new address only once a link mailed there is opened; without mail it moves at once. Sessions stay either way: every device remains signed in. Afterwards password resets go to the new address, and every confirmation, reset and change link of the account stops working.

The clients show the address masked until the person asks to see it: the first Unicode scalar of the part before the **last** `@`, then `•••` (three U+2022), then `@` and the domain, so `lena@example.test` shows as `l•••@example.test`. No `@`, or nothing before it: `•••`. The backend masks by the same rule (`validate::masked_email`) for the notice to the old address.

| Method & path | Auth | Request | Success | Errors |
|---|---|---|---|---|
| `POST /api/auth/email` | session, CSRF | `{"email", "current_password", "code"}`, all default `""`; an account without a password sends no `current_password` | mail on: `202 {"confirmation_sent": true}`, the same answer whether or not another account has the address. A free address gets a link `{APP_PUBLIC_URL}/confirm-email#token=<64 hex>`, valid 24 hours, once; a newer request replaces it. A taken address (any account, a pending registration too) gets a notice instead and no link. Both draw on the address's confirmation budget (5 mails/h, shared with register and login); past it nothing is mailed and the answer is the same. Mail off: `200 {"user": User}` (§3.1) under the new address, which counts as unconfirmed | checked in this order: `403 insecure_transport`; `422` with every field problem at once: `email` (`required` \| `invalid` \| `too_long` by the register rules, `unchanged` when it is the account's address in another spelling), `current_password: required` (account with a password); `429` login lockout; `422 current_password: wrong`, or for an account without a password `403 reauth_required` (§2.2); `422 code` (§2.5); mail off only: `409 email_taken` with `fields.email = "taken"` |
| `POST /api/auth/email/confirm` | CSRF, no session | `{"token"}` from the link | `200 {"email": "<new address>"}`: the account has it now, confirmed; no cookie. The old address gets a notice with the masked new address and the operator's contact (`API_OPERATOR_CONTACT`, else the imprint), from a budget of its own (5 mails/h) | `410 token_invalid` (unknown, used or expired link, or an account under deletion); `403 account_disabled` or `403 account_deactivated` (the link stays usable); `409 email_taken` (another account took the address since the request; the link stays usable); `429` auth bucket |

### 2.7 Several accounts on one browser (v0.22, GEL-281, `backend/api/src/auth/accounts.rs`)

A browser keeps up to five accounts signed in. The account in use holds `gelabber_session` as before, so every other route, `/ws`, images and the service worker work unchanged; the others wait in `gelabber_parked_1` … `_4` (§1.3), which only these routes read. A waiting session is not renewed: it ends after the idle window like any unused session. Push stays with the session that subscribed (§13); `push` says which account that is. The desktop app keeps its accounts itself (one cookie per account and instance) and uses none of these routes.

`Account`: `{id, name, username, avatar_url, avatar_decoration, accent_color, current: bool, push: bool}`.

| Method & path | Auth | Request | Success | Errors |
|---|---|---|---|---|
| `GET /api/auth/accounts` | — | — | `200 {"accounts": Account[], "max": 5}`: the account in use first, then the waiting ones by slot; also signed out. Clears the slot of a session that is gone, and signs out a waiting session of an account already listed | — |
| `POST /api/auth/accounts/add` | CSRF | — | `200 {"csrf_token"}`: the session in use waits in a free slot, `gelabber_session` is cleared and CSRF rotated; the next sign-in ends no session. Without a session in use, the same as `POST /api/auth/logout` | `409 accounts_full` with five accounts; `403 csrf_invalid` |
| `POST /api/auth/accounts/switch` | CSRF | `{"user_id"}` | `200 SessionResponse`: that account's waiting session is in use, the one in use waits in its slot, CSRF rotated | `404 not_found` when no session of that account waits here; `403 csrf_invalid` |
| `POST /api/auth/accounts/logout` | CSRF | — | `200 {"csrf_token"}`: every session of this browser ends, its cookies are cleared, CSRF rotated | `403 csrf_invalid` |

### 2.8 Passkeys and security keys (v0.22, GEL-262, `backend/api/src/auth/passkeys/`)

A passkey (WebAuthn, also a security key) signs in without a password, or takes the place of the two-factor code. It checks the person (fingerprint, face, screen lock or PIN) as well as the device, so a sign-in with one is both factors and never answers `mfa_required`. The relying party is the host of `APP_PUBLIC_URL` and its origin the only one accepted; without `APP_PUBLIC_URL` (or with an IP address there) every route below answers `404 not_found`. A passkey works only for the domain it was created at (deploy/README.md, "Passkeys").

`options` is what webauthn-rs serializes: `{"publicKey": {…}}`, binary fields as base64url without padding. Pass `options.publicKey` to `navigator.credentials.create` or `.get`, and send the result back with its binary fields as base64url without padding (what `PublicKeyCredential.toJSON()` gives). A ceremony token is 64 hex characters, lives 5 minutes and is used up by its finish, also when the finish fails.

| Method & path | Auth | Request | Success | Errors |
|---|---|---|---|---|
| `POST /api/auth/passkeys/register/start` | session, CSRF | `{"current_password"?, "code"?}`: with two-factor on a `code` (§2.5), otherwise the current password | `200 {"ceremony", "options"}`; user verification required, attestation `none`, `residentKey` `preferred`, the account's passkeys in `excludeCredentials` | `404`; `409 passkey_limit` (20 already); `422 code` (two-factor on) or `422 current_password: required\|wrong`, for an account without a password `403 reauth_required` as in §2.2; `429` |
| `POST /api/auth/passkeys/register/finish` | session, CSRF | `{"ceremony", "name", "credential"}` | `201` methods body; with account mail on the owner gets a `passkey_added` mail (it does not name the passkey) | `404`; `422 name: required\|too_long` (1..=64 characters after trimming; checked first, the ceremony stays usable); `410 token_invalid` (unknown, expired, used, or another account's ceremony); `422 credential: invalid` (did not verify, or already registered); `409 passkey_limit` |
| `DELETE /api/auth/passkeys/{id}` | session, CSRF | the step-up of `register/start` | `200` methods body; sessions stay | `404 not_found` (no public URL, unknown id or another account's); the step-up's errors; `409 last_sign_in_method` (no password, no connected provider and no other passkey would be left) |
| `POST /api/auth/passkey/login/start` | CSRF | `{"ticket"?}` | `200 {"ceremony", "options"}`. Without `ticket` a sign-in without a name (no `allowCredentials`; `options` carries `mediation`, which the web ignores). With the `ticket` of `mfa_required` the account's passkeys in `allowCredentials`; the ticket stays usable | `404` (no public URL, or the ticket's account has no passkey); `410 token_invalid` (dead ticket); `429` |
| `POST /api/auth/passkey/login/finish` | CSRF | `{"ceremony", "credential", "ticket"?, "desktop"?: {"port", "state", "challenge"}, "restore"?}` | Without `desktop`: `200 SessionResponse` + cookies, as `login/mfa`. With `desktop`: `200 {"redirect": "http://127.0.0.1:{port}/callback?state={state}&code=<64 hex>"}` and no cookie; the page navigates there | `422 desktop.port\|desktop.state\|desktop.challenge: invalid` (as in §2.3, checked first); `403 insecure_transport` (without `desktop`); `410 token_invalid` (unknown, expired or used ceremony; for a ceremony started with a ticket a missing, dead or another account's `ticket`); `401 passkey_rejected` (a passkey unknown here, removed on the server but still on the authenticator, or an assertion that does not verify); `403 account_disabled`; `403 account_deactivated` (a sign-in without a ticket and without `"restore": true`, GEL-287); `429` |
| `POST /api/auth/passkey/desktop/exchange` | CSRF | `{"code", "verifier"}` | `200 {"result": "signed_in", …SessionResponse}` + cookies, as the provider exchange (§2.3) | `404`; `403 insecure_transport`; `410 token_invalid` (unknown, expired or used code, or a verifier whose `S256` challenge does not match: unlike §2.3 a wrong verifier uses the code up); `403 account_disabled`; `429` |

A sign-in stores the passkey's new signature counter and its `last_used_at`. A counter that goes backwards (a copied key) is `401 passkey_rejected`.

**Desktop flow.** The app makes `port`, `state` and the PKCE pair as in §2.3 and opens `{APP_PUBLIC_URL}/passkey-sign-in?port=&state=&challenge=` in the system browser. That page runs the sign-in without a name with `desktop` and navigates to `redirect`; the app's loopback receiver gets `code` (valid 5 minutes) and calls `desktop/exchange`. Adding a passkey happens in the browser too: the app opens `/settings/security?add_passkey=1`.

**Methods body** (§2.3) from v0.22: `"passkeys": {"available": bool, "registered": [{"id": uuid, "name": string, "created_at": ts, "last_used_at": ts|null}]}`, oldest first; `available` is false without a public URL. The data export (§3.4) lists each passkey's `name`, `created_at` and `last_used_at` in `account.json` under `passkeys`, never its key.

---

## 3. Me / profile / avatars / themes

### 3.1 Shapes

`User` (own account; `backend/api/src/auth/user.rs:11-38`; web `web/src/auth/types.ts:20-26`)

| Key | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `email` | string | lower-case |
| `name` | string | |
| `username` | string | v0.22 (§3.1a), without the `@` it is shown with |
| `username_chosen` | bool | v0.22: `false` for a generated username its owner has not answered for yet |
| `avatar_url` | nullable string | `/api/avatars/{user}/{file}` (upload), from v0.29 (GEL-330) also an animated upload, whose `{file}` is a version-8 UUID (RFC 9562; other uploads have version 4): its URL serves the first frame, the animation is at `/api/avatars/{user}/{file}/animated`. The URL keeps the shape of every upload, **or** any `https://…` URL (legacy link). Clients show the still in small avatars and play the animation only in the open profile and under a hovering pointer, never under reduced motion. Web renders with `referrerPolicy="no-referrer"` (`components/Avatar.tsx:42-47`) |
| `created_at` | ts | |
| `bio` | nullable string | ≤ 300 chars, may contain `\n`; inline Markdown (GEL-87) |
| `pronouns` | nullable string | ≤ 40 |
| `status_text` | nullable string | ≤ 80 |
| `accent_color` | nullable string | `#rrggbb` lower-case |
| `banner_color` | nullable string | `#rrggbb` lower-case |
| `banner_url` | nullable string | only `/api/banners/{user}/{file}` |
| `avatar_decoration` | nullable string | `ring` \| `glow` \| `rainbow` \| `stars` |
| `profile_effect` | nullable string | v0.29 (GEL-335): `shimmer` \| `stars` \| `confetti`, drawn by the client on the open card; an unknown value shows as none |
| `card_frame` | nullable string | v0.29 (GEL-335): `line` \| `double` \| `gradient`, as above |
| `card_tinted` | bool | v0.29 (GEL-335): the card's background and border mix in `accent_color`, where its text keeps 4.5:1 |
| `name_font` | nullable string | v0.29 (GEL-82): `italic` \| `bold` \| `light`, all Inter; `null` is the place's own face |
| `name_color` | nullable string | v0.29 (GEL-82): one of the twelve role palette colours (§4.2a, not `none`). On a server the colour of the person's highest coloured role wins |
| `tag` | `ServerTag`, nullable | v0.29 (GEL-98): the server tag the person wears (§4.7). Not in `GET /api/me` |
| `locale` | string | `de` \| `en` (migration 0030, v0.10): the account's language for both clients, push and mail. Missing from servers older than v0.10 |
| `time_format` | string | `auto` \| `h12` \| `h23` (migration 0154, v0.32): the clock times of day are written on; `auto` follows the language. Missing from servers older than v0.32 |

All card keys are always present (serialised `null` when unset, `card_tinted` `false`). Whoever reads the reduced card (§5.7) gets them as unset. Key order on the wire: as listed.

`PublicProfile` (`auth/user.rs:42-51`): same as `User` without `email`, `locale`, `time_format` and `username_chosen`; member lists do not carry `locale` either.

### 3.1a Usernames (v0.22, GEL-269, `backend/api/src/auth/username.rs`)

- 2 to 32 characters of `a–z`, `0–9`, `_` and `.`, no two dots in a row. The server trims, drops a leading `@` and lower-cases before it checks, so `" @Lena "` is `lena`. Codes: `required`, `too_short`, `too_long`, `invalid`, `taken`.
- `taken`: another account has it, or gave it up less than 30 days ago. Its last owner may take it back. The names of a deleted account are free once its row is gone.
- An account changes its username at most twice in 7 days, then `409 username_change_limit`. Picking one in place of a generated one does not count.
- With account mail on, a registration nobody confirmed holds no username: whoever else asks for it gets it, and the pending account gets a generated one. So `taken` never says that an address is registered.
- Generated usernames are the display name in these characters and some digits (`lena.mueller4821`). While `username_chosen` is `false` the clients ask once, in a dialog over the workspace and never during a call, to pick one or to keep it.
- The clients suggest a username from the display name while nobody edited the field: `Lena Müller` becomes `lena.mueller`. Web and desktop follow the same rules (`web/src/auth/username.ts`, `desktop/ui/src/username.rs`).

### 3.2 Endpoints

| Method & path | Web caller | Request | Success | Errors / notes |
|---|---|---|---|---|
| `GET /api/me` | after a (re)connect of the gateway (v0.29, GEL-111); else the session payload is used | — | `200 User` | 401 |
| `PATCH /api/me` | `session.ts:425` | any subset of `{name, username, username_chosen, avatar_url, bio, pronouns, status_text, accent_color, banner_color, banner_url, avatar_decoration, profile_effect, card_frame, card_tinted, name_font, name_color}` (all `Option<String>`, `profile.rs:26-39`, but `card_tinted: Option<bool>`). Absent or `null` = unchanged; `""` = clear (not allowed for `name` and `username`). `username_chosen: true` keeps a generated username, `false` does nothing. | `200 User` (fresh row). Empty/no-op patch returns current user. | `422` codes: name required/too_long/invalid; username as in §3.1a; avatar_url too_long(>2048)/invalid(not `https://host…`)/stale (an `/api/avatars/…` URL other than the current one); bio/pronouns/status_text too_long/invalid (control or bidi chars U+202A–202E, U+2066–2069); colours invalid; banner_url invalid/stale (only `""` or the current value accepted); avatar_decoration invalid; profile_effect/card_frame/name_font/name_color invalid (v0.29). `409 username_change_limit`: nothing of the patch is saved. `401` if the row vanished. |
| `GET /api/users/{id}` | `profile/queries.ts:22` (profile card dialog) | — | `200 PublicProfile`; v0.28 (GEL-320) with `can_message: bool` and `can_friend: bool` for the viewer (§5.6); v0.29 (GEL-102) with `friends_since: ts\|null`, `mutual_servers` and `mutual_friends` (§5.7); v0.29 (GEL-106) with `operator: bool` (§5.7). With `?server={server}` (v0.29, GEL-94) also `server_profile: ServerProfile\|null` (§4.3): what the person set for that server, `null` unless both are members and no operator blocked it. The other fields stay the account's | `404` unless viewer is the user, shares a server, has a DM with them, (v0.11) is their friend, or (v0.30, GEL-146) answers their pending request to join a server (`auth/user.rs`, `card_visible_to_viewer!`) |
| `PUT /api/me/avatar` | `session.ts:450,460` | raw image bytes; web sends 256×256 WebP (quality 0.85), else JPEG 0.85 or PNG (`web/src/auth/avatarImage.ts:2-15,87-114`); `Content-Type` = blob type, server ignores it and sniffs | `200 User` with new `avatar_url` | `400 bad_request` not PNG/JPEG/WebP/GIF or declared size > 256×256; body > 512 KiB → 413 (plain text). v0.29 (GEL-330): a GIF or animated WebP is stored as it is when its headers prove it square, ≤ 512×512, ≤ 200 frames and ≤ 2 MiB (else `400`, over 2 MiB `413`); the server stores a 256×256 PNG of its first frame as the still and answers a URL whose file is a version-8 UUID; a one-frame GIF becomes a still. A second animated upload of the same account while one is decoded: `429 rate_limited`. `429` up bucket / `quota_exceeded`; not optimistic |
| `GET /api/me/avatars` | `profile/queries.ts` (v0.29, GEL-332) | — | `200 [ {file, url, replaced_at} ]` (an animated one's `file` is a version-8 UUID, v0.29): the uploaded avatars the person replaced, newest first, at most 6. Replacing an upload by an upload, a recent one or a link keeps it here; clearing the avatar deletes it | `401` |
| `PUT /api/me/avatar/{file}` | `session.ts` `chooseRecentAvatar` (v0.29) | no body | `200 User`; the recent one is current again, the replaced upload joins the list. No upload quota, not in the `up` bucket | `404` when `{file}` is not in the caller's list |
| `DELETE /api/me/avatars/{file}` | `profile/queries.ts` (v0.29) | — | `204`; the object is deleted | `404` when `{file}` is not in the caller's list |
| `PUT /api/me/banner` | `session.ts:455` | raw bytes, web 960×320 WebP/JPEG | `200 User` with new `banner_url` | as avatar, max 960×320, body ≤ 1 MiB |
| `GET /api/avatars/{user}/{file}` | `<img src>` | cookie | `200` image bytes; `Content-Type` sniffed (`image/png|jpeg|webp`), `Cache-Control: private, max-age=31536000, immutable`, `X-Content-Type-Options: nosniff` (`avatars.rs:327-363`) | `401` without session; `404` unknown/oversized. Any signed-in user may load someone's current avatar; v0.29 (GEL-332): a recent (replaced) one only its owner, others get `404`. |
| `GET /api/avatars/{user}/{file}/animated` | `<img src>`, desktop image cache (v0.29, GEL-330) | cookie | `200` the animated GIF or WebP, same headers and visibility as the still | `404` when `{file}` is not a version-8 UUID, unknown or oversized (> 512×512) |
| `GET /api/banners/{user}/{file}` | `<img src>` | cookie | same headers | `404` unless the viewer reads the whole card (§5.7) |
| `GET /api/server-avatars/{server}/{user}/{file}` | `<img src>` (v0.29, GEL-94) | cookie | same headers | `404` unless it is the member's current picture in that server. Any signed-in user may load it, as the account's |
| `GET /api/server-banners/{server}/{user}/{file}` | `<img src>` (v0.29, GEL-94) | cookie | same headers | `404` unless it is current and the viewer is a member of the server who reads the whole card (§5.7) |
| `GET /api/me/presence` | `presence/mode.ts` (`getPresenceMode`) | — | `200 {"mode":"auto"\|"idle"\|"dnd"\|"invisible","until":"<RFC 3339>"\|null}`; a mode whose end passed reads `auto` | `401 unauthenticated` |
| `PUT /api/me/presence` | `presence/mode.ts` (`setPresenceMode`, account menu) | `{"mode":"dnd","duration":"15m"\|"1h"\|"3h"\|"8h"\|"24h"\|"3d"\|"forever"}`; `duration` defaults to `forever`, `auto` ignores it | `200` as GET; every socket of the account gets `{"op":"pm",…}`, other members see `i`/`d`/offline (protocol-gateway §6.1) | `422 validation_failed` with `fields.mode` `required` \| `invalid`, `fields.duration` `invalid`; `401 unauthenticated`; `403 csrf_invalid` |
| `PUT /api/me/locale` | `pages/AppearanceSettings.tsx` (Sprache) | `{"locale"?: "en", "time_format"?: "auto"\|"h12"\|"h23"}`, at least one; the other stays as it is (`time_format` from v0.32, before it `locale` was required) | `200 {"locale":"en","time_format":"auto"}`; every socket of the account gets `{"op":"lc","l":"en"}` for a language sent and `{"op":"tf","f":"h12"}` for a time format sent (protocol-gateway §3). Push titles and account mail follow the language from the next one on, a time in a push text the time format; mails keep 24 hours | `422 validation_failed` with `fields.locale` `required` (neither field, or `null`) \| `invalid`, `fields.time_format` `invalid`; `401 unauthenticated` (also if the row vanished); `403 csrf_invalid` |
| `GET /api/me/typing-style` (v0.23, GEL-81) | `messages/typingStyle.ts` (Einstellungen → Chat) | — | `200 {"style":"dots"\|"pulse"\|"still"}`, `dots` by default | `401 unauthenticated` |
| `PUT /api/me/typing-style` | same | `{"style":"pulse"}` | `200` as GET; the account's typing frames carry it from the next one on (protocol-gateway §6.2) | `422 validation_failed` with `fields.style` `required` \| `invalid`; `401 unauthenticated` |
| `GET /api/me/display-settings` (v0.32, GEL-244) | `messages/displaySettings.ts` (Einstellungen → Darstellung → Nachrichten) | — | `200 {"autoplay_gifs":true,"link_previews":true,"reactions":true}`, all `true` by default. A v0.31 server answers `404`: clients then show everything and hide the switches | `401 unauthenticated` |
| `PUT /api/me/display-settings` | same | any of the three, e.g. `{"reactions":false}`; an absent one stays as it is | `200` as GET; every socket of the account gets `{"op":"ds"}` (protocol-gateway §3) | `401 unauthenticated` |

### 3.3 Account themes (`backend/api/src/themes.rs`; web `web/src/theme/account.ts:119-240`, `web/src/theme/model.ts:23-30`)

Keys are **camelCase** here (only place in the API). `deny_unknown_fields` on every object: an extra key → `400 bad_request`.

`ThemeDocument`:

| Key | Type | Rule |
|---|---|---|
| `version` | number | must be `2` |
| `revision` | integer | ≥ 0, < 2^53−1; the server's revision you are based on |
| `active` | string | one of the built-ins `dark`, `light`, `light-dark-sidebars`, `high-contrast-light`, `high-contrast-dark` (both v0.32, GEL-248), `system`, `catppuccin`, `catppuccin-latte`, `nord`, `gruvbox`, `tokyo-night`, `everforest`, `kanagawa`, `rose-pine`, `flexoki-light`, `osaka-jade`, `matte-black`, `ristretto` (`BUILTINS`) or the id of an entry in `customThemes` |
| `system` | `{light, dark}` | the themes `system` shows while the device is light and while it is dark: a built-in or an entry in `customThemes`, each of that mode |
| `useServerAccents` | bool | v0.32 (GEL-232): whether the `accent` of a server (§4.1) replaces that of the theme shown while the account is in it; `true` until switched off, also where a `PUT` leaves it out. Not in version 1 |
| `customThemes` | array of Theme, ≤ 50 | unique ids |

`Theme`: `{version: 1 | 2, id: "custom-<uuid>" (exactly 43 chars), name (trimmed non-empty, ≤ 60 chars, no control chars), mode: "light"|"dark", style: "clear"|"soft"|"terminal", colors: {background, panel, surface, rail, text, muted, accent, border, sidebarText?, sidebarMuted?}, gradients?: {background?, sidebar?, accent?}}`; every colour `#` + 6 hex digits. The two sidebar colours come together and only with `version: 2`: text and secondary text on the rail and the sidebars (`panel`, `rail`); the chat then derives its own raised areas from `background` and `surface`.

`gradients` (v0.32, GEL-229) only with `version: 2`, with at least one area: `{to: colour, angle: 0 | 45 | 90 | 135 | 180}`, CSS degrees. The area runs from its colour in `colors` (`background`, `panel`, `accent`) to `to`. The server checks the form, not the contrast; clients do that before they save.

A theme for one device stays on that device (web `localStorage` `gelabber.themes.device`, native `deviceTheme` in `settings.json`) and never reaches the server.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/me/themes/v2` | — | `200 ThemeDocument`, also for a document stored before version 2; account without row → `{"version":2,"revision":0,"active":"dark","system":{"light":"light","dark":"dark"},"useServerAccents":true,"customThemes":[]}` | 401 |
| `PUT /api/me/themes/v2` | full `ThemeDocument` with the `revision` last read; body ≤ 64 KiB | `200 ThemeDocument` with `revision` = old + 1; the account's other sockets get `th` (protocol-gateway §3) | `400 bad_request` invalid document, unknown key, or body > 64 KiB (the JSON extractor maps the length-limit rejection to the envelope, not a plain 413); `409 theme_conflict` when the stored revision ≠ sent revision (or a row exists and sent revision is 0) |
| `GET`, `PUT /api/me/themes` (remove in v0.33) | the document of version 1: no `system`, themes without sidebar colours and gradients | as above with `version: 1`; `light-dark-sidebars` and `high-contrast-light` read as `light`, `high-contrast-dark` as `dark` | as above. A `PUT` keeps what version 1 cannot name: the stored `system` pair, and the sidebar colours and gradients of the themes it still holds |

Web flow: on sign-in `GET`; if `revision === 0` the device's current local choice is imported via a `PUT` (`account.ts:133-140`). Each change is applied locally first, then `PUT`. While a locally cached change is still pending at load, the status line is `Noch nicht synchronisiert.` (`account.ts:93`). On `409` the UI state is `conflict` with `Auf einem anderen Gerät geändert. Deine Änderung bleibt erhalten. Erneut anwenden übernimmt sie auf den aktuellen Stand.`; "retry" does `GET` then re-applies the pending operation and `PUT`s (`account.ts:180-233`). Other failures: `Noch nicht synchronisiert. Deine Änderung ist hier gespeichert.`; load failure: `Themes konnten nicht geladen werden. Bitte erneut versuchen.`; malformed server document: `Unbekanntes Theme-Format vom Server.` / `Unbekanntes Theme-Format.`; deleting the active custom theme falls back to `active: "dark"`.

### 3.4 Deleting the account and exporting its data (v0.10, `backend/api/src/account/`)

**Deleting.** `DELETE /api/me` (CSRF). Body `{"password": string}`, or for an account without a password (§2.3) `{"email": string}` (the account's own address, compared like a login address). v0.22: with two-factor on also `code` (§2.5), checked between 2 and 3 below. v0.22 (GEL-291): `"keep_messages": bool`, whether the person's messages stay for the others without their name; missing answers `422 keep_messages: required`.

v0.22 (GEL-291): `GET /api/me/deletion` answers `200 {"grace_days": int, "due_at": ts|null}`: the days a deletion waits (`API_ACCOUNT_DELETION_GRACE_DAYS`, default 14) and when one confirmed now would be carried out, `null` for at once (0 days). The dialog states that date.

Checks, in this order:

1. `401` without a session.
2. Account with a password: `422 password: required` when empty; `429` while the count of the account's signed-in password checks (`login_session`) is full; `422 password: wrong` (also > 128 chars), counted like a failed login. Account without one: `403 reauth_required` unless the session was signed in less than 10 minutes ago (`REAUTH_WINDOW`; the client offers to confirm with the provider again), then `422 email: required` or `email: wrong`.
3. `409 owns_servers` while the account owns any server, blocked ones included, with `servers: [{id, name, member_count}]` in the envelope (§1.5). The person transfers (§4.2 `POST /api/servers/{id}/transfer`) or deletes each one first.

Success: `202 {"csrf_token"}` with the cookies of a logout. v0.22 (GEL-291): with a grace period the account is first deactivated as below (sessions end with `4401 deleted`; `users.deletion_due_at` is set) and the address gets a mail with the date. A sign-in then answers `403 account_deactivated` with `until`, and the same sign-in with `"restore": true` cancels the deletion and keeps everything. At the date, or at once with 0 days, the account is marked deleted and every session ends (sockets and media tickets close); its sign-in tokens, server memberships (with their roles), the invites it created and its data export are removed; members of its servers get `{"k":"x"}` (protocol-gateway §4.2). From then on it cannot sign in (`401 invalid_credentials`), a password reset sends nothing, `GET /api/users/{id}` and `POST /api/dms` with its id answer `404`, and the address cannot be registered again until the purge is done. A second request answers `401`.

In the background a worker then deletes its messages (replies to them render as `{id, deleted: true}`, mentions as an unknown user) unless `keep_messages` was set, its files not bound to a kept message, avatar and banner, the reactions it gave, and everything else that refers to the account. v0.22 (GEL-291): the account row stays as a tombstone with `name: ""`; kept messages carry `author: {id, name: "", avatar_url: null, deleted: true}`, reply headers `author: {id, name: "", deleted: true}`, and clients show "Deleted user". A DM whose other person stays is kept for them with their own messages: `peer` carries `deleted: true`, the peer gets `{"op":"dm","c":<channel>}`, and writing there answers `409 peer_deleted`. A DM whose other side is deleted too, and a message request, is removed with both sides' messages (the peer gets `{"op":"dm","c":<channel>}`, its rediscovery reloads `/api/dms` without the channel, and the channel's routes answer `404`). Bans it issued stay with `banned_by: null` (§4.3). Its feedback stays for the operators without its images and without a link to the account; replies it wrote as an operator stay as operator replies without an author. With account mail on, the address gets a "your account was deleted" mail in the account's language when the purge is done.

**Deactivating** (v0.22, GEL-287). `POST /api/me/deactivate` (CSRF) takes the body of `DELETE /api/me` and runs its checks 1–3 in the same order, two-factor `code` included. Success: `200 {"csrf_token"}` with the cookies of a logout. In one transaction `users.deactivated_at` is set, every session and every two-factor sign-in ticket is removed; then sockets close with `4401 signed_out` and media tickets end. Everything else stays: memberships, roles, friends, requests, blocks, messages, DMs, files and settings. While deactivated, `GET /api/users/{id}` and the server member rows carry `"deactivated": true` (always present from v0.22, `false` otherwise); `POST /api/dms`, a friend request (by id or username) and a server transfer to it answer `409 user_deactivated`; existing DMs stay; reaction notices and operator mails no longer reach it.

Sign-in with a first factor (`/api/auth/login`, `/verify-email`, `/password-reset/confirm`, the provider `start` body, and a passkey's `login/finish` without a ticket) takes `"restore": bool` (default `false`). A deactivated account answers `403 account_deactivated` once the factor is proved (right password, valid token, known identity) and before anything changes: the token is not used up and the password not set. With `"restore": true` the sign-in goes on and the session it ends with clears `deactivated_at`; with two-factor on, `/login/mfa` does. A provider flow keeps `restore` from `start` to its end: the web callback sends a refused sign-in to `/login?oidc_error=account_deactivated&provider={id}`, the desktop exchange answers `403 account_deactivated`. An account an operator disabled answers `account_disabled` with or without `restore`.

**Exporting.** `ExportView`: `{state: "pending"|"running"|"ready"|"failed", requested_at: ts, finished_at: ts|null, expires_at: ts|null, size_bytes: int|null}`, and from v0.22 (GEL-331) `options: ExportOptions`, `failure: "too_large"|"internal"|null` and `can_request_at: ts|null`.

- `ExportOptions`: `{account: bool, messages: bool, files: bool, servers: bool}`, the parts the request chose.
- `failure` says why a `failed` export failed: `too_large` (the archive would exceed `max_bytes`) or `internal` (every attempt failed). It is `null` for a failure from before v0.22.
- `can_request_at` is set while the export is `ready`: 24 h after `requested_at`, or `expires_at` if that is sooner. From then on a new one can be requested beside the download.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/me/export` | — | `200 {"export": ExportView \| null, "mail": bool, "max_bytes": int}`; `mail` as `GET /api/auth/mail`; `max_bytes` (v0.22) is `API_EXPORT_MAX_BYTES`. A ready export past `expires_at` shows as `null` | `401` |
| `POST /api/me/export` | `ExportOptions` (v0.22); a part left out is `true` | `202 {"export": ExportView, "mail": bool, "max_bytes": int}` with `state: "pending"`; replaces a `failed` export and a ready one past `can_request_at` (its archive is deleted) | `401`; `422 options: required` (every part is `false`); `409 export_pending` (one is `pending` or `running`); `429 rate_limited` with `retry_after`/`Retry-After` = seconds until the ready export's `can_request_at` |
| `GET /api/me/export/download` | — | the ready archive, `application/zip`, `Content-Disposition: attachment; filename="gelabber-export-YYYY-MM-DD.zip"` (UTC date of `finished_at`). Redirect mode: `307` to MinIO, `Vary: Cookie`, `Cache-Control: private, no-store`; proxy mode: `200`/`206` stream as an attachment download (§9.2) | `401`; `404` (none ready, or past `expires_at`); `416` |

While an export is `pending` or `running`, clients poll `GET /api/me/export` (the web every 10 s while the page is visible). A build that fails is retried a minute later and is `failed` after its third attempt. An archive larger than `API_EXPORT_MAX_BYTES` (default 10 GiB) is `failed` at once. A ready archive is kept `API_EXPORT_RETENTION_HOURS` (default 168) and then deleted. With account mail on, the account gets a mail when it is ready that links to `/settings/security` (no token: the download needs the session). A native client streams the download to the file the person picked rather than holding it in memory.

**Archive layout.** `README.txt` is always there; the other entries follow `ExportOptions`:

- `account`: `account.json`, `profile/`, `feedback.json`, `operator_messages.json`, `join_requests.json` (v0.30, only if there are any), `events.json` (v0.32, only if there are any)
- `messages`: `messages/`, `followed_posts.json` (v0.32, only if there are any), `scheduled_messages.json` (v0.23, only if there are any), `reactions.json`, `poll_votes.json` (v0.23), `bookmarks.json` (v0.24), `pins.json` (v0.25), `dm_list.json` (v0.28, only if there are any), `missed_calls.json` (v0.32, only if there are any), `whiteboard.json` (v0.32, only if there are any)
- `files`: `files/`, `feedback/`
- `servers`: `servers/`

Stored (uncompressed) ZIP entries. JSON is UTF-8 and pretty-printed; times are RFC 3339 UTC.

```
README.txt                                  the chosen parts with their entries and the parts left out,
                                            in the account's language
account.json                                { id, email, name, username (v0.22), created_at, email_verified_at,
                                              terms_accepted_at, age_confirmed_at (v0.22), bio, pronouns,
                                              status_text, accent_color, banner_color, avatar_decoration,
                                              profile_effect, card_frame, card_tinted (v0.29),
                                              notifications_hide_content, locale, time_format (v0.32), operator_badge: bool | null (v0.29, GEL-106; null: never chosen),
                                              themes: <account theme document | null>,
                                              notification_settings: [ {scope_kind, scope_id, level, muted, muted_until, voice, suppress_everyone, updated_at} ],
                                              display_settings: {autoplay_gifs, link_previews, reactions},  // v0.32 (GEL-244)
                                              sessions: [ {client, os, created_at, last_used_at} ],   live sessions only
                                              servers: [ {id, name, owner: bool, joined_at, nickname, bio, pronouns,
                                                          roles: [ {id, name, self_assignable: bool} ]} ],
                                                                 nickname (GEL-91), bio and pronouns (GEL-94) v0.29: as set for that server, else null;
                                                                 roles v0.31 (GEL-729): the person's own there, by position;
                                                                 self_assignable: members pick the role themselves (§4.2a)
                                              active_weeks: [ {server_id, server_name, weeks: ["YYYY-MM-DD"]} ],
                                                                 v0.32 (GEL-288): the Mondays of the weeks, at most 13, in which the
                                                                 person wrote or joined voice there; also servers they left
                                              invites: [ {code, server_id, created_at, expires_at, max_uses, uses,
                                                          roles: [ {id, name} ]} ],                 roles v0.30 (GEL-127)
                                              friend_code: string | null,                               v0.11
                                              friends: [ {id, name, at} ],                               at = since
                                              friend_requests: { incoming: [ {id, name, at} ],
                                                                 outgoing: [ {id, name, at} ] },       pending only
                                              blocks: [ {id, name, avatar_url, created_at} ],            v0.11, newest first
                                              nicknames: [ {id, name, nickname, updated_at} ],           v0.28, oldest change first
                                              message_requests: bool,                                    v0.28 (GEL-320), §5.6
                                              card_friends_only: bool,                                   v0.29 (GEL-102), §5.6
                                              friend_requests_from: "everyone" | "servers" | "code" | "none",   v0.28 (GEL-320), §5.6
                                              gif_favourites: [ {gif, created_at} ],                     v0.23
                                              content_acknowledgements: [ {server_id | null, channel_id | null,
                                                          content_warning: "spoiler" | "adult" | null, created_at} ],
                                                                 v0.32 (GEL-264), §4.3a: the confirmed notices, oldest first;
                                                                 of a channel with its warning, or of an 18+ server
                                              bots: [ {id, name, server_id, created_at, token_last_used_at} ],
                                                                 v0.32 (GEL-292): the bots the person created that still exist;
                                                                 token_last_used_at to about 5 minutes, or null
                                              webhooks: [ {id, name, server_id, channel_id, created_at} ] }
                                                                 v0.32 (GEL-337): the webhooks the person created that still
                                                                 exist, without their addresses
profile/avatar.<ext>, profile/banner.<ext>  uploaded images only; ext png | jpg | webp | gif | bin from the stored type
profile/avatar-animated.<ext>               v0.29 (GEL-330): the animation of an animated avatar, next to its still
profile/recent-avatars/<file>.<ext>         v0.29 (GEL-332): the recent avatars, an animated one also as <file>-animated.<ext>; account.json lists them as recent_avatars: [ {file, replaced_at, animated} ]
profile/servers/<server-id>/avatar.<ext>, profile/servers/<server-id>/banner.<ext>
                                            v0.29 (GEL-94): the pictures set for that server
messages/servers/<server-id>/<channel-id>.json
messages/dms/<channel-id>.json              a DM or group the person wrote in; v0.28 (GEL-707): also every group they are
                                              a member of, with no messages of theirs
scheduled_messages.json                     v0.23: { messages: [ {id, channel_id, target, created_at, send_at, failure, content,
                                              reply_to, attachments} ] } as in §6.3a, attachments as in a channel file
reactions.json                              [ {message_id, channel_id, emoji} ]
poll_votes.json                             [ {message_id, channel_id, answer, created_at} ]                 v0.23
followed_posts.json                         v0.32 (GEL-272), only if there are any: [ {post_id, forum_id, server_id, following: bool} ],
                                              the forum posts the person follows, or (false) stopped following
bookmarks.json                              [ {message_id, channel_id | null, remind_at | null, created_at} ]
                                            v0.24, newest first; channel_id null: the message is deleted
pins.json                                   v0.25: { pins: [ {message_id, channel_id, pinned_at} ],
                                              views: [ {channel_id, seen_at} ] }, both newest first;
                                              pins: what the person pinned and is still pinned;
                                              views: when they last opened a channel's or DM's pin list
dm_list.json                                v0.28, only if there are any: [ {channel_id, pinned_at | null, closed_at | null} ],
                                              the DMs the person pinned or closed in their list, newest first
files/<attachment-id>/<file name>           every file the person sent with a message or scheduled
feedback.json                               the person's feedback with the replies to it (below)
join_requests.json                          v0.30 (GEL-146), only if there are any: [ {server_id, server_name, decision, decided_at} ],
                                              the person's requests to join a server that were accepted or
                                              declined in the last 30 days, newest first
events.json                                 v0.32 (GEL-280), only if there are any:
                                              { created: [ {id, server_id, server_name, channel_id, title,
                                                description, starts_at, ends_at | null, created_at} ],
                                              going: [ {id, server_id, server_name, title | null, marked_at} ] },
                                              the events the person planned and is going to; title null: they no
                                              longer see the event's voice channel
feedback/<feedback-id>.<ext>                the image of a feedback entry; ext png | jpg | webp from the stored type
servers/<server-id>.json                    v0.22: a server the person owns (below), blocked ones included
```

A channel file:

```json
{ "channel": { "id", "name", "kind", "server": {"id","name"} | null, "peer": {"id","name"} | null,
               "members": [ {"id","name","joined_at"} ],                                    v0.28, a group only (GEL-311)
               "forum": {"id","name"}, "opened_at" },                                       v0.32, a post only (GEL-272)
  "messages": [ { "id", "created_at", "edited_at", "content", "reply_to", "gif",
                  "poll": <Poll> | null, "system": {"kind", "params"} | null,                            v0.23
                  "attachments": [ {"id","filename","content_type","size_bytes","path": "files/<id>/<file name>" | null,
                                     "voice": {"duration_ms","waveform"} | null} ] } ] }
```

- A post's `name` is its title; `opened_at` is there only when the person opened it. Such a post has a file also without a message of theirs.
- Only messages the person wrote, in `(created_at, id)` order, also in servers they have left.
- `<file name>` is the attachment's name made safe as one path part: path separators, characters Windows forbids (`<>:"/\|?*`) and control characters become `_`, it is cut to 200 bytes, leading and trailing dots and spaces go, a Windows device name (`CON`, `COM1`, …) gets a leading `_`, and an empty name becomes `file`. `path` is `null` when the request left `files` out, or when the object was gone while the archive was built.
- Push endpoints and keys, the password hash, session tokens and other people's messages are never part of it.

`feedback.json` (v0.10, #542), the person's entries in `(created_at, id)` order:

```json
[ { "id", "kind": "idea"|"problem"|"praise", "status": "open"|"done", "created_at", "text",
    "context": { "client", "os", "app_version", "locale", "page" },
    "image": "feedback/<id>.<ext>" | null,
    "diagnostics": object | null,
    "messages": [ { "from": "you"|"operators", "text", "created_at" } ] } ]
```

Operator replies are included without the operator's name. `image` is `null` without an image, when the request left `files` out, or when the object was gone while the archive was built. `diagnostics` (v0.25, GEL-190) is the JSON the person sent along.

`servers/<server-id>.json` (v0.22, GEL-331):

```json
{ "id", "name", "created_at",
  "settings": { "icon_url", "default_notify_level", "member_permissions": [Permission],
                "afk_channel_id", "afk_timeout_s", "system_channel_id", "join_approval",
                "adult": bool,                                    v0.32 (GEL-264)
                "accent": string|null,                            v0.32 (GEL-232)
                "welcome": { "text", "updated_at" } | null,
                "mention_limit", "blocked_name_words", "wait_minutes", "min_account_age_days",
                "directory": { "listed", "description", "language", "topic", "join_mode" } | null },
  "template": { "code", "created_at", "updated_at" } | null,      v0.30 (GEL-142)
  "roles": [ServerRole],
  "categories": [Category],
  "channels": [ { "id", "category_id", "name", "topic", "content_warning", "kind", "created_at",
                  "limited", "role_ids", "single_members": int,
                  "send_limited", "send_role_ids" } ] }
```

Nothing in it is about the other members: no names, no ids and no role assignments. `single_members` is how many single members a limited channel is opened to. A channel's `topic` has "@…" for each member it mentions.

### 3.5 Feedback (v0.10, #542, `backend/api/src/feedback/person.rs`)

People send feedback (an idea, a problem or praise, a text and one optional image) to the operators of the instance and read the replies as small threads. The feature is on while `API_OPERATOR_EMAILS` names at least one address. Every route needs a session (`401`). While the feature is off, every route but the status route answers `404 not_found` as an unknown route would, before the session is checked. Mutations pass the CSRF check (§1.4). There is no switch of its own (deploy/README.md "Feedback"). Servers older than v0.10 answer `404` on the status route too: clients read that as off. Entries from the public form that nobody confirmed yet belong to nobody here. The operator routes (`/api/operator/feedback*`) and the public form (`/api/public/feedback*`) are web-only. There is no gateway frame (see **Polling**).

**Shapes.**

```json
Entry   { "id", "kind": "idea"|"problem"|"praise", "status": "open"|"done", "text",
          "created_at", "last_activity_at",
          "image": { "url": "/api/feedback/<id>/image", "content_type": "image/png"|"image/jpeg"|"image/webp", "size": int } | null,
          "context": { "client": "web"|"desktop"|"form", "os": string|null, "app_version": string|null,
                       "locale": "de"|"en", "page": string|null },
          "unread": bool,
          "messages": [Message] }
Message { "id", "from": "you"|"operators", "text", "created_at", "new": bool }
```

- `unread` is true while the entry holds an operator reply the person has not read; `new` marks those replies. Operators stay unnamed: their replies read "Betreiber" / "Operators".
- `messages` are in thread order (`created_at`, `id`). `context.os`, `app_version` and `page` are `null` only for `client: "form"`, which signed-in people never see.
- A person's reply on a `done` entry opens it again; an operator's reply leaves it done.
- The `context` a client sends is all required and nothing else goes along. The native app sends `client: "desktop"`, its build's system as `os`, `CARGO_PKG_VERSION` as `app_version`, the interface language as `locale` and the route's path as `page`.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/feedback/status` | — | `200 {"enabled": bool, "unread": int}`; `unread` counts the caller's entries with `unread: true`. While the feature is off `enabled` is `false` and `unread` 0, never `404`. | `401` |
| `POST /api/feedback/images` | the raw image bytes, at most 5 MiB (5,242,880 bytes); the type is read from the bytes, any `Content-Type` passes (clients send the image's) | `201 {"image": uuid}` | `404` off; `413` over 5 MiB (plain text, §17; clients check the size first); `422 image: invalid` (not PNG, JPEG or WebP by its bytes, or declaring more than 8192 px on a side); the staged upload expires after 10 minutes unclaimed; `429 rate_limited` (`up`, or the `feedback` bucket is already full, so a doomed entry costs no quota); `429 quota_exceeded` |
| `POST /api/feedback` | `{"kind", "text", "image": uuid?, "diagnostics": object?, "context": {"client": "web"\|"desktop", "os", "app_version", "locale", "page"}}` | `201 Entry` (`messages: []`) | `404` off; `422` with field codes below; `429 rate_limited` (`feedback`) |
| `GET /api/feedback?offset=` | `offset` ≥ 0, default 0 | `200 {"entries": [Entry], "total": int}`, 20 per page, latest activity first (`last_activity_at DESC, id DESC`) | `404` off; `422 offset: invalid` |
| `POST /api/feedback/{id}/messages` | `{"text"}` | `201 Message` (`from: "you"`, `new: false`) | `404` off, unknown, someone else's; `422 text: required\|too_long\|invalid`, `text: too_many` once the thread holds 200 messages; `429 rate_limited` (`feedback_reply`) |
| `POST /api/feedback/{id}/read` | `{"through": <id of the entry's newest message on screen>}` | `204` | `404` off, unknown, someone else's; `422 through: required` (no body, or none named; servers before v0.14.1 read all replies then), `422 through: invalid` (no uuid, or no message of this entry); `400 bad_request` (a body that is no JSON object) |
| `GET /api/feedback/{id}/image` | — | the image, as `ATTACHMENT_DELIVERY` says (§9.2): redirect mode `307` to MinIO with `Vary: Cookie` and `Cache-Control: private, max-age=<rest of the signed link's window>`; proxy mode `200`/`206` with `Content-Type` of the image, `Content-Disposition: inline`, `X-Content-Type-Options: nosniff`, `Cache-Control: private, max-age=31536000, immutable` (the URL never changes its content) | `404` off, unknown, someone else's, or no image; `416` |

**Field codes of `POST /api/feedback`.** Every bad field is named at once: `kind: invalid` (not `idea`, `problem` or `praise`); `text: required` (empty after trimming), `too_long` (over 4,000 characters, counted as Unicode scalar values after trimming; CRLF and a lone CR count as one line break, as a form's `maxlength` does) or `invalid` (a control character other than line feed, carriage return or tab); `image: invalid` (no uuid, not an image the caller staged, or used or expired already); `diagnostics: invalid` (no JSON object) or `too_large` (over 256 KiB as compact JSON); `client: invalid` (not `web` or `desktop`); `os: invalid` (not one of `linux`, `windows`, `macos`, `android`, `ios`, `other`); `app_version: invalid` (not `^[0-9A-Za-z.+-]{1,32}$`); `locale: invalid` (not `de` or `en`); `page: invalid` (must start with `/` but not `//`, at most 300 characters, no `?`, `#`, whitespace or control character: clients strip query and fragment). The text is stored trimmed, with its line breaks as `\n`. A reply's text follows the same rules.

**Sending with an image.** Upload the image only when the person presses "Senden", right before `POST /api/feedback`: a staged image that no entry claims within 10 minutes is deleted, and its id is then `image: invalid`. The upload counts against `up` and the daily upload quota; use the attachment upload timeout, not the default request timeout (the native app sets `UPLOAD_TIMEOUT` on that one request: a 5 MiB image on a slow line takes longer than the 10 s default). A failed `POST /api/feedback` leaves the staged image to expire.

**Diagnostics (v0.25, GEL-190).** For a problem the clients offer "Diagnose mitschicken", off by default, while the diagnostics of a call exist: their diagnostics export, without addresses, ICE candidates, tokens and device names, with the oldest samples dropped until it fits. The dialog shows the exact JSON. The answer and the sender's list do not carry it. Operators see `"diagnostics": {"url", "size"} | null` on the entry and load `GET /api/operator/feedback/{id}/diagnostics` as a file. It goes with the entry and with the sender's account.

**Reading.** Once the list has rendered, the client calls `POST /api/feedback/{id}/read` for each entry with `unread: true`, with `through` set to the id of that entry's last message in the list it shows, then reads the status again for the dot. Replies up to `through` count as read; an operator reply that arrived after the list was loaded keeps the entry unread, so it shows as new on the next load. The "Neu" marks stay on screen for the rest of the visit.

**Mail.** With account mail on, the first operator reply the person has not read sends a mail pointing to Einstellungen → Feedback; further replies send none until the person has read them (`Notice` budget, 30 per address and hour).

**Polling.** There is no gateway frame for feedback. The clients (web and native app) read the status on start, when the window gets the focus back, every 5 minutes and after the person's own changes (a sent entry, a reply, the read calls); the dot on the user menu shows while `unread > 0`.

---

## 4. Servers, categories, channels, members

### 4.1 Shapes

`Permission` names, in the canonical order the server serialises (`servers/permissions.rs`, `Permission::ALL`): `administrator`, `view_channels`, `manage_server`, `moderate_members`, `create_invites`, `manage_channels`, `manage_messages`, `pin_messages`, `mention_everyone`, `send_messages`, `send_files`, `add_reactions`, `embed_links`, `read_history`, `join_voice`, `speak`, `camera`, `voice_activity`, `go_live`. Bits: manage_server 1, manage_channels 2, send_messages 4, send_files 8, join_voice 16, go_live 32, manage_messages 64, mention_everyone 128, moderate_members 256, administrator 512, create_invites 1024, add_reactions 2048, embed_links 4096, read_history 8192, speak 16384, camera 32768, voice_activity 65536, view_channels 131072, pin_messages 262144 (v0.24, GEL-116; no migration gives it to anyone, `manage_messages` includes it). New server default member mask = `view_channels, create_invites, send_messages, send_files, add_reactions, embed_links, read_history, join_voice, speak, camera, voice_activity, go_live` (261180); migration 0058 gave every existing server `create_invites`, migration 0059 gave every base role `read_history` and every role with `send_messages` `add_reactions` and `embed_links` (custom roles with it also `read_history`), migration 0060 gave `speak`, `camera` and `voice_activity` to every base role and custom role with `join_voice` (GEL-84), migration 0064 gave `view_channels` to every base role and every custom role (GEL-103). Owner always holds all nineteen. Without `view_channels` (from the base role or any custom role) a member sees no channel and no category at all, single-member access included; with it each channel's own list applies. The owner and administrators see every channel. Custom roles created later start without it, like without every other flag. `join_voice` alone lets a member join a voice channel and listen; `speak` lets the microphone be sent, `camera` the camera, and without `voice_activity` the clients open the microphone only by push-to-talk in that server (enforced in the clients only).

German labels (`web/src/servers/permissions.ts:6-51`):

| id | label | hint |
|---|---|---|
| view_channels | Kanäle sehen | Ohne dieses Recht sieht man keinen Kanal. Mit ihm gilt der Zugriff jedes Kanals. |
| manage_server | Server verwalten | Umbenennen, Einladungen, Rollen unter der eigenen ändern. |
| manage_channels | Kanäle verwalten | Kategorien und Kanäle anlegen, umbenennen, löschen. |
| manage_messages | Nachrichten löschen | Nachrichten anderer löschen, ihre Linkvorschauen entfernen und Nachrichten anpinnen. |
| pin_messages | Nachrichten anpinnen | Nachrichten im Kanal anpinnen und wieder abpinnen. |
| mention_everyone | @everyone und @here | Alle Mitglieder auf einmal erwähnen und benachrichtigen. |
| create_invites | Einladen | Einladungslinks erstellen. Links, die schon da sind, gelten weiter, auch wenn das Recht wegfällt. |
| send_messages | Nachrichten schreiben | In Textkanälen schreiben. |
| send_files | Dateien senden | Anhänge hochladen. |
| add_reactions | Reagieren | Mit Emojis auf Nachrichten reagieren, auch ohne Nachrichten schreiben zu dürfen. Die eigene Reaktion lässt sich immer zurücknehmen. |
| embed_links | Link-Vorschauen | Links in den eigenen Nachrichten bekommen eine Vorschau mit Titel und Bild. |
| read_history | Verlauf lesen | Nachrichten von vor dem eigenen Beitritt lesen, durchsuchen und ihre Dateien sehen. Ohne das Recht beginnt der Verlauf beim Beitritt. |
| join_voice | Sprachkanälen beitreten | Sprachkanälen beitreten und dort zuhören. |
| speak | Sprechen | Im Sprachkanal sprechen. Ohne diese Berechtigung hören Mitglieder nur zu. |
| camera | Kamera | Im Sprachkanal die Kamera einschalten. |
| voice_activity | Sprachaktivität | Das Mikrofon öffnet sich, sobald man spricht. Ohne diese Berechtigung gilt in diesem Server nur Push-to-Talk. |
| go_live | Live gehen | Im Sprachkanal einen Bildschirm oder ein Fenster für alle dort zeigen. |

`ServerView` (`servers/mod.rs:69-79`; web `Server`, `web/src/servers/types.ts:20-33`):

| Key | Type |
|---|---|
| `id` | uuid |
| `name` | string (1..=100) |
| `owner_id` | uuid |
| `icon_url` | nullable string `/api/server-icons/{server}/{file}` |
| `banner_url` | nullable string `/api/server-banners/{server}/{file}` (v0.30, GEL-130) — 3:1, shown behind the name above the channels and on the invite page, not in the directory |
| `description` | string (v0.30, GEL-130), one line of at most 300 characters, `""` for none — the same text as the listing's (§4.7). |
| `created_at` | ts |
| `role` | `"owner"` \| `"member"` |
| `permissions` | Permission[] — caller's effective set (all eight for owner), as the roles grant it: a timeout leaves it unchanged |
| `member_permissions` | Permission[] — mask every non-owner holds |
| `default_notify_level` | `"all"` \| `"mentions"` (v0.21, GEL-203) — the notification level of a member without a setting of their own for the server (§8.1), chosen with `manage_server`. Missing from older servers: read as `"all"` |
| `afk_channel_id` | nullable uuid (v0.25, GEL-198) — the voice channel idle members of the other voice channels are moved to; null: nobody is moved. Also sent to members who do not see the channel |
| `afk_timeout_s` | `300` \| `900` \| `1800` \| `3600` (v0.25, GEL-198) — after how long without input or speech, 900 at first |
| `system_channel_id` | nullable uuid (v0.30, GEL-138) — the text channel that gets a line when someone joins (§6.5); null: no lines. A new server starts with its text channel, an older one with null; deleting the channel sets null. Also sent to members who do not see the channel |
| `blocked` | bool (v0.10) — an operator blocked the server (§4.5). Missing from servers older than v0.10: read as `false` |
| `timeout_until` | nullable ts (v0.20, GEL-113) — when the caller's timeout in the server ends (§4.3); `null` without one |
| `waiting_until` | nullable ts (v0.20, GEL-157) — when the caller's waiting period as a new member ends (§4.3); `null` while they do not wait, always for the owner and holders of a custom role that members cannot pick themselves (v0.30, §4.2a) |
| `joins_pause` | nullable `{until: nullable ts, dms: bool}` (v0.20, GEL-157) — the server's active pause of joins (§4.3), for callers holding `manage_server` or `moderate_members` (the owner included); `null` for everyone else and without an active pause. `until: null` lasts until resumed |
| `join_approval` | bool (v0.30, GEL-153) — new members need approval (§4.4), off at first. |
| `join_request_prompt`, `join_message_required` | nullable string, bool (v0.30, GEL-153) — what a request to join is asked, by link or directory; the same values as the listing's `request_prompt` and `message_required` (§4.7) |
| `role_choice` | bool (v0.30, GEL-163): the caller has not yet closed the step "Rollen wählen" of their join (§4.2a). |
| `needs_rules` | bool (v0.30, GEL-160): the caller has to accept the server's rules before they take part (§4.3); never for the owner. |
| `accent` | nullable string `#rrggbb` in lower case (v0.32, GEL-232): the accent colour the server suggests. While the server is open, except in its settings, clients draw their theme with it in place of its own accent, moved until ink reads on it at 4.5:1 as "Kontraste verbessern" does; `useServerAccents` (§3.3) switches that off. A v0.31 server omits it; clients then offer no field (remove in v0.33) |
| `adult`, `adult_notice` | bool (v0.32, GEL-264, §4.3a): the server is marked "18+", and the caller still has to confirm its notice. A v0.31 server omits both; clients then offer neither the switch nor a channel's content warning (remove in v0.33) |
| `rail_folder` | `null` or `{id: uuid, name: string\|null, color: string\|null}` (v0.31, GEL-192): the folder the caller keeps the server in on their own rail. `name` has up to 32 characters, without one the clients list the servers' names; `color` is a name of the role palette. `GET /api/servers` answers in the rail's order, a folder's servers next to each other, so a v0.30 client shows the order and no folders. A v0.30 server omits the key and keeps no arrangement, and the clients then offer none (remove in v0.32) |
| `stats_since` | ts (v0.32, GEL-288): since when the server's statistics count (§4.4b). A v0.31 server omits it and has none, and the clients then hide "Statistik" (remove in v0.33) |
| `webhooks` | `true` (v0.32, GEL-337): the server has webhooks (§4.12). A v0.31 server omits it, and the clients then hide "Integrationen" (remove in v0.33) |

`Category` (`servers/channel.rs`): `{id, server_id, name, starter_key?: string, created_at, limited: bool, role_ids: uuid[], send_limited: bool, send_role_ids: uuid[]}`. The two lists (v0.19, GEL-95) work as on a channel, without single members: `limited`/`role_ids` say who sees the category, `send_limited`/`send_role_ids` who writes or speaks in channels created in it; `limited: true` with `role_ids: []` is "Nur Inhaber". A new channel in the category starts with each list its create body gives none of the fields of; channels already in it keep their own lists until `apply-access`, and moving a channel in or deleting the category changes no channel's lists. The server detail lists a category that holds a channel the caller sees (single members of a channel included), or that holds no hidden channel and is open to the caller by its own list; a member without `view_channels` gets no category and no channel at all (GEL-103). A category without these fields (a server before v0.19) is open.
`starter_key` (v0.30, GEL-115) marks the categories and channels a new server starts with, until they are renamed: `text_channels`, `voice_channels` on a category, `general`, `living_room` on a channel. `name` is what the server stores, in the language of whoever created it; a client shows its own reader's word for a key it knows and `name` for any other. A rename clears the key: `name` in a `PATCH` clears it when it differs from the stored name, and `starter_key: ""` clears it in any case. A client that shows the translated name sends `name` only when the user changed it, together with `starter_key: ""`. Servers created before v0.30 have no keys. The first channels have the `created_at` of their server (to the microsecond, the second one 1 µs later; a few milliseconds later on v0.29), so a channel made more than a second after the server is one somebody added. Push notifications name these channels in the recipient's language; the audit log and the data export keep the stored name.

`Channel` (`servers/channel.rs`): `{id, server_id: uuid (nullable; null only for DM channels), category_id: nullable uuid, name, starter_key?: string, kind: "text"|"voice"|"dm"|"forum"|"media"|"post", created_at, limited: bool, role_ids: uuid[], member_ids: uuid[], send_limited: bool, send_role_ids: uuid[], user_limit: 1..99 \| null, audio_quality: "standard"\|"high"\|"music", topic: string \| null, content_warning: "spoiler" \| "adult" \| null, parent_id?: uuid, require_tag?: true, tags?: ForumTag[]}`. `forum` and `post` with the last three fields (v0.32, GEL-272) are in §6.6; a client that did not say it knows them gets neither. `content_warning` (v0.32, GEL-264) is what people confirm before they first open a server's channel (§4.3a), a post's is its forum's, `null` without one and in a DM. `topic` (v0.31, GEL-186) says what a server's channel is for: 1–1024 characters in the formatting of messages (ui-chat §11), `null` without one and in a DM. It mentions nobody and gets no link previews. A server before v0.31 leaves the field out, and clients then offer none (remove in v0.32). The audit log records a change as `"channel_topic": {"old": null, "new": null}`, without the text. `user_limit` and `audio_quality` (v0.25, GEL-158) are a voice channel's; others have `null` and `"standard"`. The limit counts people, not devices (protocol-gateway §5.2). The quality caps what a member's microphone sends: 128, 192 or 256 kbit/s; economy mode caps lower, "Original / Musik" sends 510 kbit/s in every channel. `limited`/`role_ids` (v0.10) and `member_ids` (v0.19, GEL-99) say who sees the channel: everyone with `view_channels`, or the owner, administrators, and among members with `view_channels` the holders of one of `role_ids` and the single members in `member_ids` (GEL-103). A limited channel with neither roles nor members is "Nur Inhaber": the owner and administrators alone. `member_ids` is sorted by user id and empty when the channel is not limited; leaving the server, a kick or a ban removes a member from it for good (a rejoin does not bring the access back). A channel without `member_ids` (a server before v0.19) has none. `send_limited`/`send_role_ids` (v0.19, GEL-92) say who writes in a text channel or speaks in a voice channel: everyone who sees it, or the owner, administrators and holders of one of `send_role_ids`; `send_messages` and `speak` still apply on top. Both role id lists are sorted by id and empty when the list is not limited; a limited list whose last role was deleted stays limited with `[]`. DMs are never limited. A channel without `send_limited` (a server before v0.19) is open. The chat of a voice channel follows `send_messages` alone. Clients decide "talks in" from the server detail: `role: "owner"`, `administrator` in `permissions`, the channel's `send_limited`/`send_role_ids` and the caller's own `role_ids` in `members`.
`Member` (`servers/mod.rs:100-118`, flattened): `{user_id, name, username (v0.22), avatar_url: nullable, joined_at: ts, status_text: nullable, accent_color: nullable, avatar_decoration: nullable, name_font: nullable (v0.29), name_color: nullable (v0.29), tag: ServerTag|null (v0.29, §4.7), role: "owner"|"member", timeout_until: nullable ts, nickname: nullable (v0.29), server_avatar_url: nullable (v0.29)}`. `nickname` (v0.29, GEL-91) is the name and `server_avatar_url` (v0.29, GEL-94) the picture the member chose for this server (§4.3), shown there in place of `name` and `avatar_url`, which stay the account's. They are `null` in the join event `{"k":"j"}`. The member event `{"k":"m","profile":…}` carries `"nickname"` and `"server_avatar_url"` from v0.29 as well: the member's current ones in that server, on a profile change and after a change of what they show there (a banner, about text or pronouns too: read an open card again). `timeout_until` (v0.20, GEL-113) is when the member's timeout ends (§4.3). A caller with `moderate_members` gets it for every member, everyone else only on their own row; it is `null` on every other row and in the join event `{"k":"j"}`.
`ServerDetail` (`servers/mod.rs:121-128`): `ServerView` fields flattened + `categories: Category[]`, `channels: Channel[]`, `members: Member[]`, v0.23: `emoji: ServerEmoji[]` (§4.8; missing from older servers), v0.30: `welcome: {text, updated_at}` or `null` (GEL-156), `directory_join_mode: "open"|"request"|null` (GEL-168): how strangers join while they find the server in the directory (§4.7), `null` while they do not (directory off, not listed, delisted or blocked), `"request"` whatever the listing says while new members need approval (GEL-153). When it changes, members get the `a` event; `rules: {text, required, version}` or `null` (GEL-160, §4.3), v0.32: `channel_notices: uuid[]` (GEL-264, §4.3a): those of `channels` whose content warning the caller still has to confirm.

`welcome` is the text on top of the server's overview: 1–2000 characters in the formatting of messages (ui-chat §11), written with `manage_server`. Its tokens name channels and the server's emoji; those of people and roles mention nobody. `updated_at` moves only when the text changes, so a client that lets the reader collapse the text keeps that value and shows a newer text again. The audit log records a change as `"welcome_text": {"old": null, "new": null}`, without the text. The invite preview, the directory and `ServerView` do not carry it.

Ordering (server-side, the client must not re-sort differently): servers by the caller's own arrangement (v0.31), those without a place after the others, then by `joined_at` and id (`servers/rail.rs`); categories and channels in the order that who manages channels sets (v0.31, GEL-174, `servers/position.rs`; v0.30 by `created_at`, then id), new ones last; members by `joined_at`, then user_id (`servers/mod.rs:263-275`). Categories and channels carry no position field: their place in the list is the order. A v0.30 server cannot move them; its server detail has no `rail_folder` either, by which clients tell (remove in v0.32). Channels with `category_id: null` are uncategorised.

New server content (`servers/mod.rs:194-213`): category `Textkanäle` with text channel `allgemein`, category `Sprachkanäle` with voice channel `Wohnzimmer`.

### 4.2 Endpoints (`web/src/servers/api.ts`)

| Method & path | Web fn (line) | Request | Success | Permission / errors |
|---|---|---|---|---|
| `GET /api/servers` | `listServers` (18) | — | `200 ServerView[]` | 401 |
| `POST /api/servers` | `createServer` (24) | `{name, template?: string}` | `201 ServerDetail` | `422 name required/too_long/invalid`. v0.30 (GEL-142): `template` is a starter layout's id or a template link's code (§4.4a), `410 template_invalid`, `429 rate_limited` (`template`). Without it the server starts with the usual channels. |
| `GET /api/servers/{id}` | `getServer` (21) | — | `200 ServerDetail` | `404` non-member |
| `PATCH /api/servers/{id}` | `updateServer` (27) | `{name?, description?: string, member_permissions?: Permission[], default_notify_level?: "all"\|"mentions", afk_channel_id?: string, afk_timeout_s?: 300\|900\|1800\|3600, system_channel_id?: string, welcome_text?: string, join_approval?: bool, join_request_prompt?: string, join_message_required?: bool, rules_text?: string, rules_required?: bool, adult?: bool, accent?: string}` (null/absent = unchanged; `adult` v0.32, GEL-264, §4.3a; `accent` v0.32, GEL-232: `#rrggbb`, `""` = no colour; `[]` = no permissions; `afk_channel_id: ""` = no AFK channel, `system_channel_id: ""` = no lines about who joined, `welcome_text: ""` = no welcome text, `join_request_prompt: ""` = no question, `rules_text: ""` = no rules) | `200 ServerView` + `welcome`, `rules` (as in `ServerDetail`) | `manage_server`; `422 name …`, `member_permissions: invalid` (unknown name), v0.21: `default_notify_level: invalid`, v0.25: `afk_channel_id: invalid` (not a voice channel of the server that the caller sees), `afk_timeout_s: invalid`, v0.30: `system_channel_id: invalid` (not a text channel of the server that the caller sees), `welcome_text: too_long` (over 2000 characters), `welcome_text: invalid`, `rules_text: too_long` (over 4000 characters), `rules_text: invalid`, `rules_required: invalid` (`true` without rules), `accent: invalid`, `description: too_long \| invalid \| required` (`required`: emptied while the server is listed and the directory is on), `join_request_prompt: too_long \| invalid` (200 characters, one line); the three join fields are the owner's: `403 forbidden` for everyone else; a change of `default_notify_level` sends `ns` to every member; v0.19 (§4.2a): `403 permission_not_held` (switches on a flag the caller lacks), `403 own_manage_server` |
| `DELETE /api/servers/{id}` | `deleteServer` (37) | — | `204` | owner only (`403 Only the server owner can do this.`) |
| `POST /api/servers/{id}/leave` | `leaveServer` (40) | none | `204` | owner → `403 The owner cannot leave; delete the server instead.` (from v0.10 the owner can also transfer it first, see `/transfer` below) |
| `PUT /api/servers/{id}/icon` | `uploadServerIcon` (31) | raw image ≤ 512 KiB, ≤ 256×256, PNG/JPEG/WebP (web: 256×256 WebP via the avatar preparer) | `200 ServerView` | `manage_server`; `400`; `429` up bucket |
| `DELETE /api/servers/{id}/icon` | `removeServerIcon` (34) | none | `200 ServerView` | `manage_server` |
| `PUT /api/servers/{id}/banner` (v0.30, GEL-130) | `uploadServerBanner` | raw image ≤ 1 MiB, ≤ 960×320, PNG/JPEG/WebP, a still (the clients crop to 960×320 and send a GIF's first frame) | `200 ServerView` | as the icon |
| `DELETE /api/servers/{id}/banner` (v0.30) | `removeServerBanner` | none | `200 ServerView` | `manage_server` |
| `GET /api/server-icons/{server}/{file}` | `<img>` (`components/ServerIcon.tsx:18`) | cookie | image, same headers as avatars | `401`; any signed-in user |
| `GET /api/server-banners/{server}/{file}` (v0.30) | `<img>`, CSS background | cookie | as the icon | as the icon |
| `POST /api/servers/{id}/categories` | `createCategory` (43) | `{name, limited?: bool, role_ids?: string[], send_limited?: bool, send_role_ids?: string[]}`; the lists (v0.19, GEL-95; the flags GEL-99) as on a channel create, without `member_ids`: a list with none of its fields is open, `role_ids: []` alone opens, `limited: true` with `role_ids: []` is "Nur Inhaber" | `201 Category` | `manage_channels`; `422 name` (1..=100, no control), `role_ids: invalid` / `send_role_ids: invalid`, `limited: invalid` / `send_limited: invalid` as for channels |
| `PATCH /api/categories/{id}` | `updateCategory` (49) | `{name?, starter_key?: "", limited?, role_ids?, send_limited?, send_role_ids?}`; each list as on a channel update, without `member_ids`: a list with none of its fields given is unchanged. Channels keep their lists | `200 Category` | `manage_channels`; `422` as create |
| `DELETE /api/categories/{id}` | `deleteCategory` (52) | — | `204`; its channels stay with `category_id: null` and their own lists | `manage_channels` |
| `POST /api/categories/{id}/apply-access` (v0.19, GEL-95) | category dialog | `{channel_ids: string[]}` | `204`; every listed channel gets both of the category's lists exactly, in one access change (`{"k":"a"}`, voice seats cut as on `PATCH /api/channels/{id}`), so its single members (`member_ids`) go; `[]` changes nothing | `manage_channels`; `422 channel_ids: invalid` (missing, unparseable, or an id that is not a channel of this category the caller sees), and then no channel changes |
| `POST /api/servers/{id}/channels` | `createChannel` (55) | `{name, kind: "text"\|"voice", category_id: uuid-string \| "", limited?: bool, role_ids?: string[], member_ids?: string[], send_limited?: bool, send_role_ids?: string[], topic?: string, content_warning?: "" \| "spoiler" \| "adult"}` (`topic` v0.31, GEL-186, blank = none; `content_warning` v0.32, GEL-264, `""` = none, else `422 content_warning: invalid`; web always sends `category_id`, `""` for none; absent/null also = none; `kind` absent = text). The two lists as for update below, with `[]` for the current ids. A list with none of its fields given is the category's (v0.19, GEL-95; with no single members), open without a category; one with any field given is the body's alone, so `member_ids: [x]` alone in a limited category gives `limited: true`, `role_ids: []`, `member_ids: [x]` | `201 Channel` | `manage_channels`; `422 kind: invalid` (incl. `"dm"`), `name required/too_long/invalid`, `category_id: invalid` (unparseable or other server), `role_ids: invalid` / `send_role_ids: invalid` (unparseable, more than 50, or not a role of this server), `member_ids: invalid` (unparseable, more than 200, or not a member of this server), `limited: invalid` / `send_limited: invalid` (`false` with a non-empty id list) |
| `PATCH /api/channels/{id}` | `updateChannel` (65) | `{name?, starter_key?: "", category_id?, limited?, role_ids?, member_ids?, send_limited?, send_role_ids?, user_limit?, audio_quality?, topic?, content_warning?}`; `category_id: ""` detaches, absent/null = unchanged; a channel that changes its category goes to that category's end (v0.31). `topic` (v0.31, GEL-186): a blank one clears it, absent/null = unchanged; `422 topic: too_long`. `content_warning` (v0.32, GEL-264, §4.3a): `""` clears it, absent/null = unchanged; `422 content_warning: invalid`. `user_limit` (0 lifts it) and `audio_quality` (v0.25, GEL-158) are for voice channels only, else `422`. Two lists: who sees (`limited`, `role_ids` v0.10, `member_ids` v0.19) and who writes or speaks (`send_limited`, `send_role_ids` v0.19); the flags and `member_ids` are GEL-99. A list with none of its fields given is unchanged. For one with any: each id list is the one given (full replacement, duplicates collapse) or else the channel's current one; the flag is the one given, or else limited unless both id lists end up empty (so `role_ids: []` alone opens a list without single members, as before v0.19). `false` stores no ids. `limited: true` with `role_ids: []` and `member_ids: []` is "Nur Inhaber"; `send_limited: true` with `send_role_ids: []` is "Nur Administratoren". Clients of v0.19 send all fields of a list they changed and nothing for one they did not; `role_ids` alone keeps the single members | `200 Channel`; a change of either list sends `{"k":"a"}` and cuts the voice seats it takes away (losing sight of a voice room, or, with `speak`, the right to speak in it) | `manage_channels`; `422` as create |
| `DELETE /api/channels/{id}` | `deleteChannel` (76) | — | `204`; voice occupants and tickets are revoked | `manage_channels` |
| `PUT /api/categories/{id}/position` (v0.31, GEL-174) | `moveCategory` | `{after: uuid \| null}`: the category it goes after, `null` = first | `204`, also when it stands there already. Members get `{"k":"a"}` (protocol-gateway §4.2) and read the server again | `manage_channels`; `422 after: invalid`: not another category of this server that the caller sees |
| `PUT /api/channels/{id}/position` (v0.31, GEL-174) | `moveChannel` | `{category_id: uuid \| null, after: uuid \| null}`: the category or none, and the channel there it goes after, `null` = first. Without a category, text and voice channels are two lists. Who sees the channel and who writes or speaks in it stays as it was | `204`, as above | `manage_channels`; `422 category_id: invalid`: not a category of this server that the caller sees; `422 after: invalid`: not another channel in that place that the caller sees |
| `POST /api/servers/{id}/transfer` | v0.10, Servereinstellungen → Gefahrenzone | `{user_id: string}` | `200 ServerView` as the caller now sees it (`role: "member"`, keeping the base role and the roles they held); members get `{"k":"o","owner_id"}` (protocol-gateway §4.2) | owner only (`403 forbidden`, checked before the body); `404` caller not a member; `403 server_blocked`; `422 user_id: required` (missing, `null` or blank) \| `invalid` (not a UUID, or the caller's own id); `404` target not a current member (unknown, outsider, banned), under account deletion or disabled by an operator |
| `PUT /api/users/me/rail` (v0.31, GEL-189, GEL-192) | `putRail` | `{items: ({server: uuid} \| {folder: {id: uuid, name: string\|null, color: string\|null, servers: uuid[]}})[]}`, top to bottom | `204`. The account's own servers in that arrangement; one left out follows after the listed ones, in no folder. The client chooses a folder's id. A folder with fewer than two servers is not kept: its server takes its place. The last write wins. The account's sockets get `so` (protocol-gateway §3) when something changed. Leaving a server forgets its place and dissolves a folder left with one; a new or rejoined one goes to the end | `422 items: invalid`: not such a list, an id twice, a name over 32 characters, an unknown colour, or a server the caller is not in; nothing is written then |

Text-channel name normalisation (server, `servers/validate.rs:30-62`; web preview `slugifyChannelName`, `web/src/servers/rules.ts:20-45`): after trim/length check, lower-case; whitespace, `_` and `-` runs → one `-`; `#` removed; no leading/trailing `-`; empty result → `name: invalid`. Voice names are kept as typed (trimmed).

### 4.2a Roles and their order (v0.10, `servers/roles.rs`; hierarchy v0.19, GEL-317)

`ServerRole`: `{id, server_id, name, color, color2: nullable (v0.29), icon: nullable (v0.29), permissions: Permission[], position: integer, hoist: boolean, self_assignable: boolean (v0.30), description: nullable (v0.30), created_at}`. `ServerDetail.roles` lists them by `position`, then id; a member row carries `role_ids` in the same order. "Alle Mitglieder" is no row: it is `member_permissions`.

`color` is always a string, one of `amber`, `blue`, `green`, `pink`, `violet`, `coral`, and from v0.19 (GEL-323) `red`, `yellow`, `lime`, `teal`, `indigo`, `fuchsia` and `none`. `none` is a role without colour; it is a string and not `null`, because a v0.18 desktop app drops a role whose `color` is `null`. A server before v0.19 accepts only the first six.

`color2` (v0.29, GEL-82) is a second palette colour, other than `color` and never on a role whose `color` is `none`: names in the role draw a left-to-right gradient from `color` to `color2`, only where both colours read at 4.5:1 in the theme (else the plain name with the dot of `color`). `icon` is one standard emoji in canonical form, shown after the names of the role's holders whose highest role with an icon it is. `POST` takes both (missing or `""`: none); `PATCH` keeps a missing one and clears on `""`. `422 color2: invalid` when it is not a palette colour, equals the resulting `color`, or that is `none`; `422 icon: invalid` when it is not exactly one standard emoji. A `PATCH` that changes `color` without naming `color2` and so breaks the gradient clears `color2` instead of failing. A copy takes both.

Rank (`servers/membership.rs` `Rank`). The lower a role's `position`, the higher it ranks. A member ranks by their highest custom role; the owner ranks above every role, a member without custom roles below all of them, and "Alle Mitglieder" below every member. A member **outranks a role** when their highest role has a lower `position`, so not their own highest role; they **outrank a member** when their rank is strictly higher, so not an equal. A new role gets `max(position) + 1`, so on servers from before v0.19 the oldest role ranks highest until the order changes.

Roles that members pick for themselves (v0.30, GEL-163). A role with `self_assignable: true` has no permissions, which the database checks too. `POST` and `PATCH` take the field under the rules for creating or editing a role: `422 self_assignable: permissions` for a role that has permissions, `422 permissions: self_assignable` for permissions on a role that members pick. One `PATCH` may switch the option off and set permissions. `description` is one line of at most 100 characters, shown where members pick the role; `PATCH` keeps a missing one and clears on `""`; `422 description: too_long | invalid`. A copy takes both fields. Such a role gives no rank, does not end the waiting period and does not spare its holder a prune (§4.3), and a channel limited to it is open to whoever picks it. When the option is switched off, its holders keep the role, and it counts from then on.

A member who joins while the server has such a role gets `role_choice: true`: clients show the step "Rollen wählen" once, and `DELETE …/members/me/role-choice` ends it on every device. Members from before v0.30 never see it.

Rules for everyone but the owner, who is exempt:

- Create a role, switch on a flag of a role or of "Alle Mitglieder": only flags the caller holds (`403 permission_not_held`). Switching off a flag one lacks is fine.
- Edit, delete or duplicate a role: only one the caller outranks (`403 role_hierarchy`). Duplicating also needs every flag of the role (`403 permission_not_held`).
- Set a member's roles: every role added or removed must be outranked (`403 role_hierarchy`), and an added role may carry only flags the caller holds (`403 permission_not_held`). The target may be the caller.
- Add or remove a role's members (v0.19, GEL-88): the role must be outranked (`403 role_hierarchy`) and, when someone gains it, carry only flags the caller holds (`403 permission_not_held`). A call that changes nothing checks neither. The caller may be among the members.
- No write may leave the caller without `manage_server` (`403 own_manage_server`; nothing is written).
- Kick and ban (§4.3) reach only members the caller outranks.

Every route answers `404` for a server or role the caller is not part of, then `403 server_blocked` and `403 forbidden` (no `manage_server`), then `422`, then `role_hierarchy`, then `permission_not_held`, then `own_manage_server`. Every successful write sends members `{"k":"a"}` (protocol-gateway §4.2).

| Method & path | Request | Success | Errors besides the order above |
|---|---|---|---|
| `POST /api/servers/{id}/roles` | `{name, color, permissions?: Permission[]}` | `201 ServerRole`, ranked last | `422 name: required/too_long/invalid/taken`, `color: invalid`, `permissions: invalid`, `roles: too_many` (50) |
| `PATCH /api/roles/{id}` | `{name?, color?, permissions?: Permission[]}` (`permissions` replaces the set) | `200 ServerRole` | as create |
| `DELETE /api/roles/{id}` | — | `204`; holders lose its flags, channels limited to it stay limited (`limited` and, v0.19, `send_limited`) | — |
| `POST /api/roles/{id}/duplicate` (v0.19, GEL-323) | `{name}`, the copy's name; the client picks it (`{Name} (Kopie)`) | `201 ServerRole`: a copy with the role's `color`, `permissions`, `hoist`, `mentionable` and channel access (`role_ids` of the channels limited to it, from v0.19 also their `send_role_ids` and both lists of categories, GEL-95), without its members, ranked directly below it (the roles below move down one) | as create, without `color` and `permissions` |
| `PUT /api/servers/{id}/members/{user_id}/roles` | `{role_ids: string[]}`, the full new set; duplicates collapse | `200 {user_id, role_ids}` | `403 forbidden` when the target is the owner; `404` target not a member; `422 role_ids: invalid` (missing, unparseable, more than 50, or not a role of this server) |
| `POST /api/roles/{id}/members` (v0.19) | `{add?: string[], remove?: string[]}`, user ids; missing or `null` is `[]`, duplicates collapse | `200 {role_id, user_ids}`: every holder after the change, by user id. Adding a holder or removing a non-holder changes nothing; a call that changes nothing sends no `{"k":"a"}` | `422 add: invalid` (not a list of UUID strings, or an id that is not a member of the server or is the owner), `remove: invalid` (not a list of UUID strings, or an id also in `add`), `members: too_many` (more than 50 distinct ids in both lists together) |
| `PUT /api/servers/{id}/members/me/roles/{role_id}`, `DELETE …` (v0.30, GEL-163) | — | `200 {user_id, role_ids}`: the caller's roles after picking the role or handing it back. A call that changes nothing sends no `{"k":"a"}`. Not in the audit log | Any member but the owner (`403 forbidden`), also in the waiting period; `403 forbidden` for a role that is not `self_assignable`; `403 timed_out` during a timeout; `404` not a member, or no role of this server. The order above does not apply |
| `DELETE /api/servers/{id}/members/me/role-choice` (v0.30, GEL-163) | — | `204`, also when the step was closed already; sends no event | `404` not a member |
| `PUT /api/servers/{id}/roles/order` | `{role_ids: string[]}`: every role of the server exactly once, highest first | `200 ServerRole[]` in the new order, `position` renumbered 0..n-1; `{"k":"a"}` only when the order changed | `422 role_ids: invalid` unless the list is exactly the server's roles (missing, extra, duplicate, foreign, unparseable, not a list). Below the owner, every role down to the caller's own highest role keeps its place (`403 role_hierarchy`); a caller without a role may only send the current order. The current order is always `200` and changes nothing |

### 4.3 Members, moderation (`servers/moderation.rs`)

`Ban`: `{user_id, name, avatar_url: nullable, banned_by: nullable uuid, banned_at: ts}`, ordered by `banned_at`, user_id. `banned_by` is `null` once the account that issued the ban was deleted (v0.10); the ban stays.

| Method & path | Web fn | Request | Success | Errors |
|---|---|---|---|---|
| `POST /api/servers/{id}/kick` | `kickMember` (94) | `{user_id: string}` | `204` | `moderate_members` (v0.10; `manage_server` before); `422 user_id: required` (empty); `404` unparseable/not a member; `403 You cannot kick or ban yourself.` / `403 The server owner cannot be kicked or banned.`; v0.19: `403 role_hierarchy` for a member the caller does not outrank (§4.2a) |
| `POST /api/servers/{id}/ban` | `banMember` (100) | `{user_id}` | `204` (idempotent) | as kick; `404` unknown user; someone who is no member can be banned without a rank check |
| `GET /api/servers/{id}/bans` | `listBans` (106) | — | `200 Ban[]` | `manage_server` |
| `DELETE /api/servers/{id}/bans/{user_id}` | `unbanMember` (109) | — | `204` | `manage_server`; `404` not banned |
| `GET /api/servers/{id}/prune?days=30&roles=false` | `prunableCount` | — | `200 {count: number}` | v0.20 (GEL-126): how many members `POST …/prune` would remove now; `moderate_members`; `422 days: invalid` unless `days` is 7, 30 or 90 |
| `POST /api/servers/{id}/prune` | `pruneMembers` | `{days: 7\|30\|90, roles?: bool}` | `200 {count: number}` removed | v0.20 (GEL-126): removes members not active (message, reaction, voice join) for `days`; never the owner, the caller, a member the caller does not outrank (§4.2a), and role holders only with `roles: true` (v0.30: roles that members pick do not count). A prune is a kick: each removed member gets `kicked` and `{"k":"k"}`, and may rejoin with an invite. Errors as `GET` |
| `PUT /api/servers/{id}/members/{user_id}/timeout` | — | `{seconds: 60\|300\|600\|3600\|86400\|604800, reason?: string}` | `200 {timeout_until: ts}` | v0.20 (GEL-113): gives the member a timeout of `seconds` from now, or replaces the end of the one they have (shorter or longer). `moderate_members`; `422 seconds: invalid` for any other value; `422 reason: too_long \| invalid` as for kick; `403 You cannot give yourself a timeout.` / `403 The server owner cannot get a timeout.`; `403 role_hierarchy` for a member the caller does not outrank (§4.2a); `404` not a member. Audit `member.timeout` with `changes: {"timeout_until": {"old": ts\|null, "new": ts}}` and the reason |
| `DELETE /api/servers/{id}/members/{user_id}/timeout` | — | — | `204`, also when no timeout ran | v0.20 (GEL-113): ends the timeout now. Errors as `PUT` without the body's. Audit `member.timeout_lift`, only when a timeout ran |
| `PATCH /api/servers/{id}/members/me` | `setServerProfileTexts` | any subset of `{nickname, bio, pronouns}` (each `string\|null`) | `200 ServerProfile` as saved, trimmed | v0.29 (GEL-91, GEL-94): sets the caller's own values in the server. A missing field stays as it is; `null`, empty or blank clears it, and the account's value shows. Any member; `403 timed_out` during a timeout; `403 name_blocked` for one holding a blocked name word of the server (GEL-154); `422 nickname: too_long \| invalid \| reserved` under the rules of the account name (§3.2: 1 to 64 characters, no control character, not ending in "(Operator)"); `422 bio`, `pronouns: too_long \| invalid` as in `PATCH /api/me` (§3.2); `404` not a member. Members get `{"k":"m"}` when something changed |
| `PUT /api/servers/{id}/members/me/avatar`, `…/banner` | `setServerPicture` | raw image bytes, as `PUT /api/me/avatar` and `/banner` (§3.2) | `200 ServerProfile` with the new URL | v0.29 (GEL-94): the caller's picture or banner in the server. Sizes and quota are those of the account's uploads; a still only, so a GIF or an animated WebP is `400 bad_request` (clients send the first frame). Any member; `403 timed_out`; `404` not a member |
| `DELETE /api/servers/{id}/members/me/avatar`, `…/banner` | `setServerPicture` (`null`) | — | `200 ServerProfile`, also when there was none | v0.29 (GEL-94): the account's shows again, and the object is deleted. Errors as `PUT` without the body's |
| `DELETE /api/servers/{id}/members/{user_id}/nickname` | — | — | `204`, also when there was none | v0.29 (GEL-91): clears another member's nickname. `moderate_members` and the rank rules of the timeout (§4.2a), errors as there; the member gets no message. Audit `member.nickname_reset` with `changes: {"nickname": {"old": string, "new": null}}`, only when one was cleared |
| `GET /api/servers/{id}/safety` | — | — | `200 SafetyView` | v0.20 (GEL-154): `manage_server` or `moderate_members`, else `403 forbidden` |
| `PUT /api/servers/{id}/safety` | — | `{mention_limit?: null\|5..100, blocked_name_words?: string[], wait_minutes?: null\|5\|10\|60\|1440, min_account_age_days?: null\|1\|7}` | `200 SafetyView` | v0.20 (GEL-154, GEL-157): replaces every setting; an absent field is off. `manage_server`; `422` field `invalid` for any other value of the four (`blocked_name_words` also `too_many \| too_long`). Audit `server.safety` with the changed fields in `changes` |
| `PUT /api/servers/{id}/joins-pause` | — | `{hours?: 1\|6\|24\|null, dms?: bool}` | `200 {until: nullable ts, dms: bool}` | v0.20 (GEL-157): pauses joins for `hours` from now, or until resumed (`null` or absent); `dms` (absent: `false`) also pauses new DMs (§5.1). Replaces a running pause. `manage_server` or `moderate_members`, else `403 forbidden`; `422 hours: invalid` for any other value. Audit `server.joins_pause` with `changes: {"joins_paused_until": {"old", "new"}, "dms_paused": {"old", "new"}}`; `old` is `null` without a running pause, and a field that did not change is left out |
| `DELETE /api/servers/{id}/joins-pause` | — | — | `204`, also when nothing was paused | v0.20 (GEL-157): resumes joins. Errors as `PUT` without the body's. Audit `server.joins_resume`, only when a pause was active |

`ServerProfile` (v0.29, GEL-94, `servers/member_profile.rs`): `{nickname, avatar_url, banner_url, bio, pronouns}`, each nullable; `null` shows the account's value. Clients show them in that server alone: its member list, chat, voice channels, mentions, toasts and pushes, and the profile card opened from it, which then says "Serverprofil". Direct messages, friends, other servers, the audit log and the operator pages show the account's. To someone who reads the card reduced (§5.7), `banner_url`, `bio` and `pronouns` are `null` here too. The profile belongs to the membership: leaving, a kick, a ban, a prune and the deletion of the account or the server delete it with its pictures.

A timeout (v0.20, GEL-113) keeps the member from acting with `send_messages`, `send_files`, `add_reactions`, `join_voice`, `speak`, `camera` and `go_live` in the server until it ends; their roles keep granting them, so `permissions` does not change. Sending, editing, uploading, reacting and the media ticket answer `403 timed_out` with `until`, a voice join over `/ws` the error code `timed_out`. It outlives leaving and rejoining and ends by itself: a timeout whose time has passed counts nowhere, and its end sends no event, so clients compare `timeout_until` with their clock. Setting or lifting one cuts the member's voice seat in the server when it takes flags away, makes every socket of the server recheck and sends `{"k":"a"}` (protocol-gateway §4.2). The owner never has one: handing the server over ends the new owner's.

`SafetyView` (v0.20): `{mention_limit: nullable int, blocked_name_words: string[], flagged_members: uuid[], wait_minutes: nullable int, min_account_age_days: nullable int, joins_pause: nullable {until: nullable ts, dms: bool}}`. `flagged_members` are the members whose account name, or from v0.29 whose nickname in the server (GEL-91), holds a blocked name word.

A waiting period (v0.20, GEL-157) holds back the same flags as a timeout from a new member: they wait until `wait_minutes` after joining and, with `min_account_age_days`, until their account is that many days old, whichever ends later. The owner and members holding a custom role never wait (v0.30: other than one that members pick, §4.2a); giving a role ends the wait at once (the role change sends `{"k":"a"}`), and rejoining starts a new one. Sending, editing, uploading, reacting and the media ticket answer `403 waiting_period` with `until` (a running timeout answers `timed_out` first), a voice join over `/ws` the error code `waiting_period`. The wait ends by itself without an event: clients compare `waiting_until` with their clock. A change of either setting cuts the voice seats of members who now wait, makes every socket of the server recheck and sends `{"k":"a"}`.

Rules (v0.30, GEL-160, `servers/rules.rs`) are a text of 1–4000 characters in the formatting of messages, written like `welcome` (§4.1) with `manage_server`. While `required` is on, as it is for new rules, they hold back the same flags as a timeout from every member with `needs_rules: true`: who joins from then on, by any way and with any role. Members who were there when the requirement was switched on count as having accepted; the owner is never asked. A timeout is answered first, then the rules (`403 rules_not_accepted`, over `/ws` `forbidden` with `r: "rules_not_accepted"`), then a waiting period; a scheduled message that comes due before fails with that reason. Emptying the text or switching the requirement off lifts it at once.

| Method + path | Who | Body | Success | Notes |
|---|---|---|---|---|
| `POST /api/servers/{id}/rules/accept` | member | `{"version": int}`: the `rules.version` the member read | `204`, also when there is nothing to accept; the account's sockets get `ra` (protocol-gateway §3) | `422 version: outdated`: the owner asked everyone again since; `404` |
| `POST /api/servers/{id}/rules/ask-again` | owner | none | `200 {text, required, version}` with the next `version`; every other member has `needs_rules: true` again, and `{"k":"a"}` is sent | `400` while accepting is not required; `403 forbidden`, `404` |

A changed text asks nobody again. Asking again cuts no call: whoever sits in a voice channel keeps talking there and may come back to it while the seat is held; the next message, reaction or join of another channel waits. The audit log records `"rules_text": {"old": null, "new": null}` without the text, `rules_required` with its values, and the action `server.rules_ask_again`. The version a member accepted, and when, goes with the membership and is in their data export. The invite preview and the directory do not carry the rules.

A pause of joins (v0.20, GEL-157) refuses with `403 joins_paused` a non-member's invite preview and invite join, a directory join, a request to join and accepting one; the request stays pending. A member's own preview and repeated join still answer as before; creating a server is no join. A pause ends at `until` without an event (clients compare it with their clock) or with `DELETE`. Pausing and resuming send `{"k":"a"}` so moderators refetch `joins_pause`.

Member list itself comes only inside `ServerDetail.members`; live changes arrive over `/ws`.

### 4.3a Content warnings (v0.32, GEL-264, `servers/content_warning.rs`)

A channel can warn of `"spoiler"` or `"adult"` content, and a whole server can be marked `adult`. Whoever opens one for the first time confirms its notice. "I am 18 or older" is what the person says of themselves: the server asks for no birth date and checks nothing. The owner and administrators confirm like everyone else.

| Method & path | Who | Request | Success | Errors and notes |
|---|---|---|---|---|
| `POST /api/channels/{id}/acknowledge` | who sees the channel | `{"content_warning": "spoiler" \| "adult"}`: what the notice they read named | `204`, also when it is confirmed already; the account's sockets get `ca` (protocol-gateway §3) | `422 content_warning: outdated`: the channel warns of something else by now, so refetch and show that; `404` |
| `POST /api/servers/{id}/acknowledge` | member | none | `204`; the account's sockets get `ca` | `404` |

A confirmation is kept per person, once per channel and once per server, holds on every device and goes with the channel, the server or the account. One for `adult` also covers `spoiler`, one for `spoiler` does not cover `adult`: such a channel is in `channel_notices` again. Setting a warning takes `manage_channels`, marking the server `manage_server`; both reach open clients as any other change of a channel or server does. The audit log records `content_warning` and `adult` with their values.

While a channel's notice, or that of its server, is not confirmed, what the server sends about its messages unasked holds neither text nor files: the push (§13) of a new one does not say who wrote and is titled "New message in #channel · Server" with an empty text, and the `excerpt` of `rx` and `bm` (protocol-gateway §3) is empty. `ReadState.content_hidden` (§7) tells clients to do the same with their own notices and previews. The messages themselves are not held back: a v0.31 client knows no notice and shows the channel as before.

An `adult` server is never in the directory (§4.7): marking a listed one unlists it, which the audit log records as `listed` in the same entry, and `PUT …/listing` with `listed: true` answers `422 listed: adult`. Its form stays saved. Unmarking does not list it again; the owner does.

### 4.4 Invites (`servers/invite.rs`)

Code: 12 chars from `abcdefghjkmnpqrstuvwxyz23456789` (`backend/shared/src/ticket.rs:8-9`); input is trimmed and lower-cased before lookup; anything else → `404`. Shareable link the web shows: `${window.location.origin}/invite/${code}` (`servers/api.ts:113-115`); a native client should build `<instance origin>/invite/<code>` and accept such links (path segment after `/invite/`).

`Invite`: `{code, server_id, created_by: uuid, created_at, expires_at: nullable ts, max_uses: nullable int, uses: int, creator_name: string, creator_avatar_url: nullable string, role_ids: uuid[]}`. The two creator fields are sent from v0.16 (GEL-193); the creator's name comes from the account, so one who left the server is still named. `role_ids` (v0.30, GEL-127): the custom roles on the link, by position. `admits_directly` (bool, v0.30, GEL-153): the link lets people join straight away where new members need approval, below.
`InvitePreview`: `{code, server: {id, name, icon_url: nullable, banner_url: nullable (v0.30), description (v0.30), member_count: int}, expires_at: nullable ts, member: bool, approval: null | {request_prompt: nullable string, message_required: bool, request: null|"pending"|"declined", retry_at: nullable ts}}`. `approval` (v0.30, GEL-153) says that the link leads to a request and how the caller's own stands (as in `Listing`, §4.7); `null` when the link lets them join, and for members.
`PublicInvitePreview` (v0.30, GEL-123): `{code, server: {name, icon_url: nullable, banner_url: nullable, description, member_count: int}, expires_at: nullable ts, needs_approval: bool}`, all that someone without a session learns: no server id, no inviter, no members. `icon_url` is `/api/invites/{code}/public/picture` and `banner_url` (GEL-130) `/api/invites/{code}/public/banner`; the server's own `/api/server-icons/…` and `/api/server-banners/…` still need a session.

| Method & path | Web fn | Request | Success | Errors |
|---|---|---|---|---|
| `GET /api/servers/{id}/invites` | `listInvites` (79) | — | `200 Invite[]` — only usable ones (not expired, uses < max), newest first | `manage_server` |
| `GET /api/servers/{id}/invites/mine` | `listOwnInvites` | — | `200 Invite[]` — the caller's own usable ones in this server, newest first (from v0.16; the invite dialog shows one again instead of making another). Links with roles are among them (GEL-127); a v0.30 server leaves those out without `?roles=true`, so clients send it (remove in v0.32) | any member; `404` for others |
| `POST /api/servers/{id}/invites` | `createInvite` (82) | `{max_uses?: 1..=10000, expires_in_hours?: 1..=8760, role_ids?: uuid[]}`; absent = unlimited / never / no roles | `201 Invite` | any member; `422 max_uses: invalid`, `expires_in_hours: invalid`. v0.30 (GEL-127), with `role_ids`: `manage_server`; `422 role_ids: invalid` (not a role of the server) or `administrator` (a role with that flag, for the owner too); then as for `PUT …/members/{user_id}/roles` `403 role_hierarchy`, `403 permission_not_held`. Audit `invite.create`, with roles the change `roles` (their names) |
| `DELETE /api/invites/{code}` | `revokeInvite` (85) | — | `204` | creator, else `manage_server` |
| `GET /api/invites/{code}` | `previewInvite` (88) | — (needs session) | `200 InvitePreview` | `401` (without a session: the public preview below), `403 banned`, `410 invite_invalid` (only for non-members), v0.20: `403 joins_paused` (only for non-members, §4.3), `404` |
| `GET /api/invites/{code}/public` | `previewPublicInvite` | — (no session) | `200 PublicInvitePreview` | v0.30: `410 invite_invalid` alike for an unknown, expired, used up and blocked server's invite; `403 joins_paused` (§4.3); `429 rate_limited` (`invite_preview`). |
| `GET /api/invites/{code}/public/picture` | — | — (no session) | `200` the server's picture, `Cache-Control: no-store` | v0.30: as the public preview while the link does not work; `404` without a picture; `429 rate_limited` (`invite_picture`) |
| `GET /api/invites/{code}/public/banner` | — | — (no session) | `200` the server's banner, `Cache-Control: no-store` | v0.30: as the picture; `429 rate_limited` (`invite_banner`) |
| `POST /api/invites/{code}/join` | `joinInvite` (91) | none | `200 ServerView` (also when already a member; then `uses` is not incremented and no role given) | `403 banned`, `410 invite_invalid`, v0.20: `403 joins_paused` (not for a member, §4.3), v0.30: `409 join_request_required` (not for a member; the link leads to a request, below), `404` |
| `POST /api/invites/{code}/request` | `requestInvite` | `{"message"?: string}`, as `POST /api/directory/listings/{id}/request` (§4.7) | v0.30 (GEL-153): `201 {"request": "pending"}` new; `200 {"request": "pending"}` when one is pending already (its message and link are kept) | `403 banned`, `403 joins_paused`, `410 invite_invalid`, `404`, and the refusals of a directory request |

Roles on a link (v0.30, GEL-127): whoever joins through it gets them in the same transaction as the membership, so they are in the join event, and like every holder of a custom role they do not wait as a new member (§4.3), unless members can pick every one of them (§4.2a). Each join checks again what the link's creator may give at that moment: a role they no longer outrank, one with a flag they do not hold, one that got `administrator`, and every role once the creator lost `manage_server` or left, is skipped without an error. `role_ids` still lists it. Deleting a role takes it off every link. The previews do not name the roles.

Approval (v0.30, GEL-153): with `join_approval` on, an invite link leads to a request to join (§4.7), whether or not the instance runs a directory. A link admits directly while its creator is the owner or holds `moderate_members`, checked at every join; a creator who lost the right or left no longer does. The request keeps the link and who made it. The link counts as used, and gives its roles, when the request is accepted: the roles are checked again then, and a revoked link gives none. A request outlives its link, also an expired one. The person has then joined by that invite (`joined_via`). Turning the setting off keeps the pending requests; links let people join again.

From v0.10 both invite routes answer `410 invite_invalid` for an invite of a blocked server (§4.5), to members as well; the preview checks this before `banned`.

Web invite terms (`web/src/servers/inviteTerms.ts:6-56`): expiry options `1 Stunde` (1 h), `24 Stunden` (24), `7 Tage` (168), `Nie` (omit); uses `1`, `5`, `25`, `Unbegrenzt` (omit); default 7 Tage / Unbegrenzt; summary text `gültig 7 Tage · unbegrenzt nutzbar` (pattern `gültig ${label}` or `unbegrenzt gültig`, then `${n}-mal nutzbar` or `unbegrenzt nutzbar`).

### 4.4a Templates (`servers/template.rs`, `servers/layout.rs`)

v0.30 (GEL-142). A template link holds a server's structure as it was when the owner last saved it. Its code is made and read like an invite's (§4.4); the link is `<instance origin>/template/<code>`.

`Layout`: `{member_permissions: Permission[], roles: LayoutRole[], categories: LayoutCategory[], channels: LayoutChannel[]}`

- `LayoutRole`: `{name, color, color2, icon, description, permissions, hoist, mentionable, self_assignable}` as in §4.2a, in the order of the role list.
- `LayoutCategory`: `{name, starter_key?, seen_by, talk_by}`.
- `LayoutChannel`: `{name, starter_key?, kind: "text" \| "voice" \| "forum" \| "media", category: int \| null, user_limit, audio_quality, topic?, content_warning?, seen_by, talk_by}`; `category` is a place in `categories`. `content_warning` (v0.32, GEL-264) and `topic` (v0.31, GEL-186) are missing for a channel without one. A server's own "18+" is not in a layout. A forum (v0.32) also has `require_tag` and `tags: {name, emoji}[]`; its posts are not part of a layout, and a client that does not know forums (§6.6) gets the layout without them. The topic holds no ids: channels, roles and emoji stand in it by name, members as "@…".
- `seen_by` and `talk_by` are `null` for every member, else places in `roles`. A channel open only to single members has an empty list: their names and ids are not part of a layout.

| Method + path | Web fn | Body | Success | Errors / notes |
|---|---|---|---|---|
| `GET /api/templates` | `listStarterLayouts` | — | `200 [{id, name, layout: Layout}]`: `empty`, `friends`, `gaming`, `study`, named in the account's language | any account |
| `GET /api/templates/{code}` | `previewTemplate` | — | `200 {code, updated_at, layout: Layout}` | `410 template_invalid`; `429 rate_limited` (`template`) |
| `GET /api/servers/{id}/template` | `getTemplate` | — | `200 {template: {code, created_at, updated_at} \| null, layout: Layout}`; `layout` is the server as it is now | owner only, else `403 forbidden` |
| `POST /api/servers/{id}/template` | `createTemplate` | none | `201 {code, created_at, updated_at}`; `200` with the link the server already has, unchanged | owner only; `422 template: too_many` (more than 500 channels and categories together) or `invalid`. Audit `server.template_create` |
| `PUT /api/servers/{id}/template` | `syncTemplate` | none | `200`, saves the structure of now under the same code | as `POST`; `404` without a link. Audit `server.template_sync` |
| `DELETE /api/servers/{id}/template` | `deleteTemplate` | — | `204`, also without a link | owner only. Audit `server.template_delete` |

The audit entries do not name the code. The template is deleted with its server; servers made from it stay and do not refer to it. Creating a server checks the layout again against the rules of the day, and makes all of it or nothing.

### 4.4b Statistics (`servers/stats.rs`)

v0.32 (GEL-288, migration 0152). `GET /api/servers/{id}/stats` (web `getStats`), for `manage_server`: `404` not a member, `403 forbidden` without the right. The answer:

`{since: ts, weeks: [{week, joins, leaves, requests, active_members}], takes_requests: bool, text_channels: [{channel_id, count}], voice_channels: [{channel_id, count}]}`

- A week runs from Monday to Sunday in UTC; `week` is its Monday, `YYYY-MM-DD`. `weeks` has up to twelve, oldest first, from the week of `since` on; the last one still runs.
- **Every number is `null` for 1 or 2**, so that it points to nobody; `0` stays `0`. The clients say "weniger als 3".
- `joins` counts everyone who became a member, but not who created the server. `leaves` also counts members who were removed, banned or pruned, and deleted accounts. `requests` counts requests to join, a new one after a withdrawal again. `active_members` counts each member once a week who wrote a message or joined a voice channel. Bots (§4.11) count in none of them, nor do their messages in `text_channels`.
- `takes_requests` is `false` when the server asks nobody for approval and had no request in these weeks; the clients then leave the requests out.
- `text_channels` and `voice_channels` are the five busiest of the last four weeks, the running one included, by messages and by started minutes, busiest first. `text_channels` has forums and media channels too, with the messages of their posts (GEL-272), for a client that knows them (§6.6; remove in v0.33). A limited channel is there only for a caller who sees it. A channel nobody used is missing.
- Voice time counts when a person leaves the channel, in that week and once for all their devices; the AFK channel does not count. It is written once a minute and when the server shuts down.
- `server_member_activity` holds who was active in which week, for 13 weeks and until the account is deleted; the counts stay for 53 weeks.

### 4.5 Blocked servers and reports (v0.10, `operator/servers.rs`, `operator/reports.rs`)

An instance operator can block a server. While it is blocked:

- `GET /api/servers` still lists it, with `blocked: true`, so the client can explain the block; the server opens to a notice ("Dieser Server wurde vom Betreiber gesperrt."), with "Server verlassen" for members and "Server löschen" for the owner.
- Every other route of the server, its channels and messages answers `403 server_blocked` for every member, the owner included: `GET /api/servers/{id}`, message history and writes, media tickets (§11), invites, bans, notification settings and the rest. Only `POST /api/servers/{id}/leave` and `DELETE /api/servers/{id}` work as before.
- `GET /api/invites/{code}` and `POST /api/invites/{code}/join` of its invites answer `410 invite_invalid`, to members too.
- `GET /api/messages/unread` and the read-all routes leave its channels out.
- Open sockets get `{"op":"err","e":"server_blocked","s":S}` and lose their voice seat in it (protocol-gateway §3.1).

Unblocking restores everything; the client sees it on its next `GET /api/servers`. No event announces it.

Reporting a server, a message or a person (v0.20, GEL-131):

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `POST /api/servers/{id}/reports` | `{"reason": "spam" \| "harassment" \| "sexual" \| "illegal" \| "other", "details"?: string}`; `details` trimmed, ≤ 1000 chars, line breaks and tabs allowed, required for `other` | `201 {"id", "created_at"}`; when the caller already has an open report of this server: `200` with that one | `404` neither a member nor able to see its listing (or unknown/unparseable id); `403 server_blocked` (members); `429 rate_limited` (`report`, 10 per hour per account, counted before validation); `422` fields `reason: invalid`, `details: too_long \| invalid \| required` |
| `POST /api/messages/{id}/reports` (v0.20) | as above | `201 {"id", "created_at"}`; when the caller already has an open report of this message: `200` with that one | `404` the caller cannot read the message (the rules of the message routes: a member who sees the channel, from when `read_history` allows, or a DM participant), or unknown/unparseable id; `403 server_blocked`; `429 rate_limited` (`report`, counted before validation); `422` field `target: self` (own message), and the fields above |
| `POST /api/users/{id}/reports` (v0.20) | as above; v0.29 (GEL-94): with `"server_id"?: uuid`, the server the card was open in | `201 {"id", "created_at"}`; when the caller already has an open report of this person: `200` with that one | `404` the caller cannot see the person's profile card (the rule of `GET /api/users/{id}`: sharing a server, a DM, a friendship or, v0.30, a request to join that the caller answers), or unknown/unparseable id; `429 rate_limited` (`report`, counted before validation); `422` field `target: self`, and the fields above |

Members can report, and while the directory is on (§4.7) so can anyone who can see the server's listing; that is how "Melden" on a listing reports. When the caller can see the listing, members included, the report stores a snapshot of it (`name`, `icon_url`, `description`, `language`, `join_mode`, from v0.29 `tag`, `tag_emoji` and from v0.30 `banner_url`, `topic` at that moment), so later edits cannot hide what was reported. A member's report of a server without a visible listing stores `name`, `icon_url`, `banner_url` and `description` alone (v0.30, GEL-130); before v0.30 it stored none. A banner's address stops answering once the server has another one. Reports are read only by operators; owners and moderators never see them. `GET /api/operator/reports` and the resolve answer (§4.6) return that snapshot as the report's `snapshot`, or `null` when the report has none.

A message or person report always stores a snapshot of what the caller saw, which outlives edits and the deletion of the message, the server or the account:

- Message: `{"message_id", "author": {"id", "name", "avatar_url": string|null}, "content" (the text with mentions of people and of the server's roles as `@name`), "attachments": [string] (file names, in order), "created_at", "edited_at": ts|null, "server": {"id", "name"}|null (null in a DM), "channel": {"id", "name": string|null} (name null in a DM)}`.
- Person: `{"id", "name", "avatar_url": string|null, "bio": string|null, "pronouns": string|null, "status_text": string|null}`. v0.29 (GEL-94): with `"server_profile": {"server": {"id", "name"}, …ServerProfile}` when the report names a `server_id` where the caller saw values of the person's own (§4.3); missing otherwise.

Each person has at most one open report per server, message or person; a closed one lets them report it again. Blocking, delisting or deleting a server acts on its server reports only (§4.6); a message report from its channels keeps the server in its snapshot.

Flagging a message to the server's moderators (v0.20, GEL-136, `servers/flags.rs`). A flag goes to the server's **flag moderators**, never to the operator: the owner and every member holding `moderate_members` or `manage_messages` (either one; `administrator` holds both).

| Method & path | Who | Request | Success | Errors |
|---|---|---|---|---|
| `POST /api/messages/{id}/flags` | whoever reads the message in a server channel | as a report: `{"reason", "details"?}` | `201 {"id", "created_at"}`; when the caller already has an open flag on this message: `200` with that one | `404` a DM message, a message the caller cannot read, or unknown/unparseable id; `403 server_blocked`; `429 rate_limited` (`report`, counted before validation); `422` field `target: self` (own message), and the report fields |
| `GET /api/servers/{id}/flags` | flag moderators | — | `200 {"total": int, "flags": Flag[]}`: the open flags in channels the caller can see (`view_channels`, limited channels; a deleted channel's flags only for the owner), oldest first, at most 100; `total` counts every such open flag | `404` not a member; `403 forbidden` a member who is no flag moderator; `403 server_blocked` |
| `POST /api/flags/{id}/done` | flag moderators of the flag's server | — | `204`; the flag is done (`handled_by`, `handled_at`). A flag done already answers `204` and tells nobody again | `404` unknown flag, the caller is no flag moderator there, or cannot see the flag's channel; `403 server_blocked` |

`Flag`: `{"id", "message_id", "channel_id", "reporter": {"id", "name"}|null, "reason", "details", "created_at", "message_exists": bool, "snapshot"}`. `snapshot` is the message snapshot above, kept through edits and the deletion; `message_exists` is false once the message is gone. `reporter` is `null` once the reporter's account is gone, and for a moderator who wrote the flagged message: the flagged author never learns who flagged it. "Nachricht löschen" in the clients is the message delete route (§6, `manage_messages`) followed by `POST /api/flags/{id}/done`. After a new flag and after a flag is marked done, every flag moderator who can see the flag's channel gets `fl` with the open count they see (protocol-gateway §3); marking one done also leaves a report notice for its reporter.

Report notices (v0.20, GEL-136, `operator/report_notices.rs`): the reporter hears that a report or flag was handled, never how.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/report-notices` | — | `200 ReportNotice[]`, newest first, at most 100 | 401 |
| `DELETE /api/report-notices/{id}` | none (CSRF) | `204`; the notice is dismissed | `404` unknown, or someone else's |

`ReportNotice`: `{"id", "target_kind": "server" \| "message" \| "account", "target_name", "created_at"}`; no outcome, status or note. A notice is created for the reporter (if their account still exists) when an operator resolves a report (§4.6), when delisting or blocking a server closes its open server reports, and when a flag moderator marks a flag done. `target_name` is the server's name (the listing snapshot's once the server is gone), the message author's name from the snapshot, or the person's name from the snapshot. The reported server's owner, the author and the reported person get none. Each new notice goes to the reporter's sockets as `rh` (protocol-gateway §3). For an operator's closure, not a flag, a reporter whose account has a confirmed address also gets a mail in the account's language with the notice's sentence (best effort, the `mail_notice` budget).

### 4.6 Operator area "Betrieb" (v0.10, web only)

`/api/operator/*` serves the web pages under `/operator` (v0.17; the old `/betrieb/<page>` addresses forward there). A client without a session gets `401`, an account that is not an operator `404` on every one of these routes. The native app has no operator pages: for an operator (`SessionResponse.operator`) its user menu entry "Betrieb" opens `<instance origin>/betrieb/<page>` in the system browser, with `page` one of `einladungen`, `konten`, `server`, `meldungen`, `feedback`, `auslastung`: the old addresses, which servers of v0.16 know and v0.17 forwards to `/operator/<page>` (`invites`, `accounts`, `servers`, `reports`, `feedback`, `usage`). From v0.18 it opens `/operator/<page>`.

| Method & path | Request | Success |
|---|---|---|
| `GET /api/operator` | — | `200 {"registration": "open" \| "invitation", "mail": bool, "mail_failing": bool, "open_reports": int, "open_feedback": int, "report_mail": bool, "profile_badge": bool}`; the last two are the caller's own preferences; `mail_failing` (v0.13): the newest mail this API process handed to the relay failed (counted in `/metrics` as `gelabber_mail_failed_total{kind}`) |
| `PATCH /api/operator/preferences` | `{"report_mail"?: bool, "profile_badge"?: bool}`, at least one | `200 {"report_mail": bool, "profile_badge": bool}`, the caller's own. `report_mail`: a mail for new reports; `profile_badge` (v0.29, GEL-106): the operator badge on their profile card, off at first. A field that is no bool: `422` with it `invalid` |
| `GET /api/operator/invitations` | `?status=open\|used\|all&offset=` | `200 {"invitations": Invitation[], "total": int}` (50 per page) |
| `POST /api/operator/invitations` | `{"email"?, "note"?, "expires_in_days"?: 1\|7\|30\|null, "send_mail"?: bool}` | `201 Invitation` |
| `DELETE /api/operator/invitations/{id}` | — | `204` |
| `GET /api/operator/accounts` | `?q=&filter=all\|disabled\|deactivated\|pending\|unconfirmed\|due&offset=` | `200 {"accounts": Account[], "total": int}`. `q` matches name or address, since v0.22 also the username or the account ID. v0.13: `Account.status` is `active`, `pending` (registered with mail on, not confirmed yet), `unconfirmed` (registered while mail was off and never confirmed; only while mail is on, else `active`) or `disabled`, and from v0.22 `deactivated` (GEL-287: its owner deactivated it; `disabled` wins); `Account.email_verified: bool`; `filter=unconfirmed` lists every unconfirmed address that is not disabled, pending registrations included. v0.20: `Account.deletion_due_on: "YYYY-MM-DD" \| null`, the day an unused account is deleted while `API_ACCOUNT_RETENTION_DAYS` is set (GEL-183); `filter=due` lists those accounts (none while the setting is off) |
| `POST /api/operator/accounts/{id}/disable` | `{"reason"?: string}` (send `{}` without one) | `200 Account`; the account's sessions, sockets and media tickets end |
| `POST /api/operator/accounts/{id}/enable` | — | `200 Account` |
| `POST /api/operator/accounts/{id}/resend-confirmation` (v0.13) | — | `200 Account`; a new confirmation link is mailed. `422 {"mail": "unavailable"}` without account mail; `422 {"account": "stale"}` when the address is confirmed or the account disabled; `429 rate_limited` once the address's 5 confirmation mails an hour are used (no audit row then). Audit `accounts.resend` |
| `POST /api/operator/accounts/{id}/confirm` (v0.13) | — | `200 Account`; the address counts as confirmed and its open confirmation links are dropped. Only for an account registered while mail was off: `422 {"account": "pending"}` for a pending registration (anyone who registers the address replaces its password, so nobody can vouch for it), `422 {"account": "stale"}` for a disabled unconfirmed account. Audit `accounts.confirm` with `changed` |
| `POST /api/operator/accounts/{id}/totp/disable` (v0.22) | — | `200 Account` with `two_factor: false`; two-factor sign-in (§2.5) is off, the recovery codes are gone, sessions stay, and the account gets a mail. `422 {"account": "self"}` for the operator's own account. Audit `accounts.totp_off` with `changed` |
| `POST /api/operator/accounts/{id}/delete` (v0.20) | `{"email", "note", "servers": [{"id", "action": "transfer", "to"} \| {"id", "action": "delete"}]}`; `email` the account's address, `note` 1..=500, one entry per server the account owns | `204`; the account is deleted as by `DELETE /api/me` (§3.4), after each of its servers went to the member `to` or was deleted. `422 {"account": "self"}` for the operator's own account, `403` for another operator's; `422` fields `email: required \| wrong`, `note: required \| too_long \| invalid`, `servers: not_member` (`to` is no member who can sign in); `409 owns_servers` with the servers when `servers` does not name each of them once. A new owner gets a mail. Audit `accounts.delete` |
| `GET /api/operator/servers` | `?q=&filter=all\|listed\|reported\|blocked&owner=&offset=` | `200 {"servers": ServerAdmin[], "total": int}`; `owner` (v0.20) keeps one account's servers, `422 {"owner": "invalid"}` when it is no id |
| `POST /api/operator/servers/{id}/delist`, `/relist`, `/block`, `/unblock` | delist `{"reason"?}` (send `{}` without one), block `{"reason"}` (1..=500, required); relist and unblock none | `200 ServerAdmin` |
| `POST /api/operator/servers/{id}/transfer` (v0.20) | `{"user_id", "note"}`; `note` 1..=500 | `200 ServerAdmin`; the member becomes the owner, the former owner stays a member, also for a blocked server. `422` fields `user_id: required \| invalid \| not_member` (`invalid` also for the current owner), `note`. The new and the former owner get a mail. Audit `servers.transfer` |
| `GET /api/operator/servers/{id}/members` (v0.20) | `?q=` | `200 {"members": [{"id", "name", "email", "avatar_url"}]}`: the members who could own the server (not its owner, neither disabled nor under deletion), by name, 50 at most; `q` matches name or address. Audit `servers.members` |
| `GET /api/operator/reports` | `?status=open\|closed&offset=` | `200 {"reports": Report[], "total": int}`. `Report`: `{"id", "kind": "server" \| "message" \| "account" (v0.20), "target_id" (v0.20; the server, message or account id), "server": ReportedServer\|null (null unless `kind` is `server`), "reporter", "reason", "details", "status", "created_at", "resolved_at", "resolved_by", "resolution_note", "snapshot"}` with `snapshot` as in §4.5. `open_reports` of `GET /api/operator` counts every kind; `open_reports` of `ServerAdmin` and `filter=reported` count server reports |
| `POST /api/operator/reports/{id}/resolve` | `{"status": "dismissed" \| "actioned", "note"?}` | `200 Report`, for every kind. It changes nothing on the server, message or account. Its audit row names the server of a server report and the person of a person report. v0.20: the reporter gets a report notice and a mail (§4.5) |
| `GET /api/operator/usage` | — | `200` counts of accounts, servers, messages, storage and live use |

The shapes and every error are in `backend/api/src/operator/` and issue #517. An account under deletion (§3.4) is in neither the account list nor the usage counts, and disabling or enabling it answers `404`. Every successful call writes a row of the operator audit (deploy/README.md, "Betrieb"), except `GET /api/operator` and disabling an account that is disabled already. A call that changes nothing else records `"changed": false` in the row's `detail`.

### 4.7 Directory "Entdecken" (v0.10, `backend/api/src/directory/`)

Off unless the instance sets `API_DIRECTORY=true` (deploy/README.md, "Verzeichnis"). Signed-in only: every route answers `401` without a session, also while the directory is off. While it is off, `GET /api/directory` answers `{"enabled": false, "languages": [], "topics": []}`, and every `/api/directory/listings*` route and `/api/servers/{id}/listing` answer `404`; the queue routes keep working.

A listing is **visible** to the caller while the owner has it `listed`, the server is neither delisted nor blocked by an operator (§4.5, §4.6), and the caller is not banned from it. A listing the caller cannot see answers `404` on every route, like an unknown id.

Shapes:

- `Language`: `{"code": "de", "name": "Deutsch", "listings": 3}`; `name` is the endonym and is not translated; `listings` counts the listings visible to the caller. The codes, in this order: `de`, `en`, `es`, `fr`, `it`, `nl`, `pl`, `pt`, `tr`, `uk`.
- `Listing`: exactly `{"server_id", "name", "icon_url": string|null, "description", "language", "topic", "member_count": int, "join_mode": "open"|"request", "request_prompt": string|null, "message_required": bool, "member": bool, "request": null|"pending"|"declined", "retry_at": ts|null}`. `member` and `request` are the caller's own; `request` is `"declined"` only while its 7-day cooldown lasts, and `retry_at` is then when that cooldown ends (otherwise `null`). `request_prompt` (v0.30, GEL-150) is the server's question to who asks to join, the label of the message field, and `message_required` whether it refuses a request without a message; `topic` (v0.30, GEL-168) is one of the topics below. `icon_url` loads through `GET /api/server-icons/…`, which any signed-in account may read.
- `ListingSettings`: `{"listed": bool, "description": string, "language": string|null, "topic": string|null, "join_mode": "open"|"request", "delisted": bool, "listed_at": string|null, "tag": string|null, "tag_emoji": string|null, "request_prompt": string|null, "message_required": bool, "adult": bool}`. `adult` (v0.32, GEL-264): the server is marked "18+" and cannot be listed. Without a saved form: `listed: false`, `description: ""`, `language: null`, `topic: null`, `join_mode: "request"`, `listed_at: null`. `tag` and `tag_emoji` (v0.29) are the server tag below; whoever is not the owner reads `null` for both while the server is unlisted or delisted. `request_prompt` and `message_required` (v0.30, GEL-150) belong to the server, not to the listing. `delisted` says an operator took the server out; the operator's reason is not shown.
- `Topic` (v0.30, GEL-168): `{"key": string, "listings": int}`, `key` one of `gaming`, `music`, `art`, `tech`, `study`, `community`, `other`, in this order (`directory/topics.rs`); clients name them in the interface language. Servers listed before v0.30 have `other`.
- `JoinRequest`: `{"user_id", "name", "avatar_url": string|null, "message", "created_at", "invite": null|{"code", "by": {"id", "name"}|null}}`. `invite` (v0.30, GEL-153) is the link the request came through; `by` is `null` once that account was deleted.
- `OwnJoinRequest` (v0.30, GEL-150): `{"server_id", "name", "icon_url": string|null, "state": "pending"|"declined", "created_at", "retry_at": ts|null}`; `retry_at` as in `Listing`.
- `DecidedJoinRequest` (v0.30, GEL-146): `{"id": int, "user": Person, "decision": "accepted"|"declined", "by": Person|null, "decided_at"}` with `Person` = `{"id", "name", "avatar_url": string|null}`; `by` is `null` once that account was deleted. The request's text is not kept.

| Method & path | Who | Request | Success | Errors |
|---|---|---|---|---|
| `GET /api/directory` | any account | — | `200 {"enabled": bool, "languages": Language[], "topics": Topic[]}`; all ten languages and all seven topics, also those with `listings: 0` | — |
| `GET /api/directory/listings` | any account | `?q=&language=&topic=&offset=`: `q` trimmed, ≤ 100 chars, no control characters, blank = no search, matches name or description case-insensitively with `%` and `_` literal; `language` a code and `topic` (v0.30) a key from the list, empty = all; `offset` a multiple of 30 from 0 to 990 | `200 {"listings": Listing[], "next_offset": int\|null}`, 30 per page, ordered by `member_count` descending, then first listed, then server id; `next_offset` is `null` on the last page | `422` fields `q: too_long \| invalid`, `language: invalid`, `topic: invalid`, `offset: invalid`; `429 rate_limited` (`dir_search`, after validation) |
| `GET /api/directory/listings/{id}` | any account | — (v0.29, GEL-98: what a server tag opens) | `200 Listing` | `404` not visible; `429 rate_limited` (`dir_search`, counted first) |
| `POST /api/directory/listings/{id}/join` | any account | none | `200 ServerView` (§4.1, as `POST /api/invites/{code}/join`); also when already a member | `404` not visible, or the caller's account is under deletion (§3.4); v0.20: `403 joins_paused` (not a member, §4.3); `409 join_request_required` (join mode `request`, not a member); `429 rate_limited` (`dir_join`, counted first; a member's repeat neither counts nor is refused) |
| `POST /api/directory/listings/{id}/request` | any account | `{"message"?: string}`: trimmed, one line, ≤ 300 chars; absent = empty, which a server with `message_required` refuses (v0.30) | `201 {"request": "pending"}` new; `200 {"request": "pending"}` when one is pending already (its message is kept) | in this order: `422` field `message: too_long \| invalid` (before the limit); `429 rate_limited` (`dir_join`); `404` not visible, or the caller's account is under deletion (§3.4); `409 already_member`; `409 join_request_declined` with `retry_after` while the cooldown lasts; v0.30: `422` field `message: required`, not while a request is pending; `409 join_requests_full` when the caller has 10 pending requests or the server 100 |
| `GET /api/users/me/join-requests` | any account | — (v0.30, GEL-150) | `200 OwnJoinRequest[]`, newest first: what is pending, and what was declined while its 7-day cooldown lasts. Also for a server that left the directory, and while the directory is off; not for a blocked server | — |
| `DELETE /api/users/me/join-requests/{server_id}` | any account | — (v0.30, GEL-150) | `204`; a withdrawal starts no cooldown | `404` no pending request |
| `GET /api/servers/{id}/listing` | any member | — | `200 ListingSettings` | `404` not a member; `403 server_blocked` |
| `PUT /api/servers/{id}/listing` | owner | `{"listed": bool, "description": string, "language": string, "topic"?: string, "join_mode": "open"\|"request", "tag"?: string, "tag_emoji"?: string, "request_prompt"?: string, "message_required"?: bool}`, `listed`, `description`, `language` and `join_mode` required; `topic` (v0.30) a key from the list, `""` = none, which only an unlisted server may have, absent = none; `description` trimmed, one line, ≤ 300 chars, not empty while `listed`; from v0.30 it is the server's own (§4.1), which `PATCH /api/servers/{id}` changes too; `tag` and `tag_emoji` (v0.29) as below: absent = both stay, either one sent = both are replaced, `""` = none; `request_prompt` (v0.30) trimmed, one line, ≤ 200 chars, `""` = none, and `message_required`: absent = stays | `200 ListingSettings`; while delisted the save succeeds and the listing stays hidden (`delisted: true`) | `404` not a member; `403 forbidden` not the owner; `403 server_blocked`; `422` fields `listed: required`, `description: required \| too_long \| invalid`, `language: required \| invalid`, `topic: required \| invalid`, `join_mode: required \| invalid`, `tag: required \| invalid \| too_short \| too_long \| not_listed`, `tag_emoji: invalid`, `request_prompt: too_long \| invalid` |
| `GET /api/servers/{id}/join-requests` | owner, `moderate_members` | — | `200 JoinRequest[]`, pending only, oldest first, at most 100 | `404` not a member; `403 forbidden`; `403 server_blocked` |
| `POST /api/servers/{id}/join-requests/{user_id}/accept` | owner, `moderate_members` | none | `204`; the requester becomes a member (`jn` to them), or only loses the request if they are a member already | `404` no pending request, the requester was banned meanwhile (the request is deleted), or the requester's account is under deletion (§3.4); `403 forbidden`; `403 server_blocked` |
| `POST /api/servers/{id}/join-requests/{user_id}/decline` | owner, `moderate_members` | none | `204`; the requester sees `request: "declined"` for 7 days and hears of it (`jd`, and a push of the kind for requests; v0.30) | `404` no pending request; `403 forbidden`; `403 server_blocked` |
| `POST /api/servers/{id}/join-requests/decline-all` | owner, `moderate_members` | v0.30: `{"user_ids": uuid[]}`, 1 to 100: the requests the person saw | `200 {"declined": int}`; each person's cooldown starts. Ids without a pending request are passed over, a request that is not named stays | `422` field `user_ids: required \| too_many`; `403 forbidden`; `403 server_blocked` |
| `GET /api/servers/{id}/join-requests/history` | owner, `moderate_members` | v0.30: `?before=`: `next` of the page before | `200 {"entries": DecidedJoinRequest[], "next": int\|null}`: the last 30 days, newest first, 50 per page. A withdrawn request is not in it | `422` field `before: invalid`; `404` not a member; `403 forbidden`; `403 server_blocked` |

- The queue routes work whatever the listing, the delist or `API_DIRECTORY` say, so pending requests can always be answered.
- After every new request (`201`), withdrawal, accept and decline, the owner and every member holding `moderate_members` get `jq` with the new pending count; an accepted requester gets `jn` (protocol-gateway §3). Both are best effort; the next REST read catches up.
- Joining by invite, joining through the directory and a ban each delete the person's request for that server; from v0.30 on they send `jq`, too.
- v0.30 (GEL-146): while a request is pending, whoever answers it reads the requester's profile (§3.2) and may ask them back with a message request (§5.1). Both end with the decision; a conversation that was opened stays.
- Deleting an account (§3.4) deletes all its pending requests in its first phase and sends `jq` with the smaller count to the servers they were for.
- The join mode governs only the directory; `join_approval` (§4.1, v0.30) governs invite links and overrides the join mode: while it is on, a `Listing` says `"request"`, and `ListingSettings` keeps the owner's own choice. Switching the mode or unlisting keeps the pending requests.
- Reporting a listing uses `POST /api/servers/{id}/reports` (§4.5).

#### Server tags (v0.29, GEL-98, `directory/tags.rs`)

A listed server may have a tag: 2 to 4 letters or digits, kept as typed, and optionally one emoji of the standard set. Two servers may have the same. The owner sets it with the listing (`PUT /api/servers/{id}/listing`); the audit log records changes as the fields `tag` and `tag_emoji`. A member may wear the tag of one of their servers after their name; nobody wears one without choosing it.

`ServerTag`: `{"server_id", "text", "emoji": string|null}`. `tag: ServerTag|null` comes with every payload that carries a person's name style: `Member` rows, the gateway's `ProfileSummary`, `PublicProfile`, a DM's `peer` and a group's `members`. Friend rows leave it out, and `GET /api/me` does too. The server checks on every read that the directory is on, the server is listed and neither delisted nor blocked, and the person is a member; else the field is `null`, also for the server's own members. A reduced card (§5.7) has `null` too. Clients show the tag in messages, the member list and the profile card; a click reads `GET /api/directory/listings/{id}`, where `404` means that this server is not available to the viewer.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/me/server-tag` | — | `200 {"server_id": uuid\|null, "tags": [{"server_id", "name", "icon_url", "text", "emoji"}]}`: the chosen server, and the tags the account may wear, by server name. While the chosen server's tag does not show, `tags` leaves it out | `404` while the directory is off |
| `PUT /api/me/server-tag` | `{"server_id": uuid\|null}`, `null` = none | `200`, as `GET` | `422` field `server_id: unavailable`; `404` while the directory is off |

- Leaving a server, being removed or banned clears the choice for good. An unlisted, delisted or blocked server only hides the tag: it shows again once the server is back.
- A change, whether of the choice, the tag, the listing or an operator's measure, reaches open clients as the usual profile change of each wearer (`k:"m"`, `pf`): a background worker sends them, so a listing with many wearers takes a few seconds and the owner's request does not wait. The account's own `pf` (with `u`) also says that its choice may have changed: read `GET /api/me/server-tag` again.

### 4.8 A server's own emoji (v0.23, GEL-349, `servers/emoji.rs`)

`ServerEmoji`: `{id, name, url, uploader_id: nullable uuid, created_at: ts}`. `name` is 2 to 32 of `[A-Za-z0-9_]` and one of a kind in its server whatever its case. `url` is `/api/server-emoji/{server}/{id}`, read with the session like a server icon; what it shows never changes. `uploader_id` is `null` once the uploader left the server or deleted the account. They come with `GET /api/servers/{id}` as `emoji`, by name.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `POST /api/servers/{id}/emoji?name={name}` | raw image ≤ 256 KiB, ≤ 128×128, PNG/JPEG/WebP, not animated | `201 ServerEmoji` | `422 name: invalid/taken`, `emoji: limit` (50 per server) |
| `PATCH /api/servers/{id}/emoji/{emoji_id}` | `{name}` | `200 ServerEmoji` | `422 name: invalid/taken` |
| `DELETE /api/servers/{id}/emoji/{emoji_id}` | — | `204` | — |

All three need `manage_server`. Every change sends members `{"k":"a"}` (protocol-gateway §4.2), on which the app reads the detail again. Audit: `server.emoji_add`, `server.emoji_rename` (changes `name`), `server.emoji_delete`; the target is the name.

**Token.** In a message's text and as a reaction's `emoji` one is `<:name:id>`, with the name it had when it was written. The id alone says which it is, so a renamed one counts as the same reaction; all reactions with it on one message share one `emoji` string. How a token shows is ui-chat §20.1. A reaction notice (`rx`) already carries `:name:`.

### 4.9 Events of a server (v0.32, GEL-280, `servers/events.rs`)

`Event`: `{id, server_id, channel_id, title, description, starts_at, ends_at: ts|null, creator: Person|null, editable, going, going_count, people: Person[]}`, `Person` `{id, name, avatar_url}`. `channel_id` is a voice channel of the server. `description` is `""` without one. `creator` is `null` once the account is deleted. `editable`: the caller may change and cancel it. `going` is the caller's own mark, `people` the first five who are going, in the order they said so. An event is over at its `ends_at`, without one two hours after its start; from then on no route knows it.

| Route | Body | Answer | Errors |
|---|---|---|---|
| `GET /api/servers/{id}/events` | — | `200 {"events": Event[]}` by start: those that are not over and start within 30 days. Members with `manage_channels`, and the creator, also read later ones | `404` not a member |
| `POST /api/servers/{id}/events` | `EventPlan` | `201 Event` | `403` without `manage_channels`; `422`; `409 events_full` at the 101st that is not over |
| `PUT /api/events/{id}` | `EventPlan`, whole | `200 Event` | `403` neither `manage_channels` nor the creator; `404`; `422` |
| `DELETE /api/events/{id}` | — | `204`: cancelled, and gone at once | as `PUT` |
| `PUT`, `DELETE /api/events/{id}/going` | — | `200 Event`; idempotent | `404` |

`EventPlan`: `{title, description?, channel_id, starts_at, ends_at?}`. `422` codes: `title` `required`, `too_long` (100), `invalid`; `description` `too_long` (1000), `invalid`; `channel_id` `invalid` (no voice channel of the server that the caller sees); `starts_at` `too_soon` (past, with a minute of slack; a start left as it was may be past), `too_late` (more than 366 days ahead); `ends_at` `too_soon` (not after the start, or past), `too_late` (more than 14 days after the start).

Whoever does not see the voice channel does not see the event: it is missing from the list, and the other routes answer `404`. Deleting the channel cancels its events.

A worker looks every five seconds for events whose start has come. It marks one as announced before it sends anything, so each start is announced at most once, also after a restart; moving the start clears the mark. Whoever is going and still sees the channel gets the frame `ev` (protocol-gateway §3) and a push. Moving the start and cancelling tell them too, except whoever did it; changing the title, text, channel or end tells nobody.

The push is of the kind for servers (§8). Do Not Disturb, a muted server and the level "none" hold it back, and `ev` carries `q` then. Its tag is the notice's `id`. "{title} is starting" with "{channel} · {server}" leads to the voice channel; "{title} was moved" and "{title} was cancelled" lead to the overview. The server does not know the reader's time zone, so the push of a moved event names no time. With `hide_content` the title is "An event is starting" (moved, cancelled) and the text empty.

An event is deleted with its marks 30 days after it was over. Every change sends the server's members `{"k":"ev"}` (protocol-gateway §4.2). Events are not in the audit log.

A v0.31 server answers these routes `404`: the clients then show no section (remove in v0.33).

### 4.10 The whiteboard (v0.32, GEL-284, `servers/whiteboard.rs`)

One board per server. `ServerView` says `whiteboard: true`; a v0.31 server sends no such field, and the clients then offer no board (`remove in v0.33`). `Element`: `{id, author_id, z, revision, kind, data}`; the kinds and what `data` holds are in ui-whiteboard §1.

| Route | Body | Success | Errors |
|---|---|---|---|
| `GET /api/servers/{id}/whiteboard?since=<revision>` | — | `200 {revision, floor, more, limit, elements: Element[], removed: {id, revision}[]}`: what changed after `since` (default 0), oldest change first, up to 250 per answer. With `more`, ask again with `since=revision`. `floor`: removals up to this revision are not listed any more. `limit`: how many elements fit (5000) | `404` non-member, `403 server_blocked` |
| `PUT /api/servers/{id}/whiteboard/elements/{element}` | `{kind, data}` | `200 Element`: a new element under an id of the client's own, or the caller's own one again: replaced, or put back in its old place after it was removed. Repeating it is safe | `403 forbidden`/`timed_out`/`rules_not_accepted`/`waiting_period` as `send_messages` answers; `403 forbidden` someone else's; `409 whiteboard_full`; `422 validation_failed` (`fields.data`) |
| `PATCH …/elements/{element}` | `{kind, data}` | `200 Element`: the caller's own element changed | as `PUT`; `404` no such element (any more) |
| `DELETE …/elements/{element}` | — | `204`, also when it is gone already | as `PUT`; someone else's needs `manage_server` |
| `DELETE /api/servers/{id}/whiteboard` | — | `204`: the board is empty | `403 forbidden` without `manage_server` |

The three element routes count against the bucket `board` (600 a minute per account) instead of `api`: a fast hand draws several strokes a second. Clearing writes `server.whiteboard_clear` to the server's audit log. Every change reaches the sockets that have the board open (protocol-gateway §6.7). The data export has the person's own elements in `whiteboard.json` (§3.4), and deleting an account deletes them.

### 4.11 Bots (v0.32, GEL-292, `servers/bots.rs`)

A bot is a member with a token instead of a sign-in (`bot-api.md`). `Member` has `bot: bool`, always sent; `Author`, a reply's `author` and `PublicProfile` have `bot: true` for a bot and leave it out otherwise. A v0.31 server sends none of them: the clients then hide the section Bots (remove in v0.33). A v0.31 client shows a bot as an ordinary member.

`Bot`: `{user_id, name, avatar_url: nullable, role_ids: uuid[], created_by: {id, name}|null, created_at: ts, last_used_at: nullable ts}`. `created_by` is `null` once that account is deleted, `last_used_at` is exact to about 5 minutes and `null` until the current token is used.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/servers/{id}/bots` | — | `200 Bot[]`, oldest first | — |
| `POST /api/servers/{id}/bots` | `{name}` | `201 Bot` with `token`, sent this once | `409 bots_full` (10 per server); `422 name` as an account's |
| `PATCH /api/servers/{id}/bots/{bot_id}` | `{name}` | `200 Bot` | `422 name` |
| `POST /api/servers/{id}/bots/{bot_id}/token` | — | `200 {token}`; the old token and its sockets end | `403 permission_not_held`: the bot may do or see something the caller may not |
| `PUT`, `DELETE /api/servers/{id}/bots/{bot_id}/avatar` | raw image as `PUT /api/me/avatar` | `200 Bot` | as `PUT /api/me/avatar` |
| `DELETE /api/servers/{id}/bots/{bot_id}` | — | `204`; the token and its sockets end, the messages stay under the bot's name | — |

All need `manage_server`, and a bot that holds roles only answers to who outranks it (`403 role_hierarchy`). Roles are set as a member's (§4.2a). A bot cannot be kicked or banned; delete it. A timeout, a nickname and a block work as on a member. A DM, a friend request and a report to or about a bot are refused, and nobody transfers a server to one. Members and people counts elsewhere (directory, invite, operator area) and the statistics (§4.4b) leave bots out. Audit: `server.bot_create`, `server.bot_update` (changes `name` or `picture`), `server.bot_token`, `server.bot_delete`; the target is the bot.

### 4.12 Webhooks (v0.32, GEL-337, `servers/webhooks.rs`, `webhooks.rs`)

A webhook is an address another service posts to (`webhook-api.md`). It writes as an account of its own that is no member of the server and that nobody signs in to. `Author` and a reply's `author` have `webhook: true` for it, and `bot: true` as well; `name` is the one the message was sent under. A v0.31 client reads neither and shows the name without a label. Clients open no profile for such an author, and start a new group where the name changes between two messages.

`Webhook`: `{id, channel_id, name, avatar_url: nullable, allow_mentions: bool, token_end: string, created_by: {id, name}|null, created_at: ts}`. `id` is the `author.id` of its messages. `token_end` is the last 4 characters of the address.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/servers/{id}/webhooks` | — | `200 Webhook[]` of all channels, oldest first | — |
| `POST /api/channels/{id}/webhooks` | `{name}` | `201 Webhook` with `token`, sent this once. The address is `/api/webhooks/{id}/{token}` | `409 webhooks_full`; `422 name` as an account's; `403 forbidden`: the caller cannot write in the channel or not embed links; `403 timed_out`, `rules_not_accepted` or `waiting_period` as for a message (§4.3) |
| `PATCH /api/channels/{id}/webhooks/{webhook_id}` | `{name?, allow_mentions?}` | `200 Webhook` | `422 name`; `403 permission_not_held`: turning mentions on needs `mention_everyone` |
| `POST /api/channels/{id}/webhooks/{webhook_id}/token` | — | `200 Webhook` with the new `token`; the old address ends | the `403`s as above; `403 permission_not_held`: the webhook may mention everyone and the caller may not |
| `PUT`, `DELETE /api/channels/{id}/webhooks/{webhook_id}/avatar` | raw image as `PUT /api/me/avatar` | `200 Webhook` | as `PUT /api/me/avatar` |
| `DELETE /api/channels/{id}/webhooks/{webhook_id}` | — | `204`; the address ends, the messages stay under the webhook's name | — |

All need `manage_server`. Only text channels have webhooks. Deleting the channel deletes them. Audit: `server.webhook_create`, `server.webhook_update` (changes `name`, `avatar` or `allow_mentions`), `server.webhook_token`, `server.webhook_delete`; the target is the webhook.

---

## 5. Direct messages, message requests and friends (`backend/api/src/dms/`, `backend/api/src/friends/`; web `web/src/dms/`, `web/src/friends/`)

`DirectMessage`: `{id: uuid (the DM channel id), kind: "dm", created_at: ts, peer: {id, name, avatar_url: nullable}, request?: {incoming: bool, remaining: int}, blocked?: true}`. `blocked` (the caller blocks the peer) is present only while true (v0.11, #565, §5.4). v0.11 also sent `closed` (the peer blocks the caller); since v0.12 (#619) nothing tells the caller. `request` is present only while the DM is a message request (v0.11, #563): `incoming: true` means the peer started it and the caller accepts or declines; otherwise the caller started it and may still send `remaining` messages (0 to 3).

v0.29 (GEL-335): `peer` and each member of a group carry `avatar_decoration` and `accent_color`, both nullable, for the frame around their avatar; `accent_color` is `null` where the caller reads the reduced card (§5.7). So does each entry of `friends` in `FriendList` (§5.3), beside `user`.

v0.32 (GEL-322): `callable: bool`, for groups too: whether the caller can call here. `false` for a message request, a deleted account, or a block by the caller. A block by the peer shows only when calling (`call_unavailable`). A server older than v0.32 sends none, and the clients then hide "Anrufen" (`remove in v0.33`).

v0.28 (GEL-282): `pinned_at?: ts` is present while the caller has the DM pinned, `closed_at?: ts` while they have it closed (only `GET /api/dms/{id}` and `POST /api/dms` can show it, the list leaves closed DMs out). Both belong to the caller alone: the peer sees neither. A closed DM keeps its history and comes back into the caller's list with the next message they read there (also their own, a scheduled one or a poll's end; not one the peer keeps for themselves under a block, #619) and when they call `POST /api/dms` with the peer. Closing keeps the pin and the mute. Each change reaches the caller's sockets as `{"op":"dm","c":<id>}`, so the list is read again.

### 5.1 Who may open a DM (v0.11)

- Friends open an ordinary DM.
- People who share a server open a **message request**: the opener may send at most 3 messages of plain text, with no links (anything that reads as a host name, a scheme, `www.` or an IPv4 address, also when split by invisible characters or markdown marks), mentions, files, GIFs or polls (`422` with `fields.content` `request_link` | `request_mention`, `fields.attachment_ids`/`fields.gif` `request_text_only`; an edit follows the same text rules). Every message sent counts, deleted ones too. The recipient can neither write nor react before accepting (`403 message_request_pending`). The fourth message is `409 message_request_limit`.
- Anyone else gets `403 dm_not_allowed` and can only send a friend request by code (§5.3).
- v0.28 (GEL-320): someone who turned message requests off (§5.6) gets none from a shared server: a new DM from someone who is not a friend answers `403 dm_not_allowed`, as for a stranger. Friends, DMs that exist and pending requests stay as they are.
- v0.30 (GEL-146): a pending request to join a server counts as sharing that server for whoever answers it, so they can ask the requester back. It does not count for the requester: they get `403 dm_not_allowed`, also in a conversation that was opened and not written into.
- v0.20 (GEL-157): a server whose active pause of joins covers DMs (§4.3) does not count as shared. People who are not friends and share only such servers get `403 dms_paused` for a new DM, and the sender of a pending request gets `403 dms_paused` when writing, editing or reacting in it. Friends, DMs that exist as ordinary DMs, accepting a request and reading stay as they are.
- Every DM that existed before v0.11 counts as accepted. Removing a friend or leaving the shared server does not close a DM or a pending request.
- A request nobody wrote into yet (opened, no message) goes to whoever writes first: when the other person calls `POST /api/dms`, the answer is the same channel with `request.incoming: false`.
- Accepting does not make the two friends. Becoming friends accepts a pending request between them.
- Declining is silent: the request leaves the recipient's list, whatever is left of the sender's 3 messages is stored without a push, and the sender's view (`remaining`) is the same as for a request nobody answers. The recipient may still accept it later.

### 5.2 DM routes

| Method & path | Web fn | Request | Success | Errors |
|---|---|---|---|---|
| `GET /api/dms` | `listDms` | — | `200 DirectMessage[]`: v0.28 pinned ones first by `pinned_at` DESC, then by newest message time (or channel creation when empty) DESC, then id. Requests sent **to** the caller and (v0.28) DMs the caller closed are not in it | 401 |
| `GET /api/dms/{id}` | `getDm` | — | `200 DirectMessage`, also an incoming request | `404` not a participant |
| `POST /api/dms` | `openDm` | `{user_id: string}` | `201` newly created, `200` existing (idempotent per pair, whatever the relation is now); v0.28 a DM the caller closed is open again | `422 user_id: required\|invalid` (also self); `404` unknown user; `403 dm_not_allowed` (v0.11) for a new DM (v0.28 also from a shared server while the peer takes no message requests, §5.6), `403 dms_paused` (v0.20, §5.1) while a pause covers every shared server, with a stranger |
| `GET /api/dms/requests` | `listRequests` | — | `200 DirectMessage[]`: requests to the caller that were written into and not declined, newest message first | 401 |
| `POST /api/dms/{id}/accept` | `acceptRequest` | — | `200 DirectMessage` without `request`; both sides get `{"op":"dm","c":<id>}` | `404` not an incoming request of the caller |
| `POST /api/dms/{id}/decline` | `declineRequest` | — | `204` | `404` as accept |
| `PUT /api/dms/{id}/pin`, `DELETE /api/dms/{id}/pin` | `pinDm`, `unpinDm` | — | v0.28 (GEL-282): `200 DirectMessage` pinned (a pinned one keeps its `pinned_at`) or not | `404` not a participant, or an incoming request |
| `POST /api/dms/{id}/call/answer` | `answerCall` | `{accept: bool}` | v0.32 (GEL-322): `204`; the ring stops on all devices of the caller. With `accept: true` the client then joins (protocol-gateway §5.2.6) | `404` no open ring: answered elsewhere, or the call is over |
| `POST /api/dms/{id}/close` | `closeDm` | — | v0.28 (GEL-282): `204`; the DM leaves the caller's list and is read up to its newest message (`rd`, §7) | `404` as pin; `409 message_request_open` for a message request, which its recipient declines instead |

Messages, reads, notification settings and attachments of a DM use the channel routes below with the DM id as `{id}`; permissions do not apply in DMs (both participants may send/upload, within the request rules above), and only the author may delete (`messages/mod.rs`). The recipient of a request hears of it with its first message: `{"op":"mr"}` (protocol-gateway §3) and a push "X möchte dir schreiben" to `/d/requests`, once per request.

### 5.3 Friends (v0.11, #563)

`Person`: `{id, name, username (v0.22), avatar_url: nullable}`. `FriendList`: `{friends: [{user: Person, since: ts, status?: "o"|"i", deactivated?: true (v0.30)}], incoming: [{user: Person, created_at: ts}], outgoing: [{user: Person, created_at: ts}]}`, each newest first. `status` is the friend's presence when online or idle, read when the list is fetched (not live; the web reads the list again every 60 s while it is shown).

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/friends` | — | `200 FriendList` | 401 |
| `POST /api/friends/requests` | `{user_id}` (someone whose card the caller can see) **or** `{code}` (`K7QX-M2PD`, case and dash optional) **or** (v0.22) `{username}`, which may also be a friend code without its dash; the code wins | `201 {status: "pending", peer: Person}` for a new request; `200` with `"pending"` when it was pending already, or `"friends"` when the other person had asked the caller (that accepts theirs) | `422` `user_id: required\|invalid\|self`, `code` and `username: invalid\|self\|exclusive` (more than one given), (v0.17) `code: unknown` (v0.22 also `username: unknown`) for one no account has, of a deleted account or of someone who blocks the caller (before: `404`); `404` `user_id` unknown, deleted or not visible; `409 already_friends`; `409 friend_request_declined` with `retry_after` (1 h after a decline); `409 friend_requests_full` (50 outgoing pending); `429 rate_limited` for code and username lookups (together 20 per hour and account) |
| `POST /api/friends/requests/{user}/accept` | — | `204`; a pending message request between the two is accepted too | `404` no pending request from `{user}` |
| `POST /api/friends/requests/{user}/decline` | — | `204`; not silent, the request leaves both lists, and `{user}` may ask again after 1 h | `404` |
| `DELETE /api/friends/requests/{user}` | — | `204`, the caller withdraws their request. Asking again within 1 h is quiet: no second push | `404` |
| `DELETE /api/friends/{user}` | — | `204`; their DM stays usable | `404` not friends |
| `GET /api/me/friend-code` | — | `200 {code}`, created on first use | 401 |
| `POST /api/me/friend-code` | none (CSRF) | `200 {code}`, a new one; the old one stops working at once | 401 |

v0.28 (GEL-320): a request the recipient's setting refuses (§5.6) answers exactly as for no such person: `404` by `user_id`, `422` `code: unknown` or `username: unknown`. The checks run in this order: account gone or blocking the caller, `blocked`, `user_deactivated`, `already_friends`, asking back (always works), already pending (`200`), `friend_request_declined`, then the setting.

Every change goes to both accounts' sockets as `{"op":"fr"}` (protocol-gateway §3), which read `GET /api/friends` again. A new request (not one re-sent within an hour of withdrawing it) pushes "X hat dir eine Freundschaftsanfrage geschickt" to `/d/friends`. Friend-request pushes belong to no channel, so channel notification settings do not hold them back.

### 5.4 Blocking (v0.11, #565, `backend/api/src/blocks/`)

`Blocked`: `{id, name, avatar_url: nullable, created_at: ts}` (when the block was made).

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/users/me/blocks` | — | `200 Blocked[]`, newest first | 401 |
| `PUT /api/users/me/blocks/{user}` | none (CSRF) | `204`, idempotent | `422 user_id: self`; `404` unknown or deleted; `409 blocks_full` (1000) |
| `DELETE /api/users/me/blocks/{user}` | none (CSRF) | `204`, idempotent | 401 |

While A blocks B, every new private path between them is closed both ways: opening a new DM, message requests and friend requests. A gets `403 blocked`, also for writing, editing or reacting in an existing DM. B gets what an unreachable person gives, never "blocked": `403 dm_not_allowed` for a new DM, `404` for a friend request. The history of an existing DM stays readable for both.

In an existing DM nothing tells B (v0.12, #619): B's composer stays and B writes on. B's messages are stored as sender-only (`messages.sender_only`): `201` with the message as usual, the same request rules and limits, but only B reads them. A's history, search, jump-to-message (`context`), unread and mention counts and DM order leave them out, and no live event (`c`/`e`/`d`) or push goes out for them, not even to B's other devices (they see them on the next history load). B may edit, delete and react on them. B's reactions on A's messages are stored sender-only too (`message_reactions.sender_only`): B's answers and history show them, A's and every event do not; given again after an unblock, a reaction becomes open. B's edit of a message A has seen (text or alt texts) answers as any edit since v0.13 (GEL-21; v0.12 answered `403 dm_closed`, #626) and is stored as B's own view of it (`messages.sender_only_content`, `sender_only_edited_at`, `sender_only_descriptions`, `sender_only_revision`): B reads B's text everywhere (history, search, jump-to-message, every quote of it, B's export) with only the link previews of links still in it, A keeps what A saw, also after an unblock. Its `e` event reaches B's sockets only; later events of the message, and of answers quoting it, carry each their own view. An edit after the unblock is everyone's again (an edit back to the text A reads included); an alt text that only drops B's own one changes nothing for A and sends A no event. A's edits get `403 blocked` as before. An answer that A can read loses its `reply_to` when it points at a sender-only message. Unblocking leaves sender-only messages hidden from A.

Blocking ends their friendship, deletes friend requests both ways and declines a pending message request from B (its messages stay), in one transaction. A request A sent stays open: while the block stands it is in neither side's `GET /api/dms/requests` and `POST /api/dms/{id}/accept` answers `404`; after an unblock it is live again. B's pushes and mention counts (`mention_count`, §7) do not reach A, in DMs and on shared servers, and the clients raise no toast or notification for B's messages. The clients fold B's messages in server channels ("N blockierte Nachrichten · Anzeigen") and hide B's typing; in a DM under a block the server drops typing (`op: "y"`) both ways. Unblocking leaves an accepted DM usable and restores no friendship.

A's sockets get `{"op":"bl"}` (protocol-gateway §3) and read the list and `GET /api/dms` again, plus `mr` when B's request to A was declined; B is not told, and only hears `fr` when a friendship or a friend request went.

### 5.5 Private nicknames (v0.28, GEL-313, `backend/api/src/nicknames.rs`)

`Nickname`: `{user_id, nickname}`. A nickname is a name an account gives a friend, which only that account reads. It is trimmed and has 1 to 32 characters (Unicode scalar values), none of them a control character.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/me/nicknames` | — | `200 Nickname[]`, the caller's own, of accounts not deleted | 401 |
| `PUT /api/users/{user}/nickname` | `{nickname}` | `204`, idempotent; replaces one set before | `400 bad_request` for oneself, or a nickname empty after trimming, longer than 32 characters or with a control character; `404` unknown or deleted; `403 forbidden` not a friend |
| `DELETE /api/users/{user}/nickname` | — | `204`, also when there is none, friends or not | 401 |

A nickname stays when the friendship ends, until its owner removes it, and goes when either account is deleted. A change goes to the owner's sockets alone as `{"op":"nn"}` (protocol-gateway §3), which read `GET /api/me/nicknames` again; the person named is never told. Nothing else on the server uses a nickname: pushes, mails, reports, mentions and the audit log keep the account name. A server before v0.28 answers `404` for the list: clients take that as no nicknames.

### 5.6 Who may send requests (v0.28, GEL-320, `backend/api/src/privacy.rs`)

`Privacy`: `{"message_requests": bool, "friend_requests": "everyone"|"servers"|"code"|"none", "card_friends_only": bool}`, by default `true`, `"everyone"` and `false`, the rules from before. `card_friends_only` (v0.29, GEL-102) is about the profile card, not requests: §5.7.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/privacy` | — | `200 Privacy` | 401 |
| `PUT /api/privacy` | any subset of `Privacy`; a field left out stays as it is | `200 Privacy`, the whole object | `400 bad_request` for a value not in the list, as for any body that does not match; 401 |

- `message_requests: false`: members of a shared server cannot start a message request with the account (§5.1). Friends still open a DM; DMs and requests that exist stay.
- `friend_requests`: who may send the account a friend request (§5.3). `everyone`: anyone. `servers`: members of a shared server (a server whose pause covers DMs counts), and anyone by friend code. `code`: only by friend code. `none`: nobody. A friend code typed into the `username` field counts as the code. Someone the account asked already can always ask back, which makes the two friends.
- A sender refused by either setting hears what a stranger or an unknown person hears, never the setting.
- A change goes to the account's sockets as `{"op":"pv"}` (protocol-gateway §3), which read `GET /api/privacy` again.
- `GET /api/users/{id}` (§3.2) carries for the viewer: `can_message`, `true` when `POST /api/dms` would not refuse them as a stranger (a DM between the two exists; or they are friends; or they share a server and the person takes message requests; or a pause covers each shared server, which answers `dms_paused` itself), `false` for oneself, a block either way and a deactivated account. `can_friend`, `true` when a friend request by `user_id` would not be refused as unknown, blocked, deactivated or already friends: either one has a request pending to the other, or the person's `friend_requests` admits a request by profile. Clients hide "Nachricht senden" and "Freund hinzufügen" while it is `false`.

### 5.7 Who reads the whole card, and what a profile shows as shared (v0.29, GEL-102, `backend/api/src/auth/user.rs`, `mutual.rs`)

Someone who may see a person's card (§3.2, `GET /api/users/{id}`) reads it whole unless the person blocks them (GEL-316), or keeps it to friends (`card_friends_only: true`) and they are no friend. Everyone else reads it reduced: `bio`, `pronouns`, `status_text`, `status_emoji`, `accent_color`, `banner_color`, `banner_url`, `profile_effect`, `card_frame` and the server tag (`tag`, §4.7) are `null` and `card_tinted` is `false`. Name, username, picture, avatar decoration, name style, roles, join date, `created_at` and the presence stay; a block hides the presence too. The person always reads their own card whole.

One rule (`card_whole!`) and one list of the fields that stay (`ProfileCard::reduced`) serve every answer that carries card fields: `GET /api/users/{id}`, the banner download, member rows, the friend list, DMs and message requests, a report's copy of the profile, and on the gateway server events and `pf` (protocol-gateway §6.1). Clients of any version get the reduced card. Starting or ending a friendship and switching the setting send the card again to those it changes for.

`GET /api/users/{id}` carries for a viewer who reads the whole card:

- `friends_since`: since when the two are friends, `null` when they are not.
- `mutual_servers`: `{"items": [{"id", "name", "icon_url": string|null}], "more": int}`, the servers both are members of.
- `mutual_friends`: `{"items": [{"id", "name", "username", "avatar_url", "name_font", "name_color"}], "more": int}`, the viewer's friends who are the person's friends too. Someone deleted or deactivated is left out, and anyone who blocks the viewer or the person or is blocked by either.

`items` holds the first 20 by name, `more` how many come after them. For a reduced card and for oneself both lists are empty and `friends_since` is `null`.

- `operator` (v0.29, GEL-106): the person is an instance operator now and shows it (`profile_badge`, §4.6). `false` on a reduced card. No other shape carries it. Clients draw the badges from it, `created_at` and, in a profile opened from a server, the member's role (ui-auth-settings-dialogs §8.1).

## 6. Messages (`backend/api/src/messages/mod.rs`; web `web/src/messages/api.ts`, `types.ts`)

### 6.1 Shapes

`Message` (`messages/mod.rs:71-100`; web `messages/types.ts:22-53`):

| Key | Type | Presence |
|---|---|---|
| `id` | uuid | always |
| `channel_id` | uuid | always |
| `author` | `{id: uuid, name: string, avatar_url: nullable string, deleted?: true}` (v0.22, GEL-291: `deleted` only for a deleted account, then `name` is `""`) | always |
| `content` | string (≤ 2000 chars, may be `""` for GIF/attachment-only) | always |
| `created_at` | ts | always |
| `edited_at` | nullable ts | always |
| `revision` | integer (i64) — durable delivery revision; higher = newer | always |
| `created_order` | integer (i64) — immutable insert order | always |
| `attachments` | `Attachment[]` | always (may be `[]`) |
| `reactions` | `{emoji: string, user_ids: uuid[]}[]`, sorted by emoji (text), user_ids sorted | always |
| `gif` | `Gif` (§12) | optional (absent when none) |
| `poll` | `Poll` (v0.23, GEL-90, §6.5) | optional; `content` is then its question, plain text: no formatting, mentions or link previews |
| `system` | `{kind: string, params: object}` (v0.23, GEL-90, §6.5) | optional; a line the server wrote. Clients say it in their own language; `content` holds the facts for a client that does not know the kind |
| `mentions` | uuid[] — users the server resolved as mentioned, as the reader may see them: an invisible member `@here` reached is listed only for themselves (messages sent from v0.13 on, GEL-43; older ones keep everyone `@here` reached) | always |
| `mention_everyone` | bool | always |
| `reply` | `Reply` | optional |
| `forward` | `{created_at: ts, origin?: {server_id?: uuid, channel_id: uuid, channel_name?: string, channel_starter_key?: string (v0.30), message_id: uuid}}` (v0.24, GEL-151) | optional; the message is a copy of another one, which was written at `created_at`. `origin` is there only for a reader who sees the original's conversation (it may be `null`); a direct message has neither `server_id` nor `channel_name` |
| `previews` | `LinkPreview[]` | optional, absent when empty |
| `nonce` | uuid | optional; only in the create response and its live event — echo of the client's attempt id |

`Attachment` (`attachments/mod.rs:63-69`): `{id, filename, content_type, size: integer bytes, spoiler?: true}`. `spoiler` (v0.24, GEL-112): the sender marked the file; the clients cover it until clicked, and `GET /api/attachments/{id}` answers as ever.

`Reply` (`messages/replies.rs:20-44`): `{id, deleted: bool, author?: {id, name}, excerpt?: string (≤ 100 chars + "…", spoilers `||x||` → `▒▒▒`), has_attachment?: true, voice_ms?: int (v0.23: the original is a voice message of that length, §9.1b), has_gif?: true, has_poll?: true, joined?: true}`; a deleted/foreign original is exactly `{id, deleted: true}`. `has_attachment`/`has_gif`/`has_poll`/`joined` are omitted when false. `joined` (v0.30, GEL-138): the original is the line that its author joined (§6.5); clients say so in place of the excerpt. With `has_poll` (v0.23) the excerpt is the poll's question, plain text. `reply_to` is stored unchecked; an id outside the channel renders as deleted.

`LinkPreview` (`previews/mod.rs`): `{url: string, kind?: "image"|"video"|"audio", title?, description?, site_name?, image?: {url: "/api/previews/{id}/{file}", width, height, animated?: true}, more_images?: {url, width, height}[], author?, published_on?: "YYYY-MM-DD", theme_color?: "#rrggbb", youtube_id?: 11 chars, spoiler?: true}`. `spoiler` (v0.24, GEL-112): the link is inside `||…||` (before v0.24 such a link had no card); the card stays covered until clicked. Since v0.24 (GEL-124), only on page cards fetched from then on: `more_images` are the page's images after `image` (at most 3, absent when there are none), `author` one line of at most 100 characters, `published_on` the day as the page writes it, without a time zone. `kind` absent = a page card (every preview before v0.16; a kind a client does not know reads as a page). `"image"`: a link straight at a picture, with `image` only (no text), `animated` when it has more than one frame. `"video"`/`"audio"`: a link straight at a media file, with `title` = its file name and nothing else; the client loads it from the link's host only after a click (GEL-159). Web keeps only http(s) `url`, images under `/api/previews/` with positive size, ids matching `^[A-Za-z0-9_-]{11}$`, and drops an `"image"` preview without such an image (`messages/types.ts`, `asPreviewList`).

`MessagePage` (`messages/mod.rs:110-114`): `{messages: Message[] (oldest → newest), has_more: bool}`. The web adds a client-only `older` cursor (`messages/pages.ts:153-157`); the server never sends it.

Wire-shape caveat: live events re-encoded through Redis Lua cjson may turn `[]` into `{}` (`messages/types.ts:143,216,232-248`). REST responses are plain serde and never do this, but a native client sharing one decoder for REST and `/ws` should accept `{}` as an empty list for `attachments`, `reactions`, `mentions`, `previews`.

### 6.2 History and pagination

`GET /api/channels/{id}/messages?before=&after=&limit=` (`messages/mod.rs:242-263, 809-894`; `messages/validate.rs`)

| Param | Accepted forms | Meaning |
|---|---|---|
| `before` | `"{created_at}\|{uuid}"` (preferred), a message uuid of this channel, or an RFC 3339 time | page of messages strictly older than the bound |
| `after` | same | page strictly newer than the bound |
| `limit` | 1..=100, default 50 | page size |

- `before` and `after` together → `422 before: invalid`. Unparseable cursor → `422 {field}: invalid`; a uuid cursor not in the channel → `422 {field}: invalid`.
- No cursor: newest `limit` rows. `has_more` = more older rows exist.
- `before`: rows `(created_at, id) < bound` ordered DESC, then reversed; `has_more` = more older rows.
- `after`: rows `> bound` ASC; `has_more` = more newer rows.
- Response always oldest → newest. Attachments, replies and previews are filled in.
- `404` for an unknown channel or a non-member.
- A voice channel has a chat of its own (v0.16, GEL-211): every route of this section, of search (`scope: channel`), reactions, attachments, read state (§7) and notification settings (§8) takes a voice channel's id as it takes a text channel's, with the same permissions (`send_messages`, `send_files`, `add_reactions`, `embed_links`, `read_history`, `manage_messages`, `mention_everyone`) and for the members who may see the channel. Joining the call is not needed. A server before v0.16 answers `404` for a voice channel on all of them.

Web usage (`messages/queries.ts:336-347`, `pages.ts:147-182`, `rules.ts:7`): first page `?limit=50`; older pages `?before={oldest.created_at}|{oldest.id}&limit=50` while `has_more`. **Encode query values** (`URLSearchParams`): the cursor contains `:`/`|` and, for context cursors, `+` which must become `%2B`.

### 6.3 Write routes

| Method & path | Web fn | Request | Success | Errors |
|---|---|---|---|---|
| `POST /api/channels/{id}/messages` | `createMessage` (`messages/api.ts:29-46`) | Text: `{content, attachment_ids: uuid[], attachment_descriptions?: {uuid: string\|null}, attachment_spoilers?: {uuid: bool}, reply_to?: uuid, nonce?: uuid}` (alt texts of pictures among `attachment_ids`, #575; `attachment_spoilers`, v0.24, GEL-112: which of `attachment_ids` are spoilers). GIF: `{content, gif: {slug, query}, reply_to?, nonce?}` (no `attachment_ids`; `content` may be `""`). Forward (v0.24, GEL-151): `{forward_of: uuid, nonce?}` and nothing else: text, GIF and files of that message become a message of the caller's; a comment is a message of its own after it. | `201 Message` (with `nonce` echoed) | `send_messages` (server); in a text channel with `send_limited`, one of its `send_role_ids` (owner and administrators always; v0.19, GEL-92), else `403 forbidden` (`Only some roles can write in this channel.`); `send_files` when attachments; `422`: `content: required` (nothing to send) / `too_long` (> 2000) / `invalid` (control chars other than `\n`,`\t`); `attachment_ids: exclusive` (v0.23: a voice message with text or another file, §9.1b) / `invalid` (duplicate, unknown, not yours, other channel, expired) / `too_long` (> 10) / `too_large` (sum over the message limit, §9); `attachment_ids.N: mismatch` (bytes don't match type); `attachment_descriptions: too_long` (> 1000 chars) / `invalid` (control chars, id not a picture of this send); `attachment_spoilers: invalid` (id not a file of this send); `size: invalid`; `gif: exclusive\|unavailable\|invalid`; `forward_of: exclusive` (sent with anything else) / `invalid` (gone, or the caller does not see it) / `not_forwardable` (a poll, a line of the server's, or a message only its sender sees); `429` msg bucket, `gif` bucket |
| `PATCH /api/messages/{id}` | `updateMessage` (48) | `{content?, attachment_descriptions?: {uuid: string\|null}, attachment_spoilers?: {uuid: bool}, remove_attachment_ids?: uuid[]}` (no `content`: the text stays; `""`/`null` clears an alt text; `remove_attachment_ids`, v0.24, GEL-108: these files go for good, with their alt texts, for everyone; ids the message does not have are ignored; `attachment_spoilers`, v0.24, GEL-112: marks these files as spoilers or takes the mark off, unknown ids ignored) | `200 Message` (nothing changed returns current; alt texts and spoiler marks alone keep `edited_at`, but bump `revision` and send the edit event; a removed file sets `edited_at`) | author only (`403 You can only edit your own messages.`); `send_messages` and, in a text channel, its `send_role_ids` as for create; `422 attachment_ids: exclusive` (text on a voice message), `system: not_editable`, `forward: not_editable` (a forwarded message, v0.24, GEL-151), `content …` (a message with files or a GIF may have empty text; `content: required` where neither text nor a file nor a GIF would be left; a server before v0.23 answers `gif: not_editable` for a GIF) |
| `DELETE /api/messages/{id}` | `deleteMessage` (51) | — | `204` (also if already gone) | author, or `manage_messages` on a server; in a DM non-author → `403 You can only delete your own messages.` |
| `DELETE /api/messages/{id}/previews` | `removePreviews` (55) | — | `204`; previews removed for good (`suppress_embeds`) | author or `manage_messages` |
| `PUT /api/messages/{id}/reactions/{emoji}` | `messages/reactions.ts:71-76` | — ; `{emoji}` = `encodeURIComponent(emoji)` | `200 Message` (full, updated) | add needs `add_reactions` on a server, also without `send_messages` (GEL-329), and no permission in a DM; `422 emoji: invalid` (not in Unicode 18 emoji list, FE0F-insensitive, and, v0.23, not the token of one of the server's own emoji, §4.8) / `emoji: limit` (20 distinct emoji per message); idempotent |
| `DELETE /api/messages/{id}/reactions/{emoji}` | same | — | `200 Message` | takes away one's own reaction, needs no permission; idempotent |
| `DELETE /api/messages/{id}/reactions/{emoji}/users/{user_id}` | `removalMutationOptions` (`messages/reactions.ts`) | — | `200 Message` | v0.20 (GEL-149): takes away another member's reaction. Needs `manage_messages` on a server; in a DM `403 You can only remove your own reactions.`; `422 emoji: invalid`; idempotent. Audit `message.reaction_remove`, only when one was removed |
| `DELETE /api/messages/{id}/reactions/{emoji}/all` | same | — | `200 Message` | v0.20 (GEL-149): takes away every visible reaction of `{emoji}`. Rights and errors as above. Audit `message.reaction_clear`, only when one was removed |

Content normalisation (server): `\r\n` and `\r` → `\n`, then trim. Optimistic UI: the web inserts a `tmp:<nonce>` row and replaces it by the response or the live event carrying the same `nonce`. Reaction/edit responses should be merged only if `revision` ≥ cached revision (`messages/reactions.ts:78-90`).

### 6.3a Scheduled messages (v0.23, GEL-96, `messages/scheduled.rs`)

The account writes a message now and the server sends it at `send_at`.

`Scheduled`:

```json
{ "id": "uuid", "channel_id": "uuid" | null, "target": Target, "content": "…", "attachments": [Attachment],
  "reply_to": "uuid" | null, "send_at": ts, "created_at": ts, "failure": Failure | null }
```

- `channel_id` is `null` once the conversation is deleted.
- `Target` is `{"kind": "channel", "server_id": uuid | null, "server_name", "channel_name", "channel_starter_key"}` or `{"kind": "dm", "peer": Author | null}`. `server_id` is `null` when the author no longer sees the channel; the names are then those from when it was scheduled. `peer` is `null` once the DM is gone.
- `failure` is set when the message could not be sent. It then stays in the list for 30 days and counts towards the 25.

| Route | Body | Answer | Errors |
|---|---|---|---|
| `GET /api/me/scheduled` | — | `200 {"messages": Scheduled[] (by `send_at`, all conversations), "max": 25}` | 401 |
| `POST /api/me/scheduled` | `{channel_id, send_at: ts, content, attachment_ids?, attachment_descriptions?, attachment_spoilers?, reply_to?, reply_mention?}`; no GIF. The files are uploaded before, as for a message (§9.1), and then no longer expire | `201 Scheduled` | as `POST …/messages`; `422 send_at: too_soon` (less than a minute ahead) or `too_late` (more than 30 days), both with 30 s of slack; `409 scheduled_full` |
| `PATCH /api/me/scheduled/{id}` | `{content?, send_at?}`; a `send_at` also lets a failed message wait again | `200 Scheduled` | `404` sent or deleted meanwhile; `422` as above, `content: required` without text and files, `attachment_ids: exclusive` (text on a voice message, §9.1b) |
| `DELETE /api/me/scheduled/{id}` | — | `204`; its files go with it | `404` sent or deleted meanwhile |
| `POST /api/me/scheduled/{id}/send` | — | `201 Message`, also for a failed one | `404` sent or deleted meanwhile, or no access to the conversation; otherwise as `POST …/messages`. A refused one stays as it was |

A worker looks every second for messages whose time has come and sends them through the steps of `POST …/messages`, so rights, timeouts, blocks, the mention limit and the `msg` bucket are those of that moment, and `created_at` is the time it went out. A rate limit or a server fault is tried again until 24 h after `send_at`; a message missed while the server was down goes out within the same 24 h.

`Failure`: `no_access` (conversation gone, or the author left, was kicked or no longer sees it), `no_permission` (no right to write or send files there, also a timeout or waiting period), `blocked` (the author blocks the peer), `peer_deleted`, `server_blocked`, `message_request` (not accepted yet, used up, or not plain text), `account_inactive` (deactivated, disabled or under deletion at that time), `files` (a file is gone or refused), `too_late` (not sent within 24 h), `rejected` (anything else, such as too many mentions).

Every change, one by the worker included, sends `{"op":"sc"}` to the account's sockets (protocol-gateway §3).

### 6.3b Pinned messages (v0.24, GEL-116, `messages/pins.rs`)

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/channels/{id}/pins` | — | `200 {pins: {message: Message, pinned_at: ts}[], unseen: bool}`, the newest pin first, at most 50 | as `GET …/messages`: the list follows the access to the channel |
| `PUT /api/channels/{id}/pins/{message_id}` | — | `204`, also if it is pinned already | `403` without `pin_messages` or `manage_messages` on a server; in a DM both people may pin, `403 dm_not_allowed` and the request errors as for writing; `404` message not in the channel or not visible to the caller; `409 pins_full` |
| `DELETE /api/channels/{id}/pins/{message_id}` | — | `204`, also if it is not pinned | as `PUT`, without `pins_full` |
| `PUT /api/channels/{id}/pins/seen` | — | `204`; the pins there are now seen on every device | as `GET` |

`unseen`: someone else pinned a message since the account last called `…/pins/seen` (never called: any pin by someone else). The clients show it as a dot on the pin icon. Deleting a message removes its pin. A message only its sender sees (GEL-21) can be pinned by its sender; the other side sees neither message nor pin, and it does not count towards their 50. Changes go out as `pin` (protocol-gateway §3).

### 6.3c Messages saved for later (v0.24, GEL-120, `messages/bookmarks.rs`)

Only the account itself reads its bookmarks.

`Mark`: `{"message_id": uuid, "remind_at": ts | null, "due": bool}`. `due`: the reminder went out and is not done yet.

| Route | Body | Answer | Errors |
|---|---|---|---|
| `GET /api/me/bookmarks/marks` | — | `200 {"marks": Mark[]}`, the newest bookmark first | 401 |
| `GET /api/me/bookmarks` | — | `200 {"bookmarks": [Mark & {created_at: ts, saved: Saved \| null}]}`, the newest first, no pages | 401 |
| `PUT /api/me/bookmarks/{message_id}` | `{remind_at?: ts}` | `200 Mark`. A message saved already keeps its place in the list, and without `remind_at` its reminder | `404` the account cannot read the message; `422 remind_at: too_soon` (past) or `too_late` (more than 366 days ahead), both with a minute of slack; `409 bookmarks_full` at the 501st |
| `PATCH /api/me/bookmarks/{message_id}` | `{remind_at: ts \| null}`; `null`: done, the bookmark stays | `200 Mark` | `404` not saved; `422` as above |
| `DELETE /api/me/bookmarks/{message_id}` | — | `204`, also if it is not saved | 401 |

`Saved`: `{"message": Message, "server_id", "server_name", "channel_name", "channel_starter_key", "channel_kind": "text" | "voice" | "dm", "peer": Author | null}`; a DM has no server and channel name, and `peer` is its other person. The server keeps no copy of the message. Each read checks what the account may read now, by the rules of `GET …/messages`; `saved` is `null` for a message that was deleted or that the account no longer sees. Nothing is sent when that happens, so a client reads the list again when it opens it and keeps none.

A worker looks every two seconds for reminders whose time has come. It marks one as due before it sends anything, so a reminder goes out at most once, also after a restart. If the account still reads the message, the frame `bm` carries a notice (protocol-gateway §3) and a push goes out. Otherwise the bookmark only becomes due.

The push respects Do Not Disturb, a page in front and a device's switch for pushes. The mute of the conversation and the kinds of §8 do not hold it back, since the account asked for it. Title "Reminder: message from {name}", text the excerpt; with `hide_content` the title is "Reminder of a saved message" and the text empty. Its tag is the notice's `id`, its path the conversation's with `?m={message}`.

Every change, one by the worker included, sends `{"op":"bm"}` to the account's sockets.

### 6.3d What a conversation shared (v0.24, GEL-148, `attachments/shared.rs`, `messages/links.rs`)

| Request | Answer | Errors |
|---|---|---|
| `GET /api/channels/{id}/attachments?kind=media\|files&before=` | `200 {files: (Attachment & {message_id, channel_id, author, created_at})[], before?: string}` | as `GET …/messages`: the list follows the access to the channel; `422` with `kind: invalid` or `before: invalid` |
| `GET /api/channels/{id}/links?before=` | `200 {links: {url, title?, spoiler?, message_id, author, created_at}[], before?: string}` | the same |

Both list the newest message first, in a server channel as in a DM; `created_at` is the message's. `media` is the pictures (JPEG, PNG, WebP, GIF) and videos, `files` every other attachment. A message's link counts as the search's `has=link` counts it (§6.4), also in code and in `<…>`; a message lists an address once, with the title its preview has and `spoiler: true` when it stands only inside `||…||`.

`before` asks for the next page, as the previous answer gave it; without one in the answer, the list ends there. A page holds about 30 entries: it never splits a message, so it can hold more, and a page of links can hold fewer or none and still name a `before`. Attachments of messages only their sender sees (GEL-21), and of messages from before a member without `read_history` joined, are left out as in the history. Messages of blocked people are in the lists; the clients fold them.

### 6.4 Search and context (`messages/search.rs`, `messages/workflows.rs`; web `messages/search.ts`)

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/channels/{id}/messages/search?q=&author=&mentions=&has=&since=&until=&sort=&limit=&before=&after=` | All optional, but `q` or one filter is needed; see below. Web sends `limit=25`. The next page is `before={oldest.created_at}\|{oldest.id}` while `has_more`, with `sort=oldest` `after={newest.created_at}\|{newest.id}` | `200 SearchPage` | `422 q: required\|too_long\|invalid`, `author`, `mentions`, `has`, `since`, `until`, `sort`, `limit`, `before`, `after`: `invalid`, all in the JSON envelope (1.5). `q: required` means neither words nor a filter; `q: invalid` is a control character |
| `GET /api/servers/{id}/messages/search?…` | as above; v0.24 (GEL-137) | `200 SearchPage` of hits in every channel of the server the caller sees, the chats of voice channels included. Each message's `channel_id` says where it is; the cursor goes across channels | as above; `404` not a member |
| `GET /api/dms/messages/search?…` | as above; v0.24 (GEL-137) | `200 SearchPage` of hits in the DMs of `GET /api/dms`: a request someone sent the caller is not among them until it is accepted | as above |
| `GET /api/channels/{id}/messages/{message_id}/context` | — | `200 {target_id: uuid, messages: Message[] (≤ 30 older + target + ≤ 30 newer, oldest → newest), before: "ts\|uuid", after: "ts\|uuid"}` — use `before`/`after` as cursors for further history | `404` message not in channel |

Search parameters and answer (v0.24, GEL-141):

- `q`: trimmed, ≤ 200 characters, in PostgreSQL's web search syntax (`"…"`, `or`, `-word`). A word finds its German and English forms ("spiel" finds "Spiele"). The last word also finds words it begins, unless it is quoted or excluded. Words in quotes are found only as written, any case.
- `author`, `mentions`: an account's id. `mentions` is a mention of the person, not of a role or of everyone.
- `has`: comma list of `file` (any attachment), `image`, `video`, `link` (an http or https address in the text). A message must have all of them.
- `since` (inclusive), `until` (exclusive): timestamps. The client turns the reader's days into them.
- `sort`: `newest` (default) or `oldest`.

v0.32 (GEL-272): the search of a server also covers its posts, and the first route takes a forum's id for all its posts. The first page of a search by words then has `posts: PostCard[]` (§6.6), at most 25 whose title has the words, unless `mentions` or `has` is set. `places: {<post id>: {forum_id, title}}` names the post of every hit that is in one. Both are missing when empty.

`SearchPage`: a `MessagePage` (always oldest → newest within the page) with `total?: int` and `matched: string[]`. `total` counts the hits, on the first page only; 1001 means more than 1000. `matched` holds the words of the page's messages that the query found, in lower case, for marking them.

### 6.5 Polls (v0.23, GEL-90; `messages/polls.rs`)

A poll is a message. It is sent with `POST /api/channels/{id}/messages` and `{poll: {question, answers: string[], multiple?: bool, duration_hours: 1|24|72|168}, reply_to?, nonce?}`; `content`, files or a GIF beside it → `422 poll: exclusive`. The server folds whitespace in question and answers to single spaces. `422`: `question` `required`/`too_long` (300)/`invalid`, `answers` `count` (2..=10)/`required`/`too_long` (55 each)/`invalid`, `duration_hours: invalid`, `poll: request_text_only` in a message request. Sending takes the rights of a text. A poll cannot be edited (`422 poll: not_editable`), nor can a system line (`422 system: not_editable`).

`Poll`: `{answers: {text: string, votes: int}[], multiple: bool, voters: int, ends_at: ts, ended_at: nullable ts, mine?: int[]}`. `voters` counts people, so an answer's share is `votes / voters`. `mine`: the answers the reader voted for, by index, ascending; every REST answer has it.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `PUT /api/messages/{id}/poll/votes/{idx}` | — | `200 Message`. With a single choice it replaces the vote before; repeated, it changes nothing | rights of adding a reaction; `404` no poll or no such answer; `422 poll: ended` |
| `DELETE /api/messages/{id}/poll/votes/{idx}` | — | `200 Message` | `404`, `422 poll: ended`; needs no permission |
| `GET /api/messages/{id}/poll/votes/{idx}` | — | `200 {voters: Author[]}`, first vote first; whoever reads the message may ask | `404` |
| `POST /api/messages/{id}/poll/end` | — | `200 Message`; one that has ended stays as it is | author, or `manage_messages` on a server; in a DM `403 You can only end your own polls.` |

- Votes end at `ends_at`, whether `ended_at` is set yet or not: a worker sets it within seconds. A client shows a poll as ended from `ends_at` on.
- With the end the server writes a line: a message by the poll's author with `reply` to the poll and `system: {kind: "poll_ended", params: {question: string, winners: string[]}}`. Several winners are a tie; none means nobody voted. It counts as unread, mentions nobody and is not pushed. Clients announce it nowhere.
- When someone joins a server (v0.30, GEL-138) by an invite, the directory or an accepted request, the server writes a line into its `system_channel_id`: a message by the person who joined with `system: {kind: "member_joined", params: {}}`. Clients take the name from `author`; `content` is the name at that moment. None is written when the person has one in any channel of the server from the last 24 hours, or when the server got 10 in the last minute. It counts as unread, mentions nobody and is not pushed, nobody can edit it, and it is deleted with the account, also when the account's messages stay.
- When a call in a DM or group ends (v0.32, GEL-322), the server writes a line: a message by the person who started it with `system: {kind: "call", params: {by: {id, name}, seconds: int|null, missed: string[]}}`. `seconds: null`: nobody took it. `missed`: whom it rang in vain. It counts as unread for those in `missed` only, mentions nobody, is not pushed, and clients announce it nowhere. A call that rang nobody leaves none.
- Deleting the message deletes the poll and its votes; the line stays. Under a block in a DM (#619) votes and lines of the one blocked are theirs alone, as their reactions and messages are.

---

### 6.6 Forums and their posts (v0.32, GEL-272, `backend/api/src/forums/`)

A forum is a channel of kind `forum`: it holds posts instead of messages, and its `topic` is the guideline people read before they post. A post is a channel of kind `post` with the forum as `parent_id`: its messages, files, reactions, pins and read position go through the routes of every channel, with the post's id. It is never in a server's `channels`. Who sees it and who writes in it is the forum's setting. Sending a message to the forum itself is `403`.

A media channel (GEL-276) is a forum of kind `media`: the same routes, frames, tags, sorting and rights, and it counts as a forum wherever this file names one. Its posts begin with at least one file, may go without a title (`title: ""`), and are shown as a grid.

A client says that it knows forums with `X-Gelabber-Knows: forums`. Without it every route of `/api/channels/{id}` and the routes below are `404` for a forum or post, and the server detail, unread rows, searches, mentions, flags, saved and scheduled messages and templates leave them out (remove in v0.33).

A server detail has `forums: true`; a client offers to create a forum only where it is there, as a v0.31 server has none (remove in v0.33).

`ForumTag`: `{id, name, emoji: string | null}`; `Channel.tags` has them oldest first and is missing without any, `Channel.require_tag` is missing unless a new post needs one. `PATCH /api/channels/{id}` takes `require_tag`.

`PostCard`: `{id, server_id, forum_id, title, author: Author, created_at, last_activity_at, first_message_id: uuid | null, excerpt: string | null, files: int, tag_ids: uuid[], reply_count: int, pinned, closed, following: bool, unread_count: int, media?: Attachment[]}`. `media` has every file of the first message, in a media channel only, and is missing without any. `last_activity_at` is the time of the newest message. `first_message_id` and `excerpt` (one line, at most 280 characters) are `null` once the first message is deleted, and for a reader without `read_history` who joined later. `reply_count` 1000 means 1000 or more. `unread_count` is 0 unless the reader follows the post.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/channels/{id}/posts` | `sort=activity` (default) or `newest`, `tags` (comma list of ids: posts with any of them), `limit` 1–100, `before` = `next` of the page before | `200 {pinned: PostCard[], posts: PostCard[], next?}`; `pinned` on the first page only, and those posts are not in `posts`. In a media channel only the posts whose first message still has a file; the others stay and are found by link and search | `422 before`, `tags`, `limit`: `invalid` |
| `POST /api/channels/{id}/posts` | `{title, tag_ids?, content?, attachment_ids?, attachment_descriptions?, attachment_spoilers?, nonce?}`; files are uploaded to the forum first | `201 PostCard` with `dropped_mentions?`; `200` for a `nonce` the caller used already | `403` without the right to write; `422 title: required\|too_long\|invalid` (100 characters), `content: required` without text or file, `attachment_ids: required` without a file in a media channel, where `title` may be missing or blank, `tag_ids: required\|invalid`; `429` (`message`) |
| `GET /api/posts/{id}` | — | `200 PostCard` | `404` |
| `PATCH /api/posts/{id}` | `{title?, tag_ids?, pinned?, closed?}` | `200 PostCard` | `403`: `title` is its author's, `tag_ids` its author's or `manage_messages`, `pinned` `pin_messages`, `closed` `manage_messages`; `409 pins_full` over 50 pinned posts; a blank `title` only in a media channel |
| `DELETE /api/posts/{id}` | — | `204`, the post with every reply | `manage_messages`. Audit `channel.post_delete`. An author deletes their first message like any other; the post stays. A ban that deletes messages also deletes the posts the person opened in that time and nobody else wrote in |
| `PUT`, `DELETE /api/posts/{id}/follow` | — | `204` | `404` |
| `PUT /api/forums/{id}/read` | — | `200 ReadState[]` (only rows that moved) of the followed posts | `read_bulk` limit |
| `POST /api/channels/{id}/tags` | `{name, emoji?}` | `201 ForumTag` | `manage_channels`; `409 forum_tags_full` over 20; `422 name: required\|too_long\|taken\|invalid` |
| `PATCH`, `DELETE /api/forum-tags/{id}` | `{name?, emoji?}`; a blank `emoji` removes it | `200 ForumTag`, `204` | as `POST` |

- **Closed:** nobody writes in a closed post, `409 post_closed`. Edits, reactions and deletions still work.
- **Following:** the author and everyone who replies follow a post; `DELETE …/follow` stops that for good, also for later replies. A reply notifies its followers like a reply to their own message. `GET /api/messages/unread` has a row for each followed post with a message in the last 30 days, at most 200 (the most recently active), where `mention_count` counts every unread reply (not the line under an ended poll), and one for each forum that only carries its notification level. The level of a post is its forum's; a post has none of its own (`404`).
- **Names:** where another answer names a channel (saved and scheduled messages, the inbox of mentions, a forward's origin), a post has its title (`""` for an untitled one) as `channel_name` and `forum_name` beside it. Saved messages and the inbox also carry `forum_id`: the forum's content warning holds for its posts, and its row in `GET /api/messages/unread` has `content_hidden` for them.

## 7. Read state and unread counts (`messages/workflows.rs:42-436`; web `messages/readState.ts:20-60`)

`ReadState`:

| Key | Type |
|---|---|
| `channel_id` | uuid (text channel, DM or voice channel) |
| `server_id` | nullable uuid (null for DMs) |
| `read_message_id` | nullable uuid |
| `read_at` | nullable ts |
| `read_order` | nullable int (created_order of the read message) |
| `membership_at` | ts (join time the position belongs to) |
| `latest_order` | nullable int (newest message's created_order) |
| `unread_count` | int, capped at 100 (`LIMIT 100`, `messages/workflows.rs:97-101`; count of others' messages after the read position, since joining) — the UI should render ≥ 100 as a capped badge |
| `mention_count` | int; unread messages that mention the user (`<@id>`, `@here` if they were online then, `@everyone`), counted among the newest 1000 unread mentioning messages (`messages/workflows.rs:55-59, 107-113`); under `suppress_everyone` only those that name the user personally |
| `level` | `"all"` \| `"mentions"` \| `"none"` — effective notification level (channel → category (v0.31, GEL-171) → server → the server's default, `all` for a DM) |
| `muted` | bool — channel or its server muted now, or its category (v0.31, GEL-171) while the channel has no level of its own |
| `muted_until` | nullable ts — null while muted indefinitely or not muted |
| `forum_id`, `title`, `following` | v0.32 (GEL-272), only for a post; see §6.6 |
| `suppress_everyone` | bool — the server's setting ignores `@everyone` and `@here` (v0.21, GEL-207); false for a DM or without a server setting |
| `content_hidden` | bool (v0.32, GEL-264, §4.3a): the caller has not confirmed the content notice of the channel or its server, so previews and notices leave out who wrote and what. A v0.31 server omits it, which reads as `false` |

| Method & path | Web fn | Request | Success | Notes |
|---|---|---|---|---|
| `GET /api/messages/unread` | `listReadState` | — | `200 ReadState[]` for every text channel of every server + every DM, and for every voice channel (its chat, v0.16, GEL-211) | From v0.17 every client gets the voice channel rows |
| `PUT /api/channels/{id}/read` | `markChannelRead` / `markRead` | `{}` (to newest since joining) or `{message_id}`; JSON body required | `200 ReadState` | position only moves forward; `404` message not in channel |
| `PUT /api/servers/{id}/read` | `markServerRead` | no body | `200 ReadState[]` (only rows that moved) | `read_bulk` limit |
| `PUT /api/categories/{id}/read` | `markCategoryRead` | no body | `200 ReadState[]` (only rows that moved), of the category's channels the user sees; one `rd` frame | v0.31, GEL-171; `404` a category the user does not see; `read_bulk` limit |
| `PUT /api/messages/read-all` | `markAllRead` | `{scope: "all" \| "dms"}` (default `all`) | `200 ReadState[]` (moved rows) | `read_bulk` limit |

Moves are pushed to the account's other sockets as a `read` user frame (gateway spec).

---

## 8. Notification settings and privacy

### 8.1 Settings (`notifications/settings.rs`; web `messages/notificationSettings.ts:25-56`)

`Setting`: `{scope: "server" | "category" | "channel", id: uuid, level: "all"|"mentions"|"none"|null, muted: bool, muted_until: nullable ts, voice: bool, suppress_everyone: bool}`. Only explicit settings are listed (ordered by scope, id); an absent row means inherit (`level: null`, not muted, `voice: false`). The effective level is the channel's, else its category's (v0.31, GEL-171), else the server's, else the server's `default_notify_level` (v0.21, GEL-203; before, push used "mentions" in a server of more than 50 members), else (a DM) `"all"`; push, the unread rows' `level` and so badges and notices all follow it. A server's `"all"` is stored like any level: before v0.21 both clients sent it as `null`. `voice` (v0.12, #616, migration 0044) is a server's only: a Web Push when someone joins a voice channel nobody was in. It is missing from servers older than v0.12; read it as `false`.

`suppress_everyone` (v0.21, GEL-207, migration 0084) is a server's only, `false` on a channel row. While set, a message of that server counts as a mention of the user (unread `mention_count`, push, the clients' notices) only when it names them personally: the user is among its `mentions` and its text holds `<@user-id>` (a plain case-insensitive substring check) or it mentions a role the user holds (`mention_roles`) or it answers a message of the user (`reply_to`, GEL-228). A message that reached them only through `@everyone` or `@here` is then an ordinary message: at `"all"` it notifies as one, at `"mentions"` not at all. A row that holds only this switch is kept.

| Method & path | Request | Success | Errors |
|---|---|---|---|
| `GET /api/notification-settings` | — | `200 Setting[]`, servers and channels | 401 |
| `GET /api/category-notification-settings` (v0.31, GEL-171) | — | `200 Setting[]`, categories | 401 |
| `PUT /api/categories/{id}/notification-settings` (v0.31, GEL-171) | same as for a channel | `200 Setting` | `404` a category the user does not see; `422` as for a channel |
| `PUT /api/servers/{id}/notification-settings` | `{level: Level\|null, muted: bool, mute_minutes?: 1..=527040, voice?: bool, suppress_everyone?: bool}`; an absent `voice` or `suppress_everyone` keeps the stored value | `200 Setting` | `404` non-member; `422 mute_minutes: invalid` (given while `muted` false, or out of range) |
| `PUT /api/channels/{id}/notification-settings` | same without `voice` and `suppress_everyone`; `{id}` = text channel, DM, or a voice channel for its chat (v0.16, GEL-211) | `200 Setting` | `404` foreign (before v0.16 also a voice channel); `422 voice: invalid` for `voice: true`, `422 suppress_everyone: invalid` for `suppress_everyone: true` |

`level: null` + `muted: false` deletes the row (inherit), unless `voice` is on. An absent `voice` leaves the stored value as it is, so a client that does not know it never turns it off. `muted_until` = server `now() + mute_minutes`; absent `mute_minutes` with `muted: true` = until turned back on. Other sockets receive an `ns` frame and refetch.

A category (v0.31, GEL-171, migration 0143) has a level and a mute only. Its mute silences the channels in it that have no level of their own; a channel's own mute and its server's hold beside it. `GET /api/notification-settings` never lists a category, because a v0.30 desktop app reads no other scope: `GET /api/category-notification-settings` does, and a client takes `404` there as a server without category settings and category reads (remove in v0.32).

### 8.2 Privacy (`notifications/privacy.rs`; web `messages/notificationPrivacy.ts:21-33`)

| Method & path | Request | Success |
|---|---|---|
| `GET /api/notification-privacy` | — | `200 {"hide_content": bool, "reactions": "off"\|"dms"\|"all", "live_notices": bool}` (`reactions` GEL-231, `live_notices` GEL-235) |
| `PUT /api/notification-privacy` | `{"hide_content"?: bool, "reactions"?: "off"\|"dms"\|"all", "live_notices"?: bool}`; a switch left out stays as it is | `200` as `GET` |

---

## 9. Attachments (`backend/api/src/attachments/mod.rs`, `validate.rs`; web `messages/api.ts:58-120`)

Limits (`attachments/validate.rs`; web `messages/rules.ts`): file ≤ the server's limit, 25 MiB (26 214 400 B) unless the operator sets `API_ATTACHMENT_MAX_MB` (1 to 1024 MiB, v0.20, GEL-614); ≤ 10 files per message; per message ≤ 100 MiB or the file limit, whichever is larger. `GET /api/me/upload-quota` names both in bytes: `{used, limit, resets_at, file_max, message_max}`. Clients check a file against these before the presign and name the limit in the text (§1.5). A presign over the file limit answers `422 size: too_long`; filename ≤ 255 chars after stripping any path (`/`, `\`), no control chars, and characters that turn the reading direction (U+202A to U+202E, U+2066 to U+2069) removed. A file of any type is accepted (v0.23, GEL-305; before, other types than these answered `422 content_type: invalid`). Types kept as declared, and checked against the bytes when the message is sent: `image/jpeg, image/png, image/gif, image/webp, image/heic, image/heif, image/avif, application/pdf, text/plain, text/markdown, text/csv, application/json, application/zip, application/gzip, application/x-tar, application/x-7z-compressed, audio/mpeg, audio/wav, audio/ogg, audio/flac, audio/mp4, audio/aac, audio/webm, video/mp4, video/webm, video/quicktime` (aliases canonicalised: `image/jpg`, `image/pjpeg` → jpeg; `audio/mp3`, `audio/x-mpeg` → mpeg; `audio/x-wav`, `audio/wave`, `audio/vnd.wave` → wav; `audio/x-flac` → flac; `audio/x-m4a`, `audio/m4a` → mp4; `audio/x-aac` → aac; `application/x-zip-compressed`, `application/x-zip` → zip; `application/x-gzip`, `application/x-tgz` → gzip; `text/x-markdown` → markdown; parameters after `;` dropped, lower-cased). `image/avif` is known since v0.32 (GEL-346); older servers store it like any other type. Every other type, HTML, SVG and XML among them, is stored as `application/octet-stream`, without a check of the bytes: a client shows it as a download with name and size, never as a picture, a player or a text preview. `headers` and `attachment` of the presign carry the stored type, not the declared one. Inline types (shown in the page): `image/*` of the four above, `video/*`, `audio/*`. Text preview in the chat for files ≤ 100 KiB (`rules.ts:14`).

### 9.1 Flow (web `messages/queries.ts` send path, files uploaded one after another)

1. `POST /api/channels/{id}/attachments` with `{filename, content_type, size, voice?}` (`presignAttachment`, `api.ts:58-62`; `voice` §9.1b).
   Response `201`:
   ```json
   {"id":"uuid","upload_url":"https://minio…/att/uuid?X-Amz-…","headers":{"Content-Type":"image/png","Content-Length":"12345"},"expires_in":600,"attachment":{"id":"uuid","filename":"a.png","content_type":"image/png","size":12345}}
   ```
   - `ATTACHMENT_DELIVERY=redirect` (default): `upload_url` is a presigned MinIO URL on another origin, valid 600 s (`storage.rs:23`), `headers` = `Content-Type`, `Content-Length`.
   - `ATTACHMENT_DELIVERY=proxy`: `upload_url = "/api/attachments/{id}/upload"` (relative, same origin) and `headers` additionally contains `X-CSRF-Token` copied from the presign request (`attachments/mod.rs:157-173`).
   Errors: `send_files`; `422 filename: required|too_long|invalid`, `content_type: required`, `size: required (≤0)|too_long (over the file limit)`; `429` up bucket / `quota_exceeded` (bytes are reserved now).
   The pending upload expires after 1 h (`PENDING_TTL`), unless a scheduled message holds it (§6.3a).
2. `PUT {upload_url}` with the raw file bytes and **every** header from `headers` (the browser skips `Content-Length` because fetch sets it from the body; a native client must send the exact length) (`putPresigned`, `api.ts:71-109`). No cookies to MinIO. In proxy mode the request carries the session cookie and the listed `X-CSRF-Token`. Success = any 2xx (proxy answers `204`). Proxy errors: `404` (not your pending upload, older than 600 s, or proxy mode off), `422 content_type: invalid` (header ≠ stored type), `422 size: invalid` (Content-Length or body length ≠ declared). Web error copy (`messages/api.ts:93-108`): timeout (120 s) `Der Upload hat zu lange gedauert und wurde abgebrochen.`, abort `Der Upload wurde abgebrochen.`, any other fetch failure → `ApiError("network")` = `Keine Verbindung zum Server.`, non-2xx `Der Upload ist fehlgeschlagen.` (the response body is not read).
3. `POST /api/channels/{id}/messages` with `attachment_ids` in the order they should appear. The server HEADs each object and checks size and magic bytes (`mismatch`).
   For pictures (`image/jpeg|png|gif|webp`) the server then reads the whole file once (`attachments/media.rs`, `prepare`): it removes privacy metadata from the original in place, without re-encoding (`attachments/metadata.rs`: GPS/EXIF except the orientation, XMP, IPTC, comments, MPF and data after the JPEG's end such as motion-photo video; PNG and WebP keep only the chunks that draw the picture, so text chunks, XMP, `tIME` and C2PA go; GIF XMP extensions; ICC profiles stay), so the bound attachment's `size` can be smaller than the upload's. HEIC/HEIF and AVIF (`image/heic|heif|avif`, stored as plain files, never decoded) keep their size: the `Exif` item is overwritten in place with an empty Exif block, XMP items with zeros.

### 9.1a Picture fields (#574)

The `Attachment` JSON of a picture carries, when known:

| Field | Meaning |
|---|---|
| `width`, `height` | size as shown (EXIF orientation applied), set at binding from the header; reserve the box before any byte loads |
| `placeholder`, `placeholder_version` | version 1: average colour `#rrggbb`, shown while the picture loads; ignore versions you don't know |
| `animated` | `true` when the file has more than one frame (GIF, APNG, animated WebP); omitted when false |
| `thumbnail` | `true` once `?size=400` / `?size=800` answer with a thumbnail; omitted when false |
| `description` | alt text (#575), 1–1000 chars, trimmed, `\n` line breaks; omitted when none. Set by the uploader on send or edit; pictures (`image/jpeg\|png\|gif\|webp`) only; in the data export |

All of them are omitted when unknown: pictures from before #574 get them from the backfill, a picture that does not decode never gets `thumbnail`/`placeholder`. The media worker makes them a few seconds after the message is sent and then sends the message again as an `e` event (new `revision`, `edited_at` unchanged), so a client that showed it with `thumbnail` missing switches to the thumbnail. The backfill of pictures older than an hour sends no events.

### 9.1b Voice messages (v0.23, GEL-309)

A voice message is an audio attachment presigned with `"voice": {"duration_ms": int, "waveform": base64}` beside the usual fields (`attachments/voice.rs`). `duration_ms` is 1 to 600 000 (ten minutes), `waveform` 64 to 128 bytes, each the loudness (0 to 255) of an equal part of the recording. `content_type` is `audio/ogg` or `audio/webm` (Opus), or `audio/mp4` (Safari's AAC). Errors: `422 duration_ms: required|too_long`, `waveform: invalid`, `content_type: invalid`.

Both values are the sender's claims: the server checks their bounds and passes them on as the same `voice` object on the `Attachment`, in history, events and the shared files; it is omitted on every other file. Upload limits and quota count the file's bytes.

A voice message stands alone: `content` is empty and `attachment_ids` names only it (`422 attachment_ids: exclusive`), also on an edit. A reply is fine. It needs `send_files`, and a message request takes none. Push bodies and the excerpts of reactions say "Sprachnachricht (0:42)" or "Voice message (0:42)": whole seconds, rounded, at least one. A reply's quote carries the length as `voice_ms`, and the client writes the words.

### 9.2 Download

`GET /api/attachments/{id}` and `GET /api/attachments/{id}?download=1` (`attachments/mod.rs:241-321`; web `attachmentUrl`, `attachmentDownloadUrl`, `api.ts:111-120`).

- Auth: session cookie; pending uploads only for the uploader; bound ones for any member of the channel/DM; else `404`.
- `download=1` or a non-inline type → `Content-Disposition: attachment; filename…`; inline types → `inline`.
- `size=400|800` (pictures, #574): the thumbnail with that long edge, upright, no metadata but the ICC profile; JPEG (quality 80), or lossless WebP for transparent pictures (`Content-Type` says which). Same auth and caching as the original. Until the thumbnail exists (or when the picture has none) the original is served with `Cache-Control: private, no-store`, so the thumbnail URL is never cached with the original's bytes. Any other `size` → `422 size: invalid`. Thumbnails are deleted with their attachment.
- Redirect mode: `307 Temporary Redirect` to a presigned MinIO GET URL (signed per 30-min window, valid 60 min), `Vary: Cookie`, `Cache-Control: private, max-age=<seconds left in window>` (inline) or `private, no-store` (download). Follow the redirect **without** cookies/Authorization.
- Proxy mode: `200`/`206` stream with `Content-Type` (text types served as `text/plain`), `Cache-Control: private, max-age=3600` or `private, no-store`, `Vary: Cookie`, `X-Content-Type-Options: nosniff`, `Content-Security-Policy: sandbox`, `Accept-Ranges: bytes`, `Content-Length`, `Content-Range` for ranges; `416` with `Content-Range: bytes */<size>`.
- The web reads text attachments with a plain `fetch(attachmentUrl(id))` and decodes the bytes (`components/Attachments.tsx:272-300`).
- Note: `attachmentUrl`, `attachmentDownloadUrl` (`messages/api.ts:111-120`) and `gifMediaUrl` (`gifs/api.ts:34-36`) hard-code the `/api` prefix rather than `API_BASE`; image `src` values the server returns (`avatar_url`, `banner_url`, `icon_url`, preview `image.url`) are also origin-relative `/api/…` paths. A native client resolves all of them against the instance origin.

---

## 10. Link preview images (`previews/mod.rs:155-158, 704-745`)

`GET /api/previews/{id}/{file}`: any signed-in user; `200` image (PNG/JPEG/WebP/GIF sniffed; a direct link's GIF is stored whole), `Cache-Control: private, max-age=31536000, immutable`, `nosniff`; `404` when the preview is gone. Previews are created asynchronously after send/edit (rate 10 messages/min per user, 60 per server) and arrive as a message edit event; there is no REST route to request one. Links to the instance's own host get none.

---

## 11. Media ticket (REST part only) (`backend/api/src/media.rs:33-90`; web `voice/media.ts:195-199`)

`POST /api/channels/{id}/media-ticket`, no body → `200 {ticket: string (12 chars of the invite alphabet), expires_in: int seconds (default 30, capped by session expiry), media_path: "/media/ws", ice_servers: [{urls: string[], username?: string, credential?: string}]}`.

v0.32 (GEL-322): `{id}` may be a DM or group. Every member gets a ticket that lets them speak, use the camera and go live. Refused: `404` no member, `403 forbidden` a message request, `403 blocked`, `403 call_unavailable`, `409 peer_deleted`.
Errors, in check order (`media.rs:45-67`): `404` unknown/DM/non-member channel; `401` session gone; `403 forbidden` (`message: "You need the join_voice permission."`) — checked **before** the channel kind, so a text channel without `join_voice` also answers 403; v0.20: `403 timed_out` with `until` instead while the caller has a timeout in the server, `403 waiting_period` with `until` while they wait as a new member (§4.3); v0.30: `403 rules_not_accepted` between the two while they have not accepted the server's rules, but not for the channel they sit in (§4.3); v0.20: `403 forbidden` ("A moderator took you out of this voice channel.") for a channel a moderator disconnected or moved the caller out of, until a gateway `j` for it (protocol-gateway §5.2.1); v0.25: `403 forbidden` with `reason: "channel_full"` for a channel at its `user_limit`, unless the caller is in it or may pass the limit (protocol-gateway §5.2); `400 bad_request` for a text channel; v0.10: `403 server_blocked` for a channel of a blocked server (§4.5). The 400 body's `message` is the generic `Request body could not be read.` — the "Media tickets are for voice channels." text is only logged (`BadRequest(detail)` never reaches the wire, `error.rs:133, 184`). `ice_servers[].username`/`credential` are omitted (not `null`) when absent (`shared/src/ice.rs:16-22`); `expires_in` default from `MEDIA_TICKET_TTL_SECS` = 30 (`config.rs:89`). The ticket is the only credential the media socket uses (web builds `ws(s)://<host>/media/ws`, `voice/media.ts:191-194`). v0.19 (GEL-84): the ticket carries `speak` and `camera` as minted; the media server refuses a microphone producer without `speak` and a camera producer without `camera` (`forbidden`). A grant after the ticket needs a new one: the desktop app builds a new seat when `speak` or `camera` comes back during a call. Losing either cuts the seat as losing `join_voice` does, and the client's next seat goes without that source. v0.19 (GEL-92): the ticket's `a` (speak) also needs the room's "who speaks" list (`send_limited`/`send_role_ids`, §4.1), and a change of that list that takes speaking away from a member with `speak` cuts their seat the same way. v0.25 (GEL-198): in the server's AFK channel `speak` is false for everybody, and `channel_full` is not answered there.

---

## 12. GIFs (`backend/api/src/gifs/mod.rs`; web `web/src/gifs/api.ts`)

`Gif`: `{provider: "klipy", slug: string, title: string (may be ""), width: int>0, height: int>0, url: string (Klipy animated WebP/GIF), still: nullable string (first-frame JPEG)}`.
`GifPage`: `{gifs: Gif[] (24 per page), next_page: int | null}`.

| Method & path | Web fn | Request | Success | Errors |
|---|---|---|---|---|
| `GET /api/gifs` | `gifStatus` (15) | — | `200 {"enabled": bool, "provider": "klipy" \| null}` | 401 |
| `GET /api/gifs/trending?page=` | `gifPage` with empty query (18-32) | `page` 1..=50 (web omits for page 1) | `200 GifPage` | `404` GIFs disabled; `422 page: invalid`; `429` gif bucket; `502 upstream_unavailable`; `503 upstream_quota` + `retry_after` |
| `GET /api/gifs/search?q=&page=` | `gifPage` with query | `q` trimmed 1..=100 chars, no control chars | `200 GifPage` | as trending + `422 q: required\|too_long\|invalid` |
| `GET /api/gifs/media?url=<klipy url>` | `gifMediaUrl` (34-36), used for every GIF `<img>` (picker and messages) | `url` must be on the configured Klipy media hosts | image stream (`image/webp|gif|jpeg`, ≤ 16 MiB), `Cache-Control: private, max-age=3600`, honours `If-None-Match`/`If-Modified-Since` | `404` disallowed URL or disabled; `429` gif_media bucket; `502` |
| `GET /api/gifs/favourites` (v0.23) | `gifFavourites` | — | `200 {"gifs": Gif[] (newest first), "max": 100}`; asks Klipy nothing | 401; `404` GIFs disabled |
| `PUT /api/gifs/favourites/{slug}` (v0.23) | `keepGif` | no body; `slug` as a search, a message or the list has it | `200 Gif` as kept, with Klipy's lasting slug; one kept already answers the same and asks Klipy nothing | `404` GIFs disabled or a slug Klipy does not know; `409 gif_favourites_full`; `429` gif bucket; `502`/`503` as trending |
| `DELETE /api/gifs/favourites/{slug}` (v0.23) | `dropGif` | `slug` from the list | `204`, also when it is not kept | `404` GIFs disabled |

Send a GIF via `POST …/messages` with `{content, gif: {slug, query}}` (§6.3). Locale for Klipy comes from the request's `Accept-Language` first tag (region if present, e.g. `de-AT` → `at`, else language) — a native client should send `Accept-Language: de-DE` (or the OS locale) to match the web.

GIF box in messages: at most 320×240, never upscaled (`gifBox`, `gifs/api.ts:40-50`); alt text `GIF: ${title}` or `GIF`. Picker status copy (`gifFeedStatus`, `gifs/api.ts:63-91`), first match wins: `GIFs werden geladen …` (pending); `rate_limited` with `retry_after` → `Zu viele GIF-Anfragen. Bitte in ${retry_after} s noch einmal versuchen.`, without → `Zu viele Anfragen. Bitte kurz warten und noch einmal versuchen.`; `upstream_quota` without `retry_after` → `Dieser Server hat sein GIF-Kontingent gerade aufgebraucht. Bitte später noch einmal versuchen.`; `upstream_unavailable` → `Der GIF-Dienst antwortet gerade nicht. Bitte gleich noch einmal versuchen.`; with `retry_after`: `Dieser Server hat sein GIF-Kontingent gerade aufgebraucht. Bitte in ${n s | n Min.} noch einmal versuchen.` (`< 60` → `${s} s`, else `${ceil(s/60)} Min.`); `GIFs konnten nicht geladen werden.`; `Weitere GIFs konnten nicht geladen werden.`; `Keine GIFs gefunden.`; `${count} GIFs zu „${query}“`; `${count} angesagte GIFs`.

---

## 13. Web Push (browser only) (`push/mod.rs:144-249`; web `pwa/push.ts:30-66`)

| Method & path | Request | Success |
|---|---|---|
| `GET /api/push/key` | — | `200 {"key": string \| null}` (VAPID public key, base64url) |
| `POST /api/push/subscriptions` | `{endpoint: string ≤ 1024 on an allowed push host, keys: {p256dh, auth}}` | `204` (max 20 per user, bound to the session) — `404` push disabled, `422 endpoint|keys: invalid` |
| `DELETE /api/push/subscriptions` | `{endpoint}` | `204` |

A native desktop client has no browser push endpoint; it relies on `/ws` while running. Not needed for parity. What is pushed, and to whom, is in `deploy/README.md` ("Push notifications") and `backend/api/src/push/`: direct messages, server messages by notification level, Lives, a call that begins for members with `voice` on the server's setting (§8.1, the one push setting a native client shows), new requests to join for whoever answers them (v0.30), and a notice before the session behind a subscription ends.

---

## 14. Startup request set of the web client (for parity)

After `authenticated` the shell (`components/AppShell.tsx:28-57`, `pages/WorkspaceLayout.tsx:61-264`) issues, in parallel: `GET /api/servers`, `GET /api/dms`, `GET /api/messages/unread`, `GET /api/notification-settings`, `GET /api/notification-privacy` (via the toast/live-notice bridges, `messages/useMessageToasts.ts`, `voice/useLiveNotices.ts`), `GET /api/me/themes/v2`, the `/ws` upgrade. `GET /api/push/key` + `POST /api/push/subscriptions` only run when the browser's `Notification.permission === "granted"` and a service worker is active (`pwa/push.ts:34-44`); a native client skips both. Opening a server: `GET /api/servers/{id}`. Opening a channel/DM: `GET …/messages?limit=50` then `PUT …/read`. GIF picker open: `GET /api/gifs`, then trending. Login page: `GET /api/auth/mail`.

---

## 15. Native client (Rust, reqwest) — cookie mode against the unchanged backend

Everything below works with today's backend; no bearer auth exists yet (planned as B1 in `docs/v0.9-plan.md:324`).

### 15.1 Required

| # | Requirement | Why / source |
|---|---|---|
| 1 | Configure an instance origin, e.g. `https://gelabber.example`; all REST under `{origin}/api`, gateway `{ws(s)}://{host}/ws`, media `{ws(s)}://{host}{media_path}` | web uses same-origin relative paths |
| 2 | Keep a cookie jar (reqwest `cookie_store`, persisted to disk to survive restarts) for `gelabber_session` and `gelabber_csrf`. Respect `Secure`: with `API_COOKIE_SECURE=true` the cookies are only sent over https. | §1.3 |
| 3 | First call `GET /api/auth/session`; store `csrf_token` in memory; the jar keeps the matching cookie. | `auth/mod.rs:555-575` |
| 4 | Send `X-CSRF-Token: <token>` on every `POST/PUT/PATCH/DELETE` under `/api` — login and register included. The header must equal the `gelabber_csrf` cookie the jar sends. | `csrf.rs:40-59` |
| 5 | After any response body with `csrf_token` (session, login, register, logout, password, verify-email, password-reset/confirm), replace the stored token; the response's `Set-Cookie` replaces the cookie. | rotation, `auth/mod.rs:325-379` |
| 6 | On `403 csrf_invalid` for a mutation: `GET /api/auth/session`, adopt token, retry once (abort if the returned user id differs from the one that started the mutation). | `client.ts:498-563` |
| 7 | Send `Content-Type: application/json` for every JSON body, including empty `{}` bodies (e.g. `PUT /api/channels/{id}/read`). Routes without a body extractor (`logout`, `leave`, `join`, `media-ticket`, `servers/{id}/read`, deletes) accept an empty body. | `json.rs:28-38` |
| 8 | Sign-in over plain HTTP to a non-loopback host fails with `403 insecure_transport` unless the server sets `API_ALLOW_PLAIN_HTTP=true` (or runs TLS with `API_COOKIE_SECURE=true`). `http://localhost`/`127.0.0.1` always works. | `auth/mod.rs:540-551`, `deploy/README.md:20` |
| 9 | Do not send `Sec-Fetch-Site: cross-site` and do not send `X-Forwarded-For`. | `csrf.rs:41-47`, `limits.rs:500-508` |
| 10 | Treat any `401 unauthenticated` as signed out (clear user caches, show login). | `client.ts:478-484` |
| 11 | Image/attachment/GIF GETs need the session cookie (`/api/avatars`, `/api/banners`, `/api/server-icons`, `/api/previews`, `/api/attachments`, `/api/gifs/media`). Follow the `307` from `/api/attachments/{id}` to MinIO; reqwest strips `Cookie`/`Authorization` on cross-host redirects, and the jar has no cookies for the MinIO host — verify (planned test, `docs/v0.9-plan.md:297,421`). Avatars may also be external `https://` URLs: fetch them without cookies and without `Referer`. | §3.2, §9.2 |
| 12 | Timeouts: 10 s per REST call, 120 s for upload PUTs; track `Date` for server time. | `client.ts:313, 591-604` |
| 13 | Encode query parameters (cursors contain `|`, `:` and possibly `+`). | §6.2 |

### 15.2 Optional / not required

| Item | Status |
|---|---|
| `Origin` header | Not checked on REST at all. On the `/ws` upgrade it is optional: absent → allowed; present → must be `http(s)://` + the request's `Host` (default ports ignored), `null` and non-ASCII refused, and with `API_COOKIE_SECURE=true` an `http://` origin is refused unless loopback (`gateway/mod.rs:75-117`). tokio-tungstenite sends no `Origin` by default — leave it out. |
| `Referer`, `Sec-Fetch-*`, `Accept` | ignored by the API |
| `User-Agent` | from v0.10 names the device in the account's device list (§2.4); from v0.15 an app older than the server supports gets `426 update_required`. Send `Gelabber-Desktop/{version} ({os})`, on the `/ws` upgrade too |
| CSRF token format | the check only compares cookie and header; a client could set its own pair, but should use the server-issued token so `/api/auth/session` does not replace the cookie |
| `Accept-Language` | affects the Klipy locale and the language of `update_required`'s `message` |

### 15.3 Request example (login from scratch)

```
GET /api/auth/session HTTP/1.1
Host: gelabber.example
Accept: application/json

→ 200
Set-Cookie: gelabber_csrf=9f…64hex; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax; Secure
{"user":null,"csrf_token":"9f…64hex"}

POST /api/auth/login HTTP/1.1
Host: gelabber.example
Accept: application/json
Content-Type: application/json
Cookie: gelabber_csrf=9f…
X-CSRF-Token: 9f…

{"email":"ada@example.com","password":"…"}

→ 200
Set-Cookie: gelabber_session=ab…; Path=/; Max-Age=2592000; HttpOnly; SameSite=Lax; Secure
Set-Cookie: gelabber_csrf=c3…; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax; Secure
{"user":{"id":"…","email":"ada@example.com","name":"Ada","avatar_url":null,"created_at":"2026-10-01T09:00:00.123456Z","bio":null,"pronouns":null,"status_text":null,"accent_color":null,"banner_color":null,"banner_url":null,"avatar_decoration":null},"csrf_token":"c3…"}
```

---

## 16. Full route index (backend) with web usage

| Method | Path | Web uses | § |
|---|---|---|---|
| GET | /api/auth/session | yes | 2 |
| GET | /api/auth/mail | yes | 2 |
| GET | /api/auth/registration | yes (v0.10) | 2 |
| POST | /api/auth/register, /login, /logout, /password, /verify-email, /password-reset, /password-reset/confirm | yes | 2 |
| POST | /api/auth/login/mfa, /totp/setup, /totp/confirm, /recovery-codes | yes (v0.22) | 2.5 |
| DELETE | /api/auth/totp | yes (v0.22) | 2.5 |
| POST | /api/auth/email, /email/confirm | yes (v0.22) | 2.6 |
| POST | /api/auth/passkeys/register/start, /api/auth/passkeys/register/finish, /api/auth/passkey/login/start, /api/auth/passkey/login/finish | yes (v0.22) | 2.8 |
| DELETE | /api/auth/passkeys/{id} | yes (v0.22) | 2.8 |
| POST | /api/auth/passkey/desktop/exchange | native only (v0.22) | 2.8 |
| GET, PATCH | /api/me | PATCH only | 3 |
| GET | /api/users/{id} | yes | 3 |
| PUT | /api/me/avatar, /api/me/banner | yes | 3 |
| GET | /api/me/avatars | yes (v0.29) | 3 |
| PUT | /api/me/avatar/{file} | yes (v0.29) | 3 |
| DELETE | /api/me/avatars/{file} | yes (v0.29) | 3 |
| GET | /api/avatars/{user}/{file}, /api/banners/{user}/{file} | img | 3 |
| GET | /api/server-avatars/{server}/{user}/{file}, /api/server-banners/{server}/{user}/{file} | img (v0.29) | 3 |
| GET, PUT | /api/me/themes/v2, /api/me/themes (remove in v0.33) | yes | 3.3 |
| GET, POST | /api/servers | yes | 4 |
| GET, PATCH, DELETE | /api/servers/{id} | yes | 4 |
| POST | /api/servers/{id}/leave | yes | 4 |
| PUT | /api/users/me/rail | yes (v0.31) | 4 |
| PUT, DELETE | /api/servers/{id}/icon | yes | 4 |
| GET | /api/server-icons/{server}/{file} | img | 4 |
| PUT, DELETE | /api/servers/{id}/banner | yes (v0.30) | 4 |
| GET | /api/server-banners/{server}/{file} | img (v0.30) | 4 |
| POST | /api/servers/{id}/emoji | yes (v0.23) | 4.8 |
| PATCH, DELETE | /api/servers/{id}/emoji/{emoji_id} | yes (v0.23) | 4.8 |
| GET, POST | /api/servers/{id}/events | yes (v0.32) | 4.9 |
| PUT, DELETE | /api/events/{id} | yes (v0.32) | 4.9 |
| PUT, DELETE | /api/events/{id}/going | yes (v0.32) | 4.9 |
| GET, DELETE | /api/servers/{id}/whiteboard | yes (v0.32) | 4.10 |
| PUT, PATCH, DELETE | /api/servers/{id}/whiteboard/elements/{element} | yes (v0.32) | 4.10 |
| GET | /api/server-emoji/{server}/{id} | img (v0.23) | 4.8 |
| POST | /api/servers/{id}/categories | yes | 4 |
| PATCH, DELETE | /api/categories/{id} | yes | 4 |
| POST | /api/categories/{id}/apply-access | yes | 4 |
| PUT | /api/categories/{id}/position | yes (v0.31) | 4 |
| POST | /api/servers/{id}/channels | yes | 4 |
| PATCH, DELETE | /api/channels/{id} | yes | 4 |
| PUT | /api/channels/{id}/position | yes (v0.31) | 4 |
| POST | /api/servers/{id}/roles | yes | 4.2a |
| PUT | /api/servers/{id}/roles/order | yes (v0.19) | 4.2a |
| PATCH, DELETE | /api/roles/{id} | yes | 4.2a |
| PUT | /api/servers/{id}/members/{user_id}/roles | yes | 4.2a |
| POST | /api/roles/{id}/members | yes (v0.19) | 4.2a |
| GET, POST | /api/servers/{id}/invites | yes | 4.4 |
| GET | /api/servers/{id}/invites/mine | yes | 4.4 |
| GET, DELETE | /api/invites/{code} | yes | 4.4 |
| GET | /api/invites/{code}/public | yes | 4.4 |
| GET | /api/invites/{code}/public/picture | yes | 4.4 |
| GET | /api/invites/{code}/public/banner | yes (v0.30) | 4.4 |
| POST | /api/invites/{code}/join | yes | 4.4 |
| POST | /api/invites/{code}/request | yes (v0.30) | 4.4 |
| GET, POST, PUT, DELETE | /api/servers/{id}/template | yes (v0.30) | 4.4a |
| GET | /api/servers/{id}/stats | yes (v0.32) | 4.4b |
| GET | /api/templates | yes (v0.30) | 4.4a |
| GET | /api/templates/{code} | yes (v0.30) | 4.4a |
| POST | /api/servers/{id}/kick, /api/servers/{id}/ban | yes | 4.3 |
| GET | /api/servers/{id}/bans | yes | 4.3 |
| DELETE | /api/servers/{id}/bans/{user_id} | yes | 4.3 |
| GET, POST | /api/servers/{id}/prune | yes (v0.20) | 4.3 |
| PUT, DELETE | /api/servers/{id}/members/{user_id}/timeout | yes (v0.20) | 4.3 |
| PATCH | /api/servers/{id}/members/me | yes (v0.29) | 4.3 |
| PUT, DELETE | /api/servers/{id}/members/me/avatar, /api/servers/{id}/members/me/banner | yes (v0.29) | 4.3 |
| DELETE | /api/servers/{id}/members/{user_id}/nickname | yes (v0.29) | 4.3 |
| GET, PUT | /api/servers/{id}/safety | yes (v0.20) | 4.3 |
| PUT, DELETE | /api/servers/{id}/joins-pause | yes (v0.20) | 4.3 |
| GET, POST | /api/dms | yes | 5 |
| GET | /api/dms/{id} | yes | 5 |
| GET | /api/dms/requests | yes | 5.2 (v0.11) |
| POST | /api/dms/{id}/accept, /api/dms/{id}/decline | yes | 5.2 (v0.11) |
| PUT, DELETE | /api/dms/{id}/pin | yes | 5.2 (v0.28) |
| POST | /api/dms/{id}/close | yes | 5.2 (v0.28) |
| POST | /api/dms/{id}/call/answer | yes | 5.2 (v0.32) |
| GET | /api/friends | yes | 5.3 (v0.11) |
| DELETE | /api/friends/{id} | yes | 5.3 (v0.11) |
| POST | /api/friends/requests | yes | 5.3 (v0.11) |
| DELETE | /api/friends/requests/{id} | yes | 5.3 (v0.11) |
| POST | /api/friends/requests/{id}/accept, /api/friends/requests/{id}/decline | yes | 5.3 (v0.11) |
| GET, POST | /api/me/friend-code | yes | 5.3 (v0.11) |
| GET | /api/users/me/blocks | yes | 5.4 (v0.11) |
| PUT, DELETE | /api/users/me/blocks/{id} | yes | 5.4 (v0.11) |
| GET | /api/me/nicknames | yes (v0.28) | 5.5 |
| GET, PUT | /api/privacy | yes (v0.28) | 5.6 |
| PUT, DELETE | /api/users/{id}/nickname | yes (v0.28) | 5.5 |
| GET, POST | /api/channels/{id}/messages | yes | 6 |
| PATCH, DELETE | /api/messages/{id} | yes | 6 |
| DELETE | /api/messages/{id}/previews | yes | 6 |
| PUT, DELETE | /api/messages/{id}/reactions/{emoji} | yes | 6 |
| DELETE | /api/messages/{id}/reactions/{emoji}/users/{user_id}, /api/messages/{id}/reactions/{emoji}/all | yes | 6 (v0.20) |
| GET, PUT, DELETE | /api/messages/{id}/poll/votes/{idx} | yes | 6.5 (v0.23) |
| POST | /api/messages/{id}/poll/end | yes | 6.5 (v0.23) |
| GET | /api/channels/{id}/attachments | yes | 6.3d (v0.24) |
| GET | /api/channels/{id}/links | yes | 6.3d (v0.24) |
| GET, POST | /api/channels/{id}/posts | yes | 6.6 (v0.32) |
| GET, PATCH, DELETE | /api/posts/{id} | yes | 6.6 (v0.32) |
| PUT, DELETE | /api/posts/{id}/follow | yes | 6.6 (v0.32) |
| PUT | /api/forums/{id}/read | yes | 6.6 (v0.32) |
| POST | /api/channels/{id}/tags | yes | 6.6 (v0.32) |
| PATCH, DELETE | /api/forum-tags/{id} | yes | 6.6 (v0.32) |
| GET | /api/channels/{id}/pins | yes | 6.3b (v0.24) |
| PUT, DELETE | /api/channels/{id}/pins/{message_id} | yes | 6.3b (v0.24) |
| PUT | /api/channels/{id}/pins/seen | yes | 6.3b (v0.24) |
| GET | /api/channels/{id}/messages/search | yes | 6.4 |
| GET | /api/servers/{id}/messages/search, /api/dms/messages/search | yes | 6.4 (v0.24) |
| GET | /api/channels/{id}/messages/{message_id}/context | yes | 6.4 |
| GET | /api/messages/unread | yes | 7 |
| PUT | /api/channels/{id}/read, /api/servers/{id}/read, /api/categories/{id}/read (v0.31), /api/messages/read-all | yes | 7 |
| GET | /api/notification-settings, /api/category-notification-settings (v0.31) | yes | 8 |
| PUT | /api/servers/{id}/notification-settings, /api/categories/{id}/notification-settings (v0.31), /api/channels/{id}/notification-settings | yes | 8 |
| GET, PUT | /api/notification-privacy | yes | 8 |
| POST | /api/channels/{id}/attachments | yes | 9 |
| GET | /api/attachments/{id} | img/fetch | 9 |
| PUT | /api/attachments/{id}/upload | proxy mode | 9 |
| GET | /api/previews/{id}/{file} | img | 10 |
| POST | /api/channels/{id}/media-ticket | yes | 11 |
| GET | /api/gifs, /api/gifs/trending, /api/gifs/search, /api/gifs/media, /api/gifs/favourites | yes | 12 |
| PUT, DELETE | /api/gifs/favourites/{slug} | yes | 12 |
| GET | /api/push/key; POST, DELETE /api/push/subscriptions | browser | 13 |
| POST | /api/servers/{id}/reports | yes (v0.10) | 4.5 |
| POST | /api/messages/{id}/reports, /api/users/{id}/reports | yes (v0.20) | 4.5 |
| POST | /api/messages/{id}/flags, /api/flags/{id}/done | yes (v0.20) | 4.5 |
| GET | /api/servers/{id}/flags | yes (v0.20) | 4.5 |
| GET | /api/report-notices | yes (v0.20) | 4.5 |
| DELETE | /api/report-notices/{id} | yes (v0.20) | 4.5 |
| GET, POST, DELETE | /api/operator, /api/operator/* | operator pages only (v0.10) | 4.6 |
| GET | /api/auth/providers, /api/auth/methods | yes (v0.10) | 2.3 |
| POST | /api/auth/oidc/{provider}/start, /api/auth/oidc/pending, /api/auth/oidc/complete | yes (v0.10) | 2.3 |
| GET | /api/auth/oidc/{provider}/callback | browser redirect (v0.10) | 2.3 |
| POST | /api/auth/oidc/desktop/exchange | native only (v0.10) | 2.3 |
| DELETE | /api/auth/oidc/{provider} | yes (v0.10) | 2.3 |
| GET | /api/directory, /api/directory/listings | yes (v0.10) | 4.7 |
| GET | /api/directory/listings/{id} | yes (v0.29) | 4.7 |
| GET, PUT | /api/me/server-tag | yes (v0.29) | 4.7 |
| POST | /api/directory/listings/{id}/join | yes (v0.10) | 4.7 |
| POST | /api/directory/listings/{id}/request | yes (v0.10) | 4.7 |
| GET, DELETE | /api/users/me/join-requests, /api/users/me/join-requests/{server_id} | yes (v0.30) | 4.7 |
| GET, PUT | /api/servers/{id}/listing | yes (v0.10) | 4.7 |
| POST | /api/channels/{id}/acknowledge, /api/servers/{id}/acknowledge | yes (v0.32) | 4.3a |
| GET | /api/servers/{id}/join-requests | yes (v0.10) | 4.7 |
| POST | /api/servers/{id}/join-requests/{user_id}/accept, /decline | yes (v0.10) | 4.7 |
| POST | /api/servers/{id}/join-requests/decline-all | yes (v0.30) | 4.7 |
| GET | /api/servers/{id}/join-requests/history | yes (v0.30) | 4.7 |
| GET | /api/auth/sessions | yes (v0.10) | 2.4 |
| DELETE | /api/auth/sessions/{id} | yes (v0.10; password for another session v0.15) | 2.4 |
| POST | /api/auth/sessions/revoke-others | yes (v0.15) | 2.4 |
| DELETE | /api/me | yes (v0.10) | 3.4 |
| GET, POST | /api/me/export | yes (v0.10) | 3.4 |
| GET | /api/me/bookmarks | yes (v0.24) | 6.3c |
| GET | /api/me/bookmarks/marks | yes (v0.24) | 6.3c |
| PUT, PATCH, DELETE | /api/me/bookmarks/{message_id} | yes (v0.24) | 6.3c |
| GET, POST | /api/me/scheduled | yes (v0.23) | 6.3a |
| PATCH, DELETE | /api/me/scheduled/{id} | yes (v0.23) | 6.3a |
| POST | /api/me/scheduled/{id}/send | yes (v0.23) | 6.3a |
| GET | /api/me/export/download | link (v0.10) | 3.4 |
| POST | /api/servers/{id}/transfer | yes (v0.10) | 4.2 |
| GET, POST | /api/servers/{id}/bots | yes (v0.32) | 4.11 |
| PATCH, DELETE | /api/servers/{id}/bots/{bot_id} | yes (v0.32) | 4.11 |
| POST | /api/servers/{id}/bots/{bot_id}/token | yes (v0.32) | 4.11 |
| PUT, DELETE | /api/servers/{id}/bots/{bot_id}/avatar | yes (v0.32) | 4.11 |
| GET | /api/feedback/status | yes (v0.10) | 3.5 |
| GET, POST | /api/feedback | yes (v0.10) | 3.5 |
| POST | /api/feedback/images | yes (v0.10) | 3.5 |
| POST | /api/feedback/{id}/messages, /api/feedback/{id}/read | yes (v0.10) | 3.5 |
| GET | /api/feedback/{id}/image | link (v0.10) | 3.5 |
| POST, GET | /api/public/feedback, /api/public/feedback/confirm | static form (v0.10, outside CSRF) | 3.5 |
| GET | /health, /ready, /metrics | no | — |
| GET | /ws (upgrade) | yes | gateway spec |

## 17. Gaps and uncertainties

- `transport_allowed` passes when the request has no `Host` header (`auth/mod.rs:547-550`). Over HTTP/2, hyper may expose the authority without a `Host` header, which would let plain-HTTP sign-in through. Not verified; do not rely on it.
- Plain-text (non-envelope) error bodies: 413 from `DefaultBodyLimit` on raw-byte routes and axum's default 404/405 for unknown routes and methods. The client must map them by status code. Routes that take a JSON `Body<T>` turn an over-limit body into the envelope `400 bad_request` instead (`json.rs:28-40`, `BytesRejection`), e.g. `PUT /api/me/themes/v2` > 64 KiB.
- `ApiError::BadRequest(detail)` and `Forbidden(msg)` differ: a 400's `message` is always the generic `Request body could not be read.` (detail logged only), a 403 `forbidden` carries its per-call English text. The UI never shows `message`; it maps `error` to German.
- Bearer auth and `/ws` versioning do not exist yet (`docs/v0.9-plan.md:97-100, 324-329`). Cookie mode is the only option today. Per-device session lists exist from v0.10 (§2.4).
- Live gateway frames (`/ws`, `read`, `ns`, message `C/E/D` events whose delta is the same `Message` JSON) are covered by the gateway protocol spec, not here.
