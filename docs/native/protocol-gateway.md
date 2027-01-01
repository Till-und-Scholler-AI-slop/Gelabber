# Spec: Gateway (`/ws`) and media socket (`/media/ws`) protocols

Area: protocol-gateway. Audience: agents writing the native Rust/egui client.
Everything here is taken from the code on branch `claude/native-foundation`
(off `v0.9`). File:line references are to that tree. Where the web client and
the server disagree, both are stated.

Conventions used below:

- `<uuid>` = lowercase hyphenated UUID string (serde `Uuid` default), e.g.
  `"0b9f7c1e-2d4a-4f1e-9a52-6f3f0c9a1b23"`.
- "omitted" = the key is absent from the JSON object (serde
  `skip_serializing_if`), never `null`, unless the table says `null`.
- All frames are WebSocket **text** frames containing one JSON object.
  No binary frames are used by either protocol.

---

## 0. Overview

| Plane | URL path | Process | Auth | Purpose |
|---|---|---|---|---|
| Gateway | `/ws` | `api` (Axum, port 8080 behind Caddy) | `gelabber_session` cookie on the HTTP upgrade | chat events (sequenced), presence, typing, voice occupancy (`sig`), account frames |
| Media control | `/media/ws` (also `/ws` on the media port itself) | `media` (port 8081 behind Caddy) | single-use 12-char ticket in the first frame | mediasoup control RPC: transports, produce, consume. No SDP/ICE candidate exchange |
| REST ticket | `POST /api/channels/{channelId}/media-ticket` | `api` | session cookie + CSRF header (REST rules) | mints the media ticket and ICE servers |

Routing: `deploy/compose/Caddyfile:57-67` (`handle /ws` → `api:8080`, no read/write timeout),
`deploy/compose/Caddyfile:89-100` (`@media path /media /media/*` → `media:8081`).
Both are on the same origin as the web app.

Signaling split (by design, `backend/api/src/gateway/mod.rs:15-17`,
`backend/api/src/gateway/protocol.rs:1-5`):
- `op:"e"` is the only sequenced stream (chat create/edit/delete, server-level kick/ban).
- `op:"sig"` is voice **presence** only (join/leave/publish/mute/deafen/snapshot). SDP/ICE never go to `/ws`.
- Media negotiation is mediasoup parameters on `/media/ws`.

---

## 1. Gateway `/ws` — connection

### 1.1 URL and handshake

| Item | Value | Ref |
|---|---|---|
| URL | `wss://<host>/ws` when the app origin is https, else `ws://<host>/ws`. The web client and the app open `/ws` | `web/src/ws/client.ts` (`gatewayUrl`), `desktop/client/src/gateway.rs` |
| `caps` query | `dnd` (v0.11, #590): the presence status `d`. Servers before v0.14.1 send `d` only to sockets opened with it and Do not disturb as `o` to the others; from v0.14.1 every socket hears `d` and the query is not read. The web client stopped sending it with v0.14.1, the app with v0.16. `vc` (v0.16, GEL-211): the client shows the chats of voice channels. From v0.17 the server does not read it and every socket gets the message events (`e` with `c`) and the typing (`y`) of a voice channel's topic; the app stopped sending it with v0.18. `limit` (v0.17, GEL-541): the client knows close code `4429` (§1.5), so a v0.17 server accepts an upgrade over the socket limit and closes it instead of refusing it with HTTP 429. From v0.18 the server does not read `caps`: every upgrade over the limit is accepted and closed with `4429`. The clients sent `limit` for v0.17 servers until v0.19 | `backend/api/src/gateway/mod.rs` (`upgrade`) |
| `knows` query | Not read from v0.33 on, and no reason to refuse a socket: every client gets forums, posts and events. A bot gets the forums and posts, but nothing about events (`bot-api.md`). Clients up to v0.33 send `knows=events,forums`. REST: the header `X-Gelabber-Knows` (protocol-rest-auth §6.6) | `backend/api/src/gateway/mod.rs` (`upgrade`) |
| Method | HTTP GET upgrade | `backend/api/src/gateway/mod.rs:44-46` |
| Auth | Cookie `gelabber_session=<raw token>` (the raw token from the login/register `Set-Cookie`) | `backend/api/src/cookies.rs:8`, `backend/api/src/auth/session.rs:282` |
| Auth of a bot | v0.32 (GEL-292): `Authorization: Bot <token>` instead of the cookie. Its socket may send `h`, `s` and `u` and gets `h`, `ok`, `e`, `pin`, `gap`, `resync` and `err` of its one server; every other frame it sends answers `forbidden`. It has no presence. See `bot-api.md` | `backend/api/src/bots.rs`, `gateway/protocol.rs` (`open_to_bots`) |
| CSRF | Not needed for `/ws` (GET) | `backend/api/src/auth/session.rs:270-272` |
| `Origin` header | Optional. If **absent** the upgrade passes (non-browser clients: "future native apps"). If present it must equal `Host` (scheme default ports ignored); `null` or non-ASCII is refused. Behind TLS (`API_COOKIE_SECURE=true`) an `http://` origin is refused unless loopback. **Native client: send no `Origin`.** | `backend/api/src/gateway/mod.rs:75-117` |
| Failure: no/expired session | HTTP 401 (`CurrentSession` extractor), no upgrade | `backend/api/src/gateway/mod.rs:48-53` |
| Failure: desktop app too old | HTTP 426 `update_required` (v0.15, GEL-419) before anything else, for a `User-Agent: Gelabber-Desktop/{version}` older than the server's previous minor version, as on REST. The app sends its `User-Agent` on the upgrade from v0.15; older apps send none, so only their REST requests are refused | `backend/api/src/client_version.rs` |
| Failure: socket limit | An account holds at most 16 sockets per API process (`MAX_SOCKETS_PER_ACCOUNT`). The next upgrade succeeds and closes at once with `4429` (§1.5). A v0.17 server does so only with `limit` among the `caps` and answers the others HTTP 429 `rate_limited`, `Retry-After: 5` | `backend/api/src/gateway/mod.rs` (`upgrade`) |
| Failure: origin mismatch | HTTP 403, body error `"Cross-origin WebSocket is not allowed."` | `backend/api/src/gateway/mod.rs:54-71` |
| Max inbound text frame | 16 KiB (16384 bytes); larger → `{"op":"err","e":"bad_request"}`, socket stays | `backend/api/src/gateway/conn.rs:22,114-117` |

After the upgrade the server immediately attaches the socket; nothing is sent
until either a server heartbeat tick (first after 15 s) or the client's first
frame (`backend/api/src/gateway/conn.rs:70-74`). There is **no hello/identify
frame**; the session cookie is the identity.

### 1.2 Timing constants

Server (env-configurable, defaults shown) — `backend/api/src/config.rs:20-25,82-89`:

| Constant | Env | Default | Meaning | Ref |
|---|---|---|---|---|
| `ws_heartbeat` | `API_WS_HEARTBEAT_MS` | 15 000 ms | server sends `{"op":"h"}` every tick (first tick skipped, so first `h` at t+15 s) | `conn.rs:70-74,170-191` |
| `ws_dead` | `API_WS_DEAD_MS` | 30 000 ms | server closes when nothing (text/ping/pong/binary) arrived for ≥ 30 s, checked on each heartbeat tick | `conn.rs:177-180` |
| `ws_idle` | `API_WS_IDLE_MS` | 300 000 ms | without an *activity* frame for 5 min the server marks this socket idle (`i`); never while the socket holds a voice seat that is not deafened, and the 5 min start when it leaves or deafens (#566); a seat in the server's AFK channel (§5.2.4) does not count | `conn.rs` `idle_timer` |
| presence TTL | `API_WS_PRESENCE_TTL_MS` | 45 000 ms | Redis TTL of presence keys, refreshed by heartbeats | `config.rs:86`, `live.rs:241-248` |
| typing TTL | — | 6 000 ms, in the clients | the server keeps no typing state and sends no `on:false` at expiry: **the client must time out** (§6.2) | `live.rs` (`set_typing`) |
| replay buffer | `API_WS_REPLAY` | 256 events per topic | bounded Redis list for resume | `config.rs:84`, `event_log.rs:78` |
| focus TTL | — | `2 × ws_dead` = 60 000 ms | a `f:on` claim, refreshed each heartbeat tick while focused | `conn.rs:68-69,185-187` |
| security backstop | — | 10 s (1 s while holding a voice seat) | session + ACL recheck cadence | `conn.rs:24-31,282-320` |
| voice seat lease | — | 5 000 ms | a seat not renewed (socket gone) expires after 5 s | `leases.rs:9` |
| media ticket TTL | `MEDIA_TICKET_TTL_SECS` | 30 s | | `config.rs:89` |
| outbound queue | — | 1024 frames | overflow closes the socket (client reconnects/resyncs) | `hub.rs:28-36,105-112` |
| catch-up buffer | — | 128 live events buffered across topics while subscribing; overflow closes socket | `hub/fanout.rs:8,226-235` |
| frame budget | `API_RATE_WS_FRAMES_PER_MIN`, `API_RATE_WS_FRAMES_BURST` | 1200/min, burst 300 | client frames per socket, a `u` and most `s` count a sixteenth (v0.34); past it the server stops reading until it refills (§2) | `limits.rs` (`WS_FRAMES`), `gateway/budget.rs` |
| typing budget | `API_RATE_WS_TYPING_PER_MIN`, `API_RATE_WS_TYPING_BURST` | 30/min, burst 10 | `y` frames per socket; past it they are dropped | `limits.rs` (`WS_TYPING`) |
| signal budget | `API_RATE_WS_SIG_PER_MIN`, `API_RATE_WS_SIG_BURST` | 120/min, burst 20 | `sig` frames per socket; past it they wait like other frames | `limits.rs` (`WS_SIG`) |
| presence budget | `API_RATE_WS_PRESENCE_PER_MIN`, `API_RATE_WS_PRESENCE_BURST` | 30/min, burst 10 | `p` frames per socket; past it they wait like other frames | `limits.rs` (`WS_PRESENCE`) |
| cursor budget (v0.32) | — | 600/min, burst 10 | `wbc` frames per socket (§6.7); past it they are dropped | `limits.rs` (`WS_CURSOR`) |

Client (web) — `web/src/ws/client.ts:48-51`:

| Constant | Value | Use |
|---|---|---|
| `DEFAULT_HEARTBEAT_MS` | 15 000 | client sends `{"op":"h"}` every 15 s (`setInterval`) — `client.ts:599-603` |
| `DEFAULT_DEAD_MS` | 30 000 | watchdog: if no server frame for ≥ 30 s, close the socket (→ reconnect) — `client.ts:604-611` |
| watchdog period | `min(1000, heartbeatMs)` = 1000 ms | `client.ts:610` |
| `DEFAULT_RETRY_MS` | 200 | backoff base |
| `DEFAULT_MAX_RETRY_MS` | 2 000 | backoff cap |

### 1.3 Heartbeat rules (both directions)

| Direction | Frame | When | Effect | Ref |
|---|---|---|---|---|
| S→C | `{"op":"h"}` | every 15 s | client **must reply** `{"op":"h"}` immediately | `client.ts:471-473` |
| C→S | `{"op":"h"}` | every 15 s on its own timer, plus each reply | liveness only: refreshes presence TTL, does **not** reset idle, does **not** renew the session, never echoed by the server | `conn.rs:119-121,339-344` |
| C→S | `{"op":"?"}` | while the socket looks open. Web: the browser reports `online`, or a phone another `navigator.connection.type`, or the page becomes visible and nothing came for 2.5 s. Native: the watchdog finds that the system would reach the server from another address or has a way there again, or that 10 s of wall clock passed between two looks (sleep) | unknown to every server, so answered `err` `bad_request` (§2) with no other effect: the sign of life `h` does not give. Nothing at all within 2.5 s: the socket is replaced. A server must keep answering unknown ops. Native asks the media socket (§8) with `{"op":"?","id":n}` at the same moments, and when ICE gets `disconnected` or `failed` or the gateway had to reconnect (v0.34, GEL-1108): neither a frame nor media bytes for 3 s (6 s where no media came before either), or for twice the newest answer's round trip (at most 10 s), and it takes a new seat | `client.ts` (`probe`), `desktop/client/src/gateway.rs` (`Path`), `desktop/call/src/socket.rs` (`survives`) |
| any S→C frame | — | — | resets the client watchdog (`lastServerAt`) | `client.ts:431` |
| WS Ping from client | — | optional | server answers Pong, counts as liveness | `conn.rs:150-155` |

Native client: replicate exactly — own 15 s `h` timer, reply `h` to every server `h`, 30 s receive watchdog checked every 1 s.

### 1.4 Reconnect and backoff

`web/src/ws/client.ts:614-634`:

```
attempt 0 (first drop):    delay = 0 ms (next tick)
attempt k >= 1:            base  = min(2000, 200 * 2^(k-1))
                           delay = round(base * (0.5 + random[0,1) * 0.5))
retryAttempt resets to 0 on `start()`, and when a socket that has been open
for at least heartbeatMs (15 s) closes or is dropped by the watchdog.
```

A socket the server closes soon after `open` (for example a subscribe whose
write fails while Postgres is degraded) is a failed attempt like a refused
handshake, even if it already answered a subscribe with `ok`: resetting on
`open` would reconnect, resubscribe and refetch at round-trip speed. Only a
connection that stayed up gets the immediate retry. The native client resets
the same way (`desktop/client/src/gateway.rs` `Task::run`), with a 10 s cap.

| attempt | base ms | delay range ms |
|---|---|---|
| 0 | — | 0 |
| 1 | 200 | 100–200 |
| 2 | 400 | 200–400 |
| 3 | 800 | 400–800 |
| 4 | 1600 | 800–1600 |
| ≥5 | 2000 | 1000–2000 |

Retries are unbounded while signed in. Status values exposed to UI:
`"idle" | "connecting" | "open" | "reconnecting"` (`client.ts:22`). Exact transitions:

| Moment | Status | Ref |
|---|---|---|
| `start()` → first `open()` (`retryAttempt == 0`) | `connecting` | `client.ts:388-391` |
| socket `open` event | `open` | `client.ts:407` |
| socket `close` (incl. watchdog close) → `scheduleReconnect()` | `reconnecting` **immediately**, even on the first drop (delay 0) | `client.ts:614-616` |
| every reconnect `open()` after a drop (`retryAttempt ≥ 1` by then) | `reconnecting` | `client.ts:391` |
| `stop()` / `resetSession()` | `idle` | `client.ts:340` |

So `connecting` is only ever seen for the very first connect after sign-in;
the connection notice (§6.6) reacts to `reconnecting`.

On every (re)open (`client.ts:400-422`), in this order:
1. Note the open time (for the backoff reset above), `lastServerAt = now`, status `open`, start heartbeat + watchdog.
2. For every desired topic: send subscribe frame **with resume cursor** (`n`, `ep`) if one is known (§2.3).
3. If the page/app is "in front": send `{"op":"f","on":true}`.
4. Fire `ready` listeners (voice re-join §7.4).
5. Web, from v0.34 (GEL-1026): after a reconnect, read again (realtime recovery §6.4, read state and the other lists) once every topic of step 2 got its `ok` or `err`, at the latest 5 s after the first reopened socket (`onCaughtUp`). Everyone reconnects at once to a restarted server; reads beside the subscribes hold back live messages. The first connection reads at once.

Frames sent while no socket is open are dropped silently (`client.ts:284-290`);
everything needed is re-sent on open.

### 1.5 Server-side close reasons (no error frame unless noted)

`backend/api/src/gateway/conn.rs` (`run`): session revoked/expired (v0.10: also when
an operator disables the account, after which the reconnect gets 401); session lock or
ACL recheck failed; 30 s silence; outbound queue overflow; client Close; send
timeout (1 s per write). The server sends `Message::Close(None)`, with two
exceptions: a restart sends code `1012` reason `restart`, and (v0.15, GEL-83) a
socket whose session ended sends code **`4401`** with the reason why:

| Reason | Cause |
|---|---|
| `expired` | the idle window or the absolute TTL ran out, or no other reason is known (a lost Redis note, see below) |
| `signed_out` | a logout, the signed-in devices list (`DELETE /api/auth/sessions/{id}`, v0.15: `POST /api/auth/sessions/revoke-others`), a new sign-in in the same browser, or a provider sign-in that took over an unconfirmed account; v0.32: a bot got a new token |
| `password_changed` | `POST /api/auth/password` or a password reset (`/password-reset/confirm`) |
| `disabled` | an operator disabled the account |
| `deleted` | the account was deleted, or the bot (v0.32) |

The API process that revokes a session closes its own sockets at once and
stores the reason in Redis (`gb:session:end:<session fingerprint>`, 10 min);
sockets on other API processes read it there once their check finds the
session gone. Without it they say `disabled` or `deleted` from the account
row, else `expired`. A session never ends while one of its sockets holds a
voice seat (`docs/native/protocol-rest-auth.md` §1.3, "Voice seat hold").

The client reconnects after every close (§1.4), `4401` included: a cookie that
another sign-in in the same browser replaced carries on. A `4401` reason is
kept until the 401 that follows (handshake or REST) signs the client out, and
the sign-in page then says why (`/login?reason=<reason>`); a socket that
opens again forgets it, and a 401 without one shows `expired`. Older clients
treat `4401` like any other close. REST 401s still drive the logout.

A socket over the account's limit (§1.1) closes with code **`4429`** reason
`too_many_connections` (v0.17, GEL-541), right after the upgrade and before
any frame; it never attaches and holds no place. The client sees `open`, then
the close, so it counts the connection as open only at the first server frame.
After a `4429` it waits 30 s (jittered to 50–100 %) instead of the §1.4
backoff, or tries at once when its window comes to the front, and says that
too many windows are open. From v0.18 every client gets it; a v0.17 server
sends it only to clients that send `limit` and answers the others HTTP 429 on
the upgrade.

---

## 2. Gateway — client → server frames (`ClientFrame`)

Source: `backend/api/src/gateway/protocol.rs:369-419` (serde `tag = "op"`).
Web mirror: `web/src/ws/protocol.ts:25-44`. Unknown `op` or bad JSON →
`{"op":"err","e":"bad_request"}` (socket stays) — `conn.rs:330-336`.

| op | JSON (exact) | Fields | Effect class | Ref |
|---|---|---|---|---|
| `h` | `{"op":"h"}` | — | Liveness | `protocol.rs:374-375` |
| `s` | `{"op":"s","s":"<uuid>"}`<br>`{"op":"s","s":"<uuid>","c":"<uuid>"}`<br>`{"op":"s","s":"<uuid>","c":"<uuid>","n":12,"ep":"<uuid>"}` | `s` server id (for a DM: the DM channel id); `c` channel id (optional, absent = server topic); `n` last applied seq (optional, u64); `ep` epoch of that seq (optional) | Activity | `protocol.rs:376-385`, `conn.rs:345-352,373-466` |
| `u` | `{"op":"u","s":"<uuid>"}` / `{"op":"u","s":"<uuid>","c":"<uuid>"}` | same topic addressing; no reply | Activity | `protocol.rs:386-391` |
| `sig` | `{"op":"sig","t":"j","s":"<srv>","c":"<voiceChan>"}`<br>`{"op":"sig","t":"l","s":…,"c":…}`<br>`{"op":"sig","t":"p","s":…,"c":…,"k":"a"}`<br>`{"op":"sig","t":"u","s":…,"c":…,"k":"s"}`<br>`{"op":"sig","t":"m","s":…,"c":…,"on":true}`<br>`{"op":"sig","t":"d","s":…,"c":…,"on":false}`<br>`{"op":"sig","t":"w","s":…,"c":…,"o":"<owner>","k":"s","on":true}`<br>`{"op":"sig","t":"seat","s":…,"c":…,"seat":4}`<br>`{"op":"sig","t":"q","s":…,"c":…,"r":"bw"}` | `t` ∈ `j l p u m d w seat q` (`r` is server-only → `bad_request`); `k` ∈ `a v s sa` required for `p`/`u`; `on` required for `m`/`d`/`w`; `o` (owner of the watched Live) required for `w`, where `k` is `s` or absent; `seat` required for `seat` (v0.25, §5.2.5); `r` ∈ `bw cpu` or absent, only for `q` (v0.26, §5.2.7). `s`,`c`,`t` missing → `bad_request` | Liveness | `protocol.rs:392-406`, `signal.rs:34-71` |
| `f` | `{"op":"f","on":true,"c":"<chan>","n":false}` | page/app in front (focused+visible+not idle) → Web Push held back for the account. From v0.15 (GEL-125) `c` names the conversation shown (absent: none) and `n:true` says this client shows system notifications itself (the native app with them on); both feed the account's `nf`, and clients before v0.15 send only `on`. `on:true` **also counts as activity** (resets the idle timer, slides the session); `on:false` does not, and does not flip the socket to `i` | Focus | `protocol.rs:407-410`, `conn.rs:134-143` |
| `p` | `{"op":"p"}` / `{"op":"p","st":"o"[,"a":<bool>]}` / `{"op":"p","st":"i"[,"a":<bool>]}` | absent `st` or `"o"` = active; `"i"` = this socket goes idle. `a` (v0.25, GEL-198): whether there was input or speech on this device since the last `a` (§5.2.4); v0.25 web clients leave it out of the `i` they repeat after a `resync` | Activity / Idle | `protocol.rs:411-416`, `conn.rs:362-365` |
| `y` | `{"op":"y","s":"<srv-or-dm>","c":"<chan>","on":true}` | typing start/stop; for DMs `s == c == dmId` | Activity | `protocol.rs:417-418`, `conn.rs:366-369,468-510` |
| `vst` | `{"op":"vst","s":"<srv>","c":"<voiceChan>","text":"Raid 🎮"}` | v0.25 (GEL-162): the status of a voice channel, one line of at most 100 characters; without `text`, or with a blank one, it is cleared. See §5.2.2 | Activity | `signal.rs` (`set_status`) |
| `wb`, `wbc` | §6.7 | v0.32 (GEL-284): opens or closes the server's whiteboard; the own cursor on it | `wb` Activity | `conn.rs` |

"Activity" frames reset the server idle timer, flip `i`→`o` and slide the
session expiry (throttled) — `conn.rs:122-129,165-168,247-273`. A heartbeat does none of that.

**Frame budget (v0.13, GEL-55).** Every message a socket sends (text, ping,
pong, binary) spends a token of its frame budget, `sig` frames also one of
the signal budget (`vst` frames too), `p` frames one of the presence budget, `y` frames one of
the typing budget (defaults and env in §1.2). From v0.34 (GEL-1110) a `u`, and
an `s` that shares the access check of the one before it (§2.2) and replays no
events, spend a sixteenth of a token, so that changing between servers of many
channels does not hold up the frames behind it. Over the frame, signal or
presence budget the server holds the frame and reads nothing more from the
socket until the budget refills: the client's sends back up in TCP, in
order, and none is lost. A `y` over the typing budget is dropped. There is
no error frame and no close, so a client needs no special handling; it must
not send `y` more often than the web client (one per 3 s while typing, plus
the stop), nor `p` more often than the desktop app (at most one per 10 s
while there is input, plus the change to idle). Source:
`backend/api/src/gateway/budget.rs`, `conn.rs` (`next_inbound`).

### 2.1 Topics

| Topic | Addressing | Receives | Ref |
|---|---|---|---|
| Server topic | `{s: serverId}` | `e` events with no `c` (kick/ban, join, leave, access, owner), `gap` for that topic | `protocol.rs:14-18,61-66` |
| Channel topic | `{s: serverId, c: channelId}` (text **or voice** channel) | `e` message create/edit/delete for that channel, `y` typing and `pin` (v0.24, GEL-116) for that channel. A voice channel's are those of its chat (v0.16, GEL-211; not for a v0.15 app, see `caps` in §1.1). Both clients subscribe every channel of a server they show notifications for, voice channels included, whether or not the chat is on screen | same |
| Forum topic | `{s: serverId, c: forumId}` | v0.32 (GEL-272): `po` for every post of the forum. It has no `e` events: a post's messages are on the post's topic. The clients subscribe it while the forum is open | `hub/fanout.rs` |
| Post topic | `{s: serverId, c: postId}` | v0.32: as a channel topic, and `po` for this post. The clients subscribe it for the posts the account follows (the rows of `GET /api/messages/unread` with a `forum_id`) and the open one | same |
| DM topic | `{s: dmId, c: dmId}` (s == c) | as a channel topic | `conn.rs:383-385,512-551`, `web/src/ws/useGateway.ts:51-65` |

Topic key used by the client for maps: `"c:<channelId>"` if `c` present, else
`"s:<serverId>"` (`web/src/ws/protocol.ts:131-133`).

Subscribing any topic of server S (server or channel topic) also makes the
socket a member of S's **live** audience: `p` presence frames for S and
`sig` frames for S (`hub.rs:196-201,659-680`). A DM subscribe registers the DM id
the same way (so a presence snapshot keyed by the DM id arrives; ignore or store it).
Presence frames for S still reach only sockets subscribed to S; whose presence S
holds no longer depends on subscriptions (§6.1).

### 2.2 Subscribe reply sequence

`backend/api/src/gateway/conn.rs:373-466`. For one `{"op":"s",…}` the server sends, in order:

| # | Frame | Condition |
|---|---|---|
| 0 | `{"op":"err","e":"not_found","s":S,"c":C}` and **stop** | server gone / not a member / channel not in server / channel the user does not see (a limited one without one of its roles or `member_ids`, or any one without `view_channels`) / not a DM participant (unknown, foreign and hidden are indistinguishable) |
| 0' | `{"op":"err","e":"server_blocked","s":S,"c":C}` and **stop** | v0.10: the caller is a member, but an operator blocked S (REST answers `403 server_blocked`) |
| 1 | zero or more `{"op":"e",…}` | resume replay: contiguous events `n+1 ..= head` |
| 1' | `{"op":"gap","s":S,"c":C,"ep":E}` | resume impossible (see §2.3) — instead of 1 |
| 2 | `{"op":"ok","s":S,"c":C,"n":HEAD,"ep":E,"v":VERSION}` | always (`c` omitted for server topic; `v`, the server's version, from v0.15) |
| 3 | buffered live `e` frames that arrived during catch-up with `n > HEAD` (dups dropped); or `{"op":"resync"}` if any of them carries another epoch | |
| 4 | `{"op":"p","s":S,"snap":[{"u":U,"st":"o"},…]}` | presence snapshot of S: with the first `ok` of a topic of S (below); before v0.34 always |
| 5 | `{"op":"sig","t":"r","s":S,"snap":[{"u":U,"c":C,"m":true,"s":true},…],"calls":[{"c":C,"since":<ms>},…]}` | with step 4, and with a later subscribe only when the list differs from the last one this socket got; before v0.34 always — voice occupancy snapshot of S, without seats in channels the user does not see (limited ones, or all of them without `view_channels`) |

Steps 4–5 come once per server and socket from v0.34 (GEL-998): the `p` and
`sig` frames of S that follow keep both lists current for every topic of S.
They come again with the next subscribe after a `resync`, after the last topic
of S was unsubscribed, and after the server took S away (an `err` without `c`).
A client keeps them per server, not per topic, and waits for `ok`, not for
them. Servers before v0.34 send them with every subscribe.

A client that sends many subscribes at once gets live frames between their
answers from v0.34 (GEL-848), and not only after the last one: waiting client
frames and queued live frames take turns. The sequence above stays in one
piece, so live events of a new topic never come before its `ok`. Subscribes
of one server that have all arrived (at most 16) share one access check from
v0.34 (GEL-999); each still gets its own answer or `err`, in order. A `resync`
still waits for the answers of the subscribes sent before it, except those
the frame budget holds back.

For a DM subscribe (`s == c == dmId`) steps 4–5 are sent too, keyed by the
DM id: `{"op":"p","s":dmId,"snap":[…]}` and `{"op":"sig","t":"r","s":dmId,"snap":[]}`
(`conn.rs:418,460-464`; `mark_dm` instead of `bind_server`).

If the subscribe fails with a server error (Redis/DB, not an access denial),
the server drops the topic again and answers `{"op":"err","e":"internal"}`
**without** `s`/`c` (`conn.rs:144-147,345-352`). The web client ignores it; the
topic stays in the desired set and is re-sent on the next reconnect/resync.
Every server frame is its own WebSocket text message; batches are written as
consecutive frames, never as a JSON array (`conn.rs:695-713`).

### 2.3 Sequence numbers, epochs, resume

- Every topic has its own monotonically increasing `n` (u64, starts at 1; head 0 = nothing published yet) and an **epoch** `ep` (UUID, created when the Redis key is first used; a Redis flush/restart makes a new epoch) — `event_log.rs:14-42`.
- Fresh subscribe (no `n`): no history replay (`plan_catch_up(None)` → nothing); REST owns history. Reply is just `ok` with the head — `protocol.rs:708-719`.
- Resume (`n` given): `protocol.rs:711-745`, `event_log.rs:160-193`:

| Condition | Server sends |
|---|---|
| `ep` given and ≠ current epoch | `gap` (with new `ep`) then `ok` |
| `n > head` | `gap` then `ok` |
| `n == head` | `ok` only |
| buffer holds exactly `n+1..=head` | those `e` frames (ascending) then `ok` |
| any seq missing from the buffer | `gap` then `ok` |

- A socket's `n` may skip values: an event for one user's eyes only (v0.13, GEL-21: an edit kept for its author under a block, §4.2) is left out for everyone else, live and on resume, and does not rewrite the earlier replay entries of its message. Clients accept any `n` above their cursor, so a skip is no gap — `conn.rs` (`take_batch`, `subscribe`), `protocol.rs` (`ServerFrame::for_user`).
- Live delivery: if a live event's `ep` differs from the epoch the socket last saw for that topic, the server first sends `{"op":"gap","s","c","ep":<new>}` then the event — `hub/fanout.rs:238-246`.
- Redis Pub/Sub reconnect on the server → `{"op":"resync"}` to every socket (catch-up and epochs cleared) — `hub/fanout.rs:54-62`.

Client cursor rules (`web/src/ws/client.ts:467-597`, `protocol.ts:169-196`):

| Frame | Client action |
|---|---|
| `ok` | if `ep` differs from known cursor epoch → mark gap (new epoch). If a gap is pending: gap.ep = ep, gap.cursor = max(gap.cursor, n), headKnown = true, try finish gap. Else set cursor `{ep, n}` if no cursor, or `n` larger, or cursor had no `ep`. |
| `e` | if `ep` differs → mark gap (headKnown=true). Accept iff `n > cursor` (`nextCursor`); after an epoch change with unknown gap cursor, accept and take `n`. Update cursor (or gap cursor). Dispatch to event listeners **only if accepted** (dedupe). |
| `gap` | mark gap for topic (ep = frame.ep or old), and set gap.cursor = undefined (head may be below cursor). Triggers REST recovery (§6.4). |
| `resync` | `resyncVersion++`; for every desired topic: mark gap and **re-send subscribe** with current cursor; fire resync listeners (forces DM/server list rediscovery). A voice join still unanswered went to a server without its Redis, which answers `internal` without a channel: it is sent again 0 to 1 s later at random, or right before the next frame that needs the seat (v0.34, GEL-1105). |

A gap is "finished" (cursor replaced by gap cursor+epoch) only after REST
recovery succeeded **and** the head is known (`completeGap` + `finishGap`,
`client.ts:134-162`). Until then the old cursor stays.

`forgetTopic(key)` drops the topic from the desired set (sends `u`) and deletes its cursor/gap (`client.ts:185-191`).
`resetSession()` (logout/account switch) clears desired topics, cursors, gaps, DM discoveries and stops the socket (`client.ts:343-355`).

### 2.4 `setTopics` diff

`web/src/ws/client.ts:357-386`: replace the desired set; if a socket exists,
send `u` for each removed key and `s` (with resume cursor) for each added key.
Unchanged keys send nothing. Duplicate keys collapse (first wins).

---

## 3. Gateway — server → client frames (`ServerFrame`)

Source: `backend/api/src/gateway/protocol.rs:427-520`; web decode accepts exactly
these ops and drops anything else (`web/src/ws/protocol.ts:139-167`).

| op | Exact JSON shape (omitted keys shown in [brackets]) | Notes | Ref |
|---|---|---|---|
| `h` | `{"op":"h"}` | heartbeat, reply `h` | `protocol.rs:434-435,858-861` |
| `ok` | `{"op":"ok","s":"<uuid>",["c":"<uuid>",]"n":4,["ep":"<uuid>",]["v":"0.15.0"]}` | subscribe ack with head seq. `ep` is always present from the subscribe path. `v` (v0.15, GEL-283) is the server's version, so a socket that comes back after an upgrade learns of it; older servers omit it. | `protocol.rs:436-444,550-557` |
| `e` | `{"op":"e","t":"c","s":"<uuid>",["c":"<uuid>",]"n":7,["ep":"<uuid>",]["i":"<uuid>",]["d":{…},]["r":123]}` | sequenced event, see §4. Key order on the wire: `op,t,s,c,n,ep,i,d,r` | `protocol.rs:445-460,537-548` |
| `gap` | `{"op":"gap","s":"<uuid>",["ep":"<uuid>",]["c":"<uuid>"]}` | resume impossible / epoch changed → refetch via REST | `protocol.rs:461-468` |
| `resync` | `{"op":"resync"}` | resubscribe everything, rediscover lists | `protocol.rs:430-431` |
| `dm` | `{"op":"dm","c":"<dmChannelId>"}` | a DM involving this account appeared (new DM / first message); verify via REST then subscribe. From v0.10 also sent when the peer's account was deleted and the DM channel with it: the REST check then answers `404` and the DM leaves the list | `protocol.rs:432-433`, `delivery.rs:193-204` |
| `sig` | `{"op":"sig","t":"j","s":"<srv>",["c":"<chan>",]["u":"<user>",]["k":"a",]["on":true,]["m":false,]["d":false,]["snap":[…],]["replay":true,]["w":["<owner>",…],]["seat":4,]["r":"bw"]}` | voice presence, see §5 | `protocol.rs:469-489` |
| `err` | `{"op":"err","e":"not_found",["r":"channel_full",]["s":"<uuid>",]["c":"<uuid>"]}` | see §3.1. `r` (v0.25, GEL-158) says why, where `e` alone does not | `protocol.rs:490-497` |
| `p` | update `{"op":"p","s":"<srv>","u":"<user>","st":"o"}`; snapshot `{"op":"p","s":"<srv>","snap":[{"u":"<user>","st":"i"},…]}` | `st` ∈ `o` online, `i` idle, `d` do not disturb (#590; servers before v0.14.1 send it only to sockets opened with `caps=dnd`, see §1.1), `x` offline. A client should count a letter it does not know as `o` | `protocol.rs:96-129,498-508,829-844` |
| `y` | `{"op":"y","s":"<srv>","c":"<chan>","u":"<user>","on":true[,"st":1]}` | typing; delivered only to sockets subscribed to channel topic `c`. `st` (v0.23, GEL-81): the typist's style, `1` pulse, `2` still; absent for the default dots, on a stop and from older servers; an unknown value is the default | `protocol.rs:509-511`, `hub/fanout.rs:206-221` |
| `pin` | `{"op":"pin","s":"<srv-or-dm>","c":"<chan>","m":"<message>","on":true}` | v0.24 (GEL-116): message `m` was pinned in `c`, or with `on: false` its pin was taken away → refetch `GET /api/channels/{c}/pins` if `c` is open. To the subscribers of channel topic `c`, for DMs `s == c`. It has no `n` and is not replayed: refetch also after a gap, a `resync` and a new connection, and when a pinned message is edited or deleted. A sender-only message (GEL-21) sends none. Older clients ignore it | `protocol.rs` (`ServerFrame::Pin`, `LiveFrame::Pin`), `messages/pins.rs` |
| `vst` | `{"op":"vst","s":"<srv>","c":"<voiceChan>"[,"text":"Raid 🎮"]}` | v0.25 (GEL-162): the status of voice channel `c` is now `text`, without it none. To the sockets that get `c`'s `sig` frames | `fanout.rs` (`deliver_voice`) |
| `lp` | `{"op":"lp","s":"<srv>","c":"<voiceChan>","u":"<owner>"[,"n":1766000000000]}` | v0.26 (GEL-222): the Live of `u` in `c` has a new preview image, or without `n` none any more (§5.2.6). To the sockets that get `c`'s `sig` frames; not replayed. Older clients ignore it | `fanout.rs` (`deliver_voice`) |
| `wb`, `wbc` | §6.7 | v0.32 (GEL-284): a change of the whiteboard, someone's cursor on it. Only to sockets that opened the board; not replayed | `whiteboard.rs` |
| `ns` | `{"op":"ns"}` | notification settings changed on some device, or (v0.21, GEL-203) the default level of one of the account's servers changed → refetch them and the unread rows | `protocol.rs:512-515` |
| `ds` | `{"op":"ds"}` | v0.32 (GEL-244): the account changed how messages are shown on some device (`PUT /api/me/display-settings`) → refetch `GET /api/me/display-settings`. Older clients ignore it | `protocol.rs` (`ServerFrame::DisplaySettings`) |
| `rd` | `{"op":"rd","d":[ReadSync,…]}` | read positions moved on another device | `protocol.rs:516-534` |
| `pm` | `{"op":"pm","m":"dnd","u":"2026-11-15T18:30:00Z"}` | the account's manual presence (#590) changed on some device (`PUT /api/me/presence`) or ran out → show `m` (`auto` \| `idle` \| `dnd` \| `invisible`) until `u` (absent: until changed). Servers older than v0.11 never send it; older clients ignore it | `protocol.rs` (`ServerFrame::PresenceMode`, `UserFrame::PresenceMode`), `presence.rs` |
| `lc` | `{"op":"lc","l":"en"}` | the account's language changed (`PUT /api/me/locale`) → switch to `l` (`de` \| `en`) and keep it as the device's cached language. Servers older than v0.10 never send it; older clients ignore it | `protocol.rs` (`ServerFrame::Locale`, `UserFrame::Locale`), `profile.rs` (`put_locale`) |
| `tf` | `{"op":"tf","f":"h12"}` | the account's time format changed (`PUT /api/me/locale`) → write times of day on that clock: `auto` (as the language does), `h12` or `h23` | `protocol.rs` (`ServerFrame::TimeFormat`, `UserFrame::TimeFormat`), `profile.rs` (`put_locale`) |
| `pf` | `{"op":"pf","p":ProfileSummary[,"u":"2026-12-21T23:00:00Z"]}` | v0.28 (GEL-278): someone this account shares a DM with changed their profile → patch their rows. v0.29 (GEL-102): also when a friendship with someone who shows their card only to friends began or ended, so `p` is whole or reduced now → also read a profile that is open again (`GET /api/users/{id}`), as after a `k:"m"` event. v0.29 (GEL-106): also when an operator turned the badge on their card on or off. v0.29 (GEL-111): also to the account's own sockets after its own change on any device or the end of its status; only then with `u`, when the status ends (`null`: never, or no status) → take over name, picture and status with that end. Not replayed: read `GET /api/me` again after a reconnect | `protocol.rs` (`ServerFrame::Profile`, `UserFrame::Profile`), `profile.rs` (`publish_changed`) |
| `jn` | `{"op":"jn","s":"<srv>"}` | v0.10: this account is now a member of server `s`, because its request to join was accepted (protocol-rest-auth §4.7) → refetch the server list and show "Du bist jetzt Mitglied von {name}." | `protocol.rs` (`ServerFrame::Joined`, `UserFrame::Joined`), `directory/requests.rs` (`accept`) |
| `ra` | `{"op":"ra","s":"<srv>"}` | v0.30 (GEL-160): this account accepted the rules of `s` on some device (protocol-rest-auth §4.3) → `needs_rules: false`, without a refetch | `protocol.rs` (`ServerFrame::RulesAccepted`), `servers/rules.rs` (`accept`) |
| `ca` | `{"op":"ca","s":"<srv>"[,"c":"<chan>"]}` | v0.32 (GEL-264): this account confirmed on some device the content notice of the channel `c`, or without `c` that of the server `s` itself (protocol-rest-auth §4.3a) → take `c` out of `channel_notices`, or `adult_notice: false`, and refetch the read states for `content_hidden`. Older clients ignore it | `protocol.rs` (`ServerFrame::ContentAcknowledged`), `servers/content_warning.rs` |
| `jd` | `{"op":"jd","s":"<srv>","n":"Ruderverein"[,"i":"/api/server-icons/…"],"u":"2026-12-29T10:00:00Z"}` | v0.30 (GEL-150): this account's request to join server `s`, named `n` with the icon `i`, was declined; it may ask again from `u` on → read the listings and the own requests (`GET /api/users/me/join-requests`) again and notify. It does not say who declined. Whoever was banned meanwhile gets none. Older clients ignore it, older servers never send it | `protocol.rs` (`ServerFrame::JoinDeclined`, `UserFrame::JoinDeclined`), `directory/own.rs` (`declined`) |
| `jq` | `{"op":"jq","s":"<srv>","n":3[,"w":{"n":1,"u":<Person>}]}` | v0.10: server `s` now has `n` pending requests to join. Only to the owner and the members holding `moderate_members`, after a new request, a withdrawal, an accept or a decline → set the queue's count badge and refetch the queue if it is open. v0.30 (GEL-146): also when a request ends because its person joined another way, was banned or deleted their account, to everyone who answers when that may have changed (a role, the owner, a join, an unblocked server), and once per server the account answers for when a socket opens (`n` may be 0), so the counts of before a reconnect are gone. `w` announces requests that came in since the last notice: `w.n` how many, `w.u` who asked when it is one person (`{id, name, username, avatar_url}`, with a chosen name style); whoever blocks that person gets no `w`. A server's first request comes with `w` at once, the ones after it together, at most one notice in five minutes → notify as the account's settings for the server say. Older clients ignore `w`, older servers never send it | `protocol.rs` (`ServerFrame::JoinRequests`, `UserFrame::JoinRequests`), `directory/requests.rs` (`publish_queue`) |
| `fl` | `{"op":"fl","s":"<srv>","n":2}` | v0.20 (GEL-136): server `s` now has `n` open flagged messages. Only to its flag moderators (the owner and the members holding `moderate_members` or `manage_messages`) who can see the flag's channel, after a new flag and after a flag is marked done; `n` counts only the flags in channels the recipient can see → set the count badge of "Gemeldete Nachrichten" and refetch `GET /api/servers/{id}/flags` if it is open | `protocol.rs` (`ServerFrame::Flags`, `UserFrame::Flags`), `servers/flags.rs` (`publish_count`) |
| `rh` | `{"op":"rh","n":{"id":"<uuid>","target_kind":"message","target_name":"Ali","created_at":"<ts>"}}` | v0.20 (GEL-136): one of this account's reports or flags was handled; `n` is the new `ReportNotice` (protocol-rest-auth §4.5) → add it to the notices and show a toast. Only to the reporter | `protocol.rs` (`ServerFrame::ReportHandled`, `UserFrame::ReportHandled`), `operator/report_notices.rs` (`announce`) |
| `fr` | `{"op":"fr"}` | v0.11 (#563): friends or friend requests of this account changed (a new, accepted, declined or withdrawn request, a removed friend) → refetch `GET /api/friends` | `protocol.rs` (`ServerFrame::Friends`, `UserFrame::Friends`), `friends/mod.rs` (`announce`) |
| `mr` | `{"op":"mr"}` | v0.11: the incoming message requests of this account changed (a first message, an accept, a decline) → refetch `GET /api/dms/requests` | `protocol.rs` (`ServerFrame::MessageRequests`), `dms/mod.rs`, `messages/mod.rs` |
| `bl` | `{"op":"bl"}` | v0.11 (#565): this account blocked or unblocked someone, on any device → refetch `GET /api/users/me/blocks` and `GET /api/dms` (their `blocked`). Only to the blocker | `protocol.rs` (`ServerFrame::Blocks`, `UserFrame::Blocks`), `blocks/mod.rs` |
| `nn` | `{"op":"nn"}` | v0.28 (GEL-313): this account's private nicknames changed (one was set or removed, on any device) → refetch `GET /api/me/nicknames`. Only to the account's own sockets; the person named is not told. Older clients ignore it | `protocol.rs` (`ServerFrame::Nicknames`, `UserFrame::Nicknames`), `nicknames.rs` |
| `pv` | `{"op":"pv"}` | v0.28 (GEL-320): whom this account takes message and friend requests from, or (v0.29, GEL-102) who sees its whole card, changed on any device → refetch `GET /api/privacy` (protocol-rest-auth §5.6). Only to the account's own sockets. Older clients ignore it | `protocol.rs` (`ServerFrame::Privacy`, `UserFrame::Privacy`), `privacy.rs` |
| `th` | `{"op":"th","n":7}` | GEL-220: this account's themes were saved on some device; `n` is the new `revision` → refetch `GET /api/me/themes/v2`, unless the client already holds that revision. A client with a save of its own on the way looks again once it ends. Not replayed: after a (re)connect or `resync` the clients read the themes again. Only to the account's own sockets. Older clients ignore it | `protocol.rs` (`ServerFrame::Themes`, `UserFrame::Themes`), `themes.rs` |
| `so` | `{"op":"so"}` | v0.31 (GEL-189, GEL-192): the account arranged its servers anew on some device, their order or their folders → refetch `GET /api/servers`. Only to the account's own sockets, and only when something changed. Older clients ignore it | `protocol.rs` (`ServerFrame::Rail`, `UserFrame::Rail`), `servers/rail.rs` |
| `sc` | `{"op":"sc"}` | v0.23 (GEL-96): this account's scheduled messages changed (one was added, edited, deleted, sent or failed) → refetch `GET /api/me/scheduled`. Older clients ignore it | `protocol.rs` (`ServerFrame::Scheduled`, `UserFrame::Scheduled`), `messages/scheduled.rs` |
| `bm` | `{"op":"bm"[,"n":{"id":"<uuid>","message":"<message>","channel":"<chan>"[,"server":"<srv>"][,"voice_chat":true],"from":Author,"excerpt":"…","at":ts}]}` | v0.24 (GEL-120): this account's saved messages changed → refetch `GET /api/me/bookmarks/marks`, and the list if it is open. With `n` a reminder is due: announce it as a direct message, also for the conversation in front; a click opens the message. `from` wrote the message, `excerpt` is in the account's language and empty behind a content notice the account has not confirmed (v0.32, GEL-264), `voice_chat` says that the channel is a voice channel. Each notice is sent once and not replayed: a client that missed it finds the bookmark `due`. Older clients ignore it | `protocol.rs` (`ServerFrame::Bookmarks`, `UserFrame::Bookmarks`), `messages/bookmarks.rs` |
| `po` | `{"op":"po","s":"<srv>","c":"<forum>","p":"<post>"[,"x":true]}` | v0.32 (GEL-272): post `p` of forum `c` is new or changed: its title, tags, first message, state or number of replies, or a thumbnail of its files is ready → refetch `GET /api/posts/{p}` or the list. To the subscribers of the forum's and of the post's topic. With `x` it was deleted, and it goes to every socket with a topic of the server whose account sees the forum. Not replayed: refetch also after a gap, a `resync` and a new connection | `protocol.rs` (`ServerFrame::Post`), `live.rs` (`publish_post`) |
| `fp` | `{"op":"fp"}` | v0.32: the posts this account follows changed on some device, or one it follows is active again after 30 quiet days → refetch `GET /api/messages/unread` and subscribe the topics of its posts | `protocol.rs` (`UserFrame::FollowedPosts`), `forums/posts.rs` |
| `mp` | `{"op":"mp","s":"<srv>","c":"<forum>","t":"<title>","d":Message,"p":true}` | v0.32: a message this account is to hear of in a post whose topic its clients do not have: one that names it personally in a post it does not follow, or the reply that wakes a followed post after 30 quiet days. `d.channel_id` is the post, and `d` leaves out what it answers. `p` (v0.33, always sent): the message names the account personally, by `<@id>`, a role it holds or as a reply to it → notify as for a mention. With `false` it is a reply in a followed post, and `d.mentions` still lists the account for `@here`, which counts only without `suppress_everyone`. Not replayed; a mention is in `GET /api/me/mentions` | `protocol.rs` (`PostMention`), `forums/posts.rs` |
| `nf` | `{"op":"nf","front":["<chan>"],"native":true}` | v0.15 (GEL-125): who announces this account's messages. `front`: the conversations its clients show in front (from their `f` with `c`), `native`: a client with `n:true` is connected. Sent to every socket of the account when that changes, and to a socket right after it connects while either is set; a socket that hears none has the empty state. A client shows no system notification for a conversation in `front`, and a browser tab none while `native` is true: the native app announces | `protocol.rs` (`ServerFrame::Notifiers`, `UserFrame::Notifiers`), `live.rs` (`set_notifier`, `publish_notifiers`), `conn.rs` |
| `vr` | `{"op":"vr","s":"<srv>","c":"<chan>"[,"to":"<chan>"][,"r":"afk"]}` | v0.20 (GEL-145): a moderator took this socket's seat in `c`; the server dropped it already. Without `to`: disconnected → end the call without `l`, notice "A moderator disconnected you from {channel}". With `to`: moved → end the call without `l` and send `j` for `to` at once, keeping the own mute and deafen. With `r` `"afk"` (v0.25, GEL-198) the server moved the user for inactivity (§5.2.4): the notice is "You were moved to {channel} for inactivity." and the client is idle at once; a v0.24 client shows the moderator's notice. With `r` `"call_closed"` (v0.32, GEL-322) the call of a DM or group is closed to the user (§5.2.6). Only to the sockets that held the seat. Older clients ignore it | `protocol.rs` (`ServerFrame::VoiceRemoved`), `hub/fanout.rs`, `servers/voice_moderation.rs` |
| `rg` | `{"op":"rg","s":"<srv>","c":"<chan>"[,"n":{"id":"<uuid>","at":ts,"u":{"id","name","avatar_url"}[,"q":true]}]}` | v0.25 (GEL-202): `u` rings this account into the voice channel `c` (§5.2.3): show the notice for two minutes. `q`: no sound and no system notification. `id` and `at` are those of its push. Without `n` the ring was answered on some device: take its notice down. Older clients ignore it | `protocol.rs` (`ServerFrame::Ring`, `UserFrame::Ring`), `servers/ring.rs` |
| `cr` | `{"op":"cr","c":"<conv>"[,"n":{"id":"<uuid>","at":ts,"u":{"id","name","avatar_url"}[,"q":true]}]}` | v0.32 (GEL-322): `u` calls this account in the DM or group `c` (§5.2.6): ring for at most 30 s from the receipt. `q`: no sound and no system notification. Without `n` the ring is over: answered on some device, or the call ended. Older clients ignore it | `protocol.rs` (`ServerFrame::CallRing`, `UserFrame::CallRing`), `dms/calls.rs` |
| `cs` | `{"op":"cs","c":"<conv>","left":<ms>,"people":{"<user>":"ringing"\|"declined"\|"limited"}}` | v0.32 (GEL-322): to who started the call in `c`: whom it rings, complete each time. `left`: how long it still rings; whoever is `ringing` after that did not answer. `limited`: not rung, because the same caller rang them within two minutes. Older clients ignore it | `protocol.rs` (`ServerFrame::CallStatus`, `UserFrame::CallStatus`), `dms/calls.rs` |
| `ev` | `{"op":"ev","n":{"id":"<uuid>","k":"started","event":"<uuid>","server":"<srv>","channel":"<voiceChan>","title":"…","server_name":"…","voice":"Sofa","starts_at":ts,"at":ts[,"q":true]}}` | v0.32 (GEL-280): an event this account is going to `started`, `moved` (`starts_at` is the new start) or was `cancelled` (protocol-rest-auth §4.9). Announce it; at the start with the way into the voice channel. `q`: only the popup, no sound and no system notification. `id` is that of its push. Not to bots (`bot-api.md`) | `protocol.rs` (`ServerFrame::EventNews`, `UserFrame::EventNews`), `servers/events.rs` |

`ns`, `ds`, `rd`, `lc`, `pm`, `jn`, `ra`, `ca`, `jd`, `jq`, `fl`, `rh`, `fr`, `mr`, `bl`, `nn`, `pv`, `th`, `so`, `sc`, `bm`, `nf`, `rg`, `cr`, `cs`, `ev` (§1.1), `fp`, `mp`, `dm`, `resync` go to every socket of the account regardless of subscriptions (`hub.rs:659-665`, `hub/fanout.rs:123-161`). `jn`, `ra`, `ca`, `jd` and `jq` are best effort: they are not replayed (v0.30: the count is sent again when a socket opens, a missed `w` is not), `n` is read after the change commits (two quick changes can both carry the final count), and a client that missed one catches up on its next REST read. Servers older than v0.10 never send them; `fr`, `mr` and `bl` are best effort the same way and come from v0.11 on. `fl` and `rh` (v0.20) are best effort the same way: `fl` carries the count read after the commit, and a missed `rh` shows up in `GET /api/report-notices`.

### 3.1 Error codes on `/ws`

| `e` | `s`/`c` present | Cause | Client reaction (web) | Ref |
|---|---|---|---|---|
| `bad_request` | none, or s+c for sig | unparseable frame, >16 KiB, sig missing fields/`t:"r"`, sig `p/u/m/d` without a seat in that room, `sa` without `s` published, non-voice channel join | if it matches a pending voice join → abort join (§7.3) | `conn.rs:115,333`, `signal.rs:45-47,121-128,188-196,217-221` |
| `internal` | none | server error handling a frame | ignore | `conn.rs:144-147` |
| `not_found` | s, c? | subscribe/typing/sig on unknown/foreign server/channel; also sent when a membership recheck drops access to server `s` | pending voice join → abort | `conn.rs:388-408`, `hub.rs:772` |
| `forbidden` | s, c | sig join without `join_voice` permission; sig `p` with `k:"s"`/`"sa"` without `go_live`, `k:"a"` without `speak` or where the room's "who speaks" list (`send_role_ids`) leaves the member out or while a moderator muted them (§5.2.1), `k:"v"` without `camera` (v0.19, GEL-84, GEL-92) | join abort, or Live refused (§7.3) | `signal.rs:198-232` |
| `forbidden` with `"r":"channel_full"` | s, c | v0.25 (GEL-158): sig join to a voice channel at its `user_limit` (§5.2). The code is `forbidden` because clients end a join only on codes they know | join abort with "Dieser Kanal ist voll." | `signal.rs` (`reject`) |
| `forbidden` with `"r":"rules_not_accepted"` | s, c | v0.30 (GEL-160): sig join, or sig `p`, while the caller has not accepted the rules of `s` (protocol-rest-auth §4.3); not for the channel they sit in. The code is `forbidden` for the same reason | join abort with "Akzeptiere die Regeln, um mitzumachen.", or the source refused | `signal.rs` (`reject`) |
| any code with `"r":"voice_status"` | s, c | v0.25 (GEL-162): a `vst` was refused, the seat is not concerned: `forbidden` (neither in the channel nor, to clear, `manage_channels` or `moderate_members`), `bad_request` (more than one line or 100 characters, no voice channel), `rate_limited` (§5.2.2), `not_found` | a notice; check `r` before the code, which would otherwise end a pending join | `signal.rs` (`refusal`) |
| `conflict` or `rate_limited` with `"r":"voice_seat"` | s, c | v0.25 (GEL-205): a `sig` `seat` was refused, being in the call is not concerned: someone sits there, or the person changed seats ten times in a minute (§5.2.4) | `conflict`: nothing, the roster shows who was faster; else a notice. Check `r` before the code | `signal.rs` (`take_seat`) |
| `kicked` | s | this account was kicked from server `s` | leave server (§6.3) | `hub.rs:475-515`, `moderation.rs:83` |
| `banned` | s | banned from server `s` | leave server (§6.3) | `moderation.rs:120` |
| `timed_out` | s, c | v0.20 (GEL-113): sig join, or sig `p`, while the caller has a timeout in `s` (REST answers `403 timed_out` with `until`). | join abort with "Du hast eine Auszeit bis {Zeit}.", or the source refused | `signal.rs` (`reject`) |
| `waiting_period` | s, c | v0.20 (GEL-157): sig join, or sig `p`, while the caller waits as a new member of `s` (REST answers `403 waiting_period` with `until`). | join abort with the waiting sentence, or the source refused | `signal.rs` (`reject`) |
| `server_blocked` | s, c? | v0.10: an operator blocked server `s`. Sent to every member's sockets when the block happens (with `s` only; voice seats in `s` are ended), and in reply to a subscribe, typing or sig on `s` while it stays blocked (with `c` when the frame named one) | leave voice on `s`, toast, leave the view like `kicked`, but keep the server in the list as blocked (§6.3) | `operator/servers.rs` (`block`), `conn.rs` (`subscribe`, typing), `signal.rs` (`reject`), `hub.rs` (`reconcile_access`) |

A block that another API process made reaches this one's sockets through the access recheck, which then sends `server_blocked` instead of `not_found`. Unblocking sends nothing; the server's `blocked` flag is `false` again on the next `GET /api/servers`, and subscribing works again.

Leaving a server voluntarily also sends `err` `not_found` with `s` (`servers/mod.rs:407`); deleting a server sends `err` `not_found` with `s` to every member's sockets (`servers/mod.rs:368`). The reason reaches the socket via `revoke_server` → `hub.rs:515` (`{"op":"err","e":<reason>,"s":S}`, never with `c`).

### 3.2 `ReadSync` (element of `rd.d`)

`backend/api/src/gateway/protocol.rs:522-534`; web type `web/src/ws/protocol.ts:105-116`.

| key | type | notes |
|---|---|---|
| `channel_id` | uuid | text channel or DM id |
| `server_id` | uuid \| `null` | `null` for DMs |
| `read_message_id` | uuid \| `null` | |
| `read_at` | RFC 3339 \| `null` | |
| `read_order` | i64 \| `null` | `created_order` of the read message |
| `membership_at` | RFC 3339 | always present from the current server |
| `latest_order` | i64 \| `null` | |
| `unread_count` | i64 | |
| `mention_count` | i64 | |
| `content_hidden` | bool | v0.32 (GEL-264), protocol-rest-auth §7 |

Apply forward-only (`web/src/messages/readState.ts:280-330`): compare by
`membership_at` (newer wins), then `read_order`, then `latest_order`; for rows
without orders compare `read_at`. Never move a cached read position backwards.

---

## 4. Sequenced events (`op:"e"`)

### 4.1 Envelope

| key | type | meaning |
|---|---|---|
| `t` | `"c"` \| `"e"` \| `"d"` | create / edit / delete (`protocol.rs:131-150`) |
| `s` | uuid | server id; for DM events the DM channel id (`messages/mod.rs:735-740`) |
| `c` | uuid, optional | channel id; **absent** = server-level event |
| `n` | u64 | per-topic sequence |
| `ep` | uuid | topic epoch |
| `i` | uuid, optional | entity id (message id; for server-level: user id) |
| `d` | object, optional | payload |
| `r` | i64, optional | durable DB revision (`gateway_revision_seq`); present on message events |

### 4.2 Event kinds actually published

| Trigger (REST) | Topic | `t` | `i` | `d` | `r` | Ref |
|---|---|---|---|---|---|---|
| message sent (incl. GIF) | channel | `c` | message id | full `Message` (4.3), incl. `nonce` of the sender's attempt | = `d.revision` | `messages/mod.rs:358-361,564-589` |
| message edited | channel | `e` | message id | full `Message` | yes | `messages/mod.rs:488-491` |
| message edited in a DM by the one blocked, of a message the blocker has seen (v0.13, GEL-21) | channel | `e` | message id | full `Message` as its author reads it | yes | **only to the author's sockets**; the blocker gets no event and keeps the text they saw, also after an unblock. `messages/mod.rs` (`own_edit`) |
| reaction added/removed | channel | `e` | message id | full `Message` with new `reactions` | yes | `messages/reactions.rs:145-148` |
| poll vote given or taken back (v0.23, GEL-90) | channel | `e` | message id | full `Message` with new `poll` counts | yes | `messages/polls.rs` |
| poll ended, by its time or early (v0.23) | channel | `e`, then `c` | poll's id, then the line's | full `Message` with `poll.ended_at`, then the line with `system` | yes | `messages/polls.rs` (`close`) |
| link previews resolved after send (background job) | channel | `e` | message id | full `Message` with `previews` | yes | `messages/mod.rs:720` |
| previews removed by the author (`DELETE /api/messages/{id}/previews`) | channel | `e` | message id | full `Message` without `previews` (key omitted) | yes | `messages/mod.rs:641-659` |
| message deleted | channel | `d` | message id | omitted | yes | `messages/mod.rs:542-556` |
| member kicked | server | `d` | kicked user id | `{"k":"k"}` | omitted | `servers/moderation.rs:256-276` |
| member banned | server | `d` | banned user id | `{"k":"b"}` | omitted | same |
| access changed: roles, role assignments, `member_permissions`, a channel's `limited`, `role_ids`, `member_ids`, `send_limited` or `send_role_ids`; v0.20: a timeout, the waiting period settings (GEL-157), a pause of joins paused or resumed; v0.31: a channel or category moved (GEL-174) | server | `e` | omitted | `{"k":"a"}` | omitted | `servers/access.rs` |
| member deleted their account (`DELETE /api/me`, v0.10) | server | `d` | the deleted user's id | `{"k":"x"}` | omitted | `servers/moderation.rs` (`after_removal_with`, reason `deleted`) |
| ownership transferred (`POST /api/servers/{id}/transfer`, v0.10) | server | `e` | omitted | `{"k":"o","owner_id":"<new owner>"}` | omitted | `servers/mod.rs` (`transfer_server`) |
| member joined: invite, open listing, accepted join request (v0.12, #621) | server | `c` | the new member's user id | `{"k":"j","member":<Member>}`: the row `GET /api/servers/{id}` lists in `members` (role `member`) | omitted | `servers/mod.rs` (`publish_joined`) |
| member left on their own (`POST /api/servers/{id}/leave`, v0.12, GEL-22) | server | `c` | the leaving member's user id | `{"k":"l"}` | omitted | `servers/mod.rs` (`publish_left`) |
| an event of the server was created, changed, cancelled or marked, started, or lost its creator (v0.32, GEL-280) | server | `e` | omitted | `{"k":"ev"}` → read `GET /api/servers/{id}/events` again. It says nothing about the event, as not every member sees each. Not to bots (`bot-api.md`) | omitted | `servers/events.rs` |

There are **no** gateway events for channel create/rename/delete, server
rename, member changes other than kick, ban, a deleted account (`{"k":"x"}`),
ownership (`{"k":"o"}`), access (`{"k":"a"}`: refetch
the server detail and the server list), joins (`{"k":"j"}`) and a member
leaving on their own (`{"k":"l"}`), or for profile changes. Those surfaces refresh via REST refetch on reconnect/gap (§6.4) or the
user's own mutations. (Gap: a native client cannot see another user's
channel/server edits live; the web client cannot either.)

Delivery is via a transactional outbox (`gateway/delivery.rs`), serialized per
channel, retried every 1 s on Redis failure; a duplicate revision is never
republished (`event_log.rs:24-27`). Events may arrive before or after the
REST response of the same write.

### 4.3 `Message` payload (`d` of `c`/`e`)

Rust: `backend/api/src/messages/mod.rs:64-108`; TS: `web/src/messages/types.ts:5-200`.

| key | type | notes |
|---|---|---|
| `id` | uuid | |
| `channel_id` | uuid | |
| `author` | `{id: uuid, name: string, avatar_url: string\|null}` | |
| `content` | string | empty for a GIF alone or files alone. As this socket's user reads it: the author of a message they edited for themselves under a block (v0.13, GEL-21) reads their own text on every event of it, everyone else the shared one; `edited_at`, the alt texts and `previews` (only those of links in the text read) likewise |
| `created_at` | RFC 3339 (µs precision) | |
| `edited_at` | RFC 3339 \| `null` | |
| `revision` | i64 | |
| `created_order` | i64 | immutable insert order |
| `attachments` | `[{id, filename, content_type, size, voice?: {duration_ms, waveform}}]` | `voice`: a voice message (v0.23, protocol-rest-auth §9.1b) |
| `reactions` | `[{emoji: string, user_ids: [uuid]}]` | |
| `gif` | omitted or `{provider, slug, title, width, height, url, still: string\|null}` | |
| `poll` | omitted or `{answers: [{text, votes}], multiple, voters, ends_at, ended_at, [mine: [int]]}` (v0.23, GEL-90) | counts only, never who voted. `mine` is there on the sockets of the person whose request the event is, and on every event replayed by a resume; **where it is missing, keep the `mine` you have** |
| `system` | omitted or `{kind, params}` (v0.23, GEL-90) | a line the server wrote, see protocol-rest-auth.md §6.5 |
| `mentions` | `[uuid]` | as this socket's user may see them: an invisible member `@here` reached is in it only for themselves (messages sent from v0.13 on, GEL-43; older ones keep everyone `@here` reached) |
| `mention_everyone` | bool | |
| `reply` | omitted or `{id, deleted, [author:{id,name}], [excerpt], [has_attachment:true], [voice_ms: int], [has_gif:true], [has_poll:true], [joined:true]}`; deleted original = `{id, deleted:true}` | `excerpt` as this socket's user reads it: the quoted message's author reads their own text of it (v0.13, GEL-21) |
| `forward` | omitted or `{created_at, [origin: {[server_id], channel_id, [channel_name], [channel_starter_key], message_id}]}` (v0.24, GEL-151) | the message is a copy of another one. `origin` as this socket's user may see it: one event has it for one person and not for another, who does not see the original's conversation |
| `previews` | omitted when empty; `[{url, kind?, title?, description?, site_name?, image?:{url,width,height,animated?}, more_images?:[{url,width,height}], author?, published_on?, theme_color?, youtube_id?, spoiler?}]` | image urls always `/api/previews/…`; `more_images` (at most 3), `author`, `published_on` (`YYYY-MM-DD`) and `theme_color` (`#rrggbb`) since v0.24 (GEL-124); `kind` (`"image"`, `"video"`, `"audio"`, GEL-159) absent = a page card; `animated` only when true, as `spoiler` (the link is in `||…||`, v0.24, GEL-112) |
| `nonce` | omitted or uuid | only on create response + its event: the sender swaps its pending `tmp:<nonce>` row |

Client hardening (keep it): the web normalises lists defensively —
`attachments`, `reactions`, `previews` that are not arrays become `[]`
("cjson turns `[]` into `{}`", `web/src/messages/types.ts:144-147`), and if
`r` is present it overrides `d.revision` (`web/src/messages/queries.ts:984-988`).

### 4.4 Applying events (web semantics to copy)

`web/src/ws/useRealtime.ts:330-358`, `web/src/messages/queries.ts:859-1008`, `web/src/messages/pages.ts:36-133`:

| Event | Action |
|---|---|
| `e` with `c`, `t:"d"`, `i` | remove row `i` from the channel's cached pages; update reply previews in other rows that quote it to `{id, deleted:true}` |
| `e` with `c`, `t:"c"` | if row exists: keep the newer (`newerMessage`); else insert into the page whose start ≤ message (chronological by `created_at` incl. sub-ms fraction, then `id`), or the newest page — **unless** that newest-loaded page `has_more` newer (then skip; paging will fetch). Then `confirmEcho` swaps a pending row with `nonce`. |
| `e` with `c`, `t:"e"` | replace row with `newerMessage(old,new)`; refresh reply previews quoting it |
| `newerMessage` | higher `revision` wins; if equal/absent, later `edited_at ?? created_at` wins |
| `e` without `c`, `t:"d"`, `i` == me | server removed me: `d.k == "b"` → banned else kicked → §6.3 |
| `e` without `c`, `t:"d"`, `i` ≠ me | drop member `i` from that server's member list |
| `e` without `c`, `t:"d"`, `i` ≠ me, `d.k == "x"` (v0.10) | as above, and also drop `i`'s messages from every cached page of that server's channels: the account is deleted and its messages follow in the background, without per-message `t:"d"` events |
| `e` without `c`, `t:"c"`, `d.k == "j"` (v0.12) | add `d.member` to that server's cached member list, at its end; when `i` is listed already (a replay), replace that row; ignore it when `i` == me or `d.member.user_id` ≠ `i` |
| `e` without `c`, `t:"c"`, `d.k == "l"` (v0.12) | drop member `i` from that server's member list and presence; ignore it when `i` == me (never a "removed" notice). It is not `t:"d"` on purpose: older clients read a server `t:"d"` for their own id as kicked. Ignore any other server `t:"c"` kind |
| `e` without `c`, `t:"e"`, `d.k == "o"` (v0.10) | refetch that server's list entry and detail: `owner_id` and the caller's `role`/`permissions` changed |

---

## 5. Voice presence (`op:"sig"`)

### 5.1 Kinds

`backend/api/src/gateway/protocol.rs:152-236`:

| `t` | meaning | C→S fields | S→C fields |
|---|---|---|---|
| `j` | join voice channel | `s, c` | `s, c, u, m?, d?, seat?` |
| `l` | leave | `s, c` | `s, c, u` |
| `p` | publish track | `s, c, k` | `s, c, u, k` |
| `u` | unpublish track | `s, c, k` | `s, c, u, k` |
| `m` | mute flag | `s, c, on` | `s, c, u, on` |
| `d` | deafen flag | `s, c, on` | `s, c, u, on` |
| `r` | occupancy snapshot (server only; seats and calls in channels hidden from the user are left out) | — (→ `bad_request`) | `s, snap, calls` |
| `w` | watch someone's Live (#521) | `s, c, o, on, k?` | `s, c, u, w` |
| `sm` | muted for everyone by a moderator (v0.20, GEL-145) | — (→ `bad_request`) | `s, c, u, on` |
| `sd` | deafened for everyone by a moderator (v0.20, GEL-145) | — (→ `bad_request`) | `s, c, u, on` |
| `seat` | take a seat of the room view (v0.25, GEL-205) | `s, c, seat` | `s, c, u, seat` |
| `q` | what limits the own Live (v0.26, GEL-226, §5.2.7) | `s, c, r?` | `s, c, u, r?` |

Track kinds `k` (`protocol.rs:187-222`): `a` microphone, `v` camera, `s` screen
(= "Live"; several per channel), `sa` screen audio (requires `s` published by
the same seat; unpublishing `s` also removes `sa`).

`VoiceEntry` (snapshot row, `protocol.rs`): `{"u":"<user>","c":"<chan>"[,"m":true][,"d":true][,"s":true][,"ls":<ms>][,"v":true][,"seat":<n>]}` — `m/d/s/v` omitted when false; `s` here means "is live (publishes a screen)", not the server. `ls` (v0.15, GEL-109), only with `s`: when that Live began, in ms since the Unix epoch by the API's clock (the earliest of the user's seats in that channel). Clients that do not know it ignore it. `v` (v0.25, GEL-165): the user publishes a camera there. `seat` (v0.25, GEL-205): §5.2.4. Rows list the Lives first, by `ls`, then everyone else, each by user id; the replay frames a join sends (§5.2) come in the same order. A client orders the Lives of a snapshot by `ls`, ties by user id.

`CallEntry` (`calls` of the snapshot, v0.25, GEL-162): `{"c":"<chan>"[,"since":<ms>][,"status":"<text>"]}`, one per occupied channel, `[]` without any. `since`: when the call began, in ms since the Unix epoch by Redis' clock; left out when Redis lost it, and the client then shows no duration. `status`: the channel's status line.

### 5.2 Server behaviour

| Client sends | Checks | Server emits | Ref |
|---|---|---|---|
| `j` | member of `s` with `JoinVoice`; `c` is a voice channel of `s` | (a) to **this socket only**, before anything else: for each other occupant `{"op":"sig","t":"j","s","c","u":<other>[,"m":true][,"d":true]}` followed by one `{"op":"sig","t":"p",…,"k":<kind>}` per published kind and one `{"op":"sig","t":"w",…,"w":[…]}` with the owners they watch (also `[]`), all with `"replay":true`; (b) to everyone in the server audience **and** this socket: `{"op":"sig","t":"j","s","c","u":<me>,"m":<bool>,"d":<bool>}` (explicit booleans; aggregated over all of the user's seats in that channel) | `signal.rs:73-92`, `leases.rs:216-294`, `leases.rs:64-98` |
| `j` to a channel with a `user_limit` (v0.25, GEL-158) | fewer people in `c` than the limit, or the user is in `c` already on any device, or they hold `moderate_members` (administrators and the owner do) | as above; otherwise `forbidden` with `r: "channel_full"`, and a seat elsewhere stays. The count and the seat are one Redis step. A person counts once on however many devices. A lost socket and a moderator's move into `c` hold the person's place for one seat lease (5 s). Lowering the limit removes nobody. The limit does not apply to the AFK channel (§5.2.4) | `leases.rs` (`take_seat`, `hold_place`) |
| `j` while seated elsewhere on the same socket | — | old seat is dropped first (other channel gets `l` or flag/pub deltas) | `leases.rs:224-240` |
| `l` | still `JoinVoice` member and `c` still a voice channel of `s` (else `forbidden`/`not_found`/`bad_request` with `s`,`c`); seat exists in that room on this socket, else `bad_request` | `l` if the user has no seat left in `c`; otherwise `m`, `d` and `u` deltas for kinds no other seat still publishes, then the recomputed `w` set | `signal.rs:94-104`, `leases.rs:83-86` |
| `p` | seat in room; `s`/`sa` need `go_live`, `a` needs `speak`, the room's "who speaks" list (v0.19, GEL-92) and no moderator's mute (§5.2.1), `v` needs `camera` (v0.19, GEL-84) (`forbidden`); `sa` needs `s` (`bad_request`) | `p` (only if now published) | `signal.rs:131-162`, `leases.rs:403-464` |
| `u` | seat in room | `u` for each kind no longer published by any of the user's seats (`s` also removes `sa`) | same |
| `m on` | seat in room | `m` with aggregated `on` (AND over the user's seats) | `leases.rs:338-401` |
| `d on=true` | seat in room | `d` then `m` (deafen implies mute) | same, `leases.rs:87-88` |
| `d on=false` | seat in room | `d` only (mute unchanged) | same |
| `w` | seat in room (same checks as `l`, so a room hidden by roles is `not_found`); `o` and `on` present, `k` is `s` or absent, `o` is not the sender, else `bad_request`; at most 64 owners per seat (the media `WATCH_LIMIT`), the 65th → `bad_request`. No `go_live` check, and the owner need not be live or in the room: the watch is an intent that outlives a restarted Live. The clients end it themselves when the Live ends (GEL-454), so the next Live asks again; after a (re)join they end the watches whose owner the replay before their own `j` does not show live, unless that picture still arrives | `{"op":"sig","t":"w","s","c","u":<me>,"w":[…]}`: the complete, sorted union of owners over all of the user's seats in `c`; `[]` means none. Idempotent; a frame that changes nothing publishes nothing | `signal.rs` `watch`, `leases.rs` `set_voice_watch` |

Audience for broadcast `sig`: sockets that subscribed any topic of server `s`, plus sockets holding a seat in `c` (`hub/fanout.rs:190-203`, `hub.rs:668-677`).

The per-occupant replay frames sent to a joiner carry `"replay":true`
(`ServerFrame::sig` copies it); live frames omit it. A client older than that
field saw none, so it treated sig `j` frames that arrive between sending `j`
and receiving its own `j` as existing occupants.

Watch state (`t:"w"`) lives on the gateway seat (`SeatRecord.w`), next to the
publications. The media service keeps its own grants and still enforces them;
the gateway only announces the intent. A client drops a leaving user's watches
on `l`. The snapshot `t:"r"` carries no watches. Clients that do not send `w`
do not count as watchers; old clients ignore the frame (web: the
`applyVoiceSig` default; native: `SigKind::Unknown`). A seat whose lease
expires without a leave (its API process died) publishes nothing; while the
same user keeps another seat in that channel, clients keep the expired seat's
owners in that user's set until their next `w` or leave.

Seats are 5 s leases renewed by the socket's 1 s security tick (`conn.rs:275-320`).
If the gateway socket dies the seat expires ≤ 5 s later and others see `l`
(or flag deltas). A socket that closes drops its seats at once; while the
user keeps another seat in that channel, its `u` for `s` and `sa` waits one
lease and is not sent if one of the user's seats publishes the kind again by
then (GEL-493). After reconnect the client must send `j` again (§7.4).

### 5.2.1 Moderator mute, deafen, disconnect and move (v0.20, GEL-145)

A member with `moderate_members` acts over REST on a member ranked below them
(the kick rule): `POST /api/servers/{id}/voice/disconnect` `{user_id}`,
`POST /api/servers/{id}/voice/move` `{user_id, channel_id}`,
`POST /api/servers/{id}/voice/mute` `{user_id, muted?, deafened?}` →
`{muted, deafened}`, and `GET /api/servers/{id}/voice/destinations?user_id=`
→ `{channel_ids}` (voice channels the caller sees and the target may join).
Each writes `member.voice_*` audit entries.

Mute and deafen are stored per server (`server_voice_mutes`) and outlive the
call. The seat carries them (`SeatRecord.sm/sd`): the snapshot row and every
`j`, replayed or live, add `"sm":true` / `"sd":true` when set, and a change
publishes `{"op":"sig","t":"sm"|"sd","s","c","u","on":<bool>}` to the
broadcast audience. A joining socket that is muted or deafened by a moderator
also gets its own `sm`/`sd` with `on:true` after the replay. Between API
processes the change travels on the account channel as
`{"op":"vf","s","f":{"muted","deafened"}}` and a removal as
`{"op":"vr","s","c"[,"to"]}`; sockets never see `vf`.

Enforcement is in the media path: the ticket's `a` ("may speak") is false
while muted and its `h` ("may hear", absent = yes) false while deafened. The
SFU refuses a muted peer's microphone at `produce` with `forbidden`, as the
gateway refuses its `sig p k:"a"`, and creates no microphone or screen-audio
consumer for a peer whose `h` is false. Every change, disconnect and move
rotates the member's media generation after the commit, so the open media
peer ends and the client's rebuilt seat gets a ticket with the new state. A
moderator deafen does not mute.

### 5.2.2 The call: its start and its status (v0.25, GEL-162)

Redis keeps one hash per occupied channel (`gb:voice:call:{c}`, for two seat
leases after the last renewal): `since` and `status`. A new seat in an empty
channel begins a call, the last leave or move ends it, and both go with it. A
lost socket holds its place for one lease: if the person is back by then the
call goes on, while someone else's join begins a new one. Renewing a seat
never begins a call, so a start Redis lost stays unknown. Nothing is stored in
the database or the audit log, and nobody is notified.

`vst` sets the status for anyone with a seat in `c`, on any device, or clears
it. From outside, `manage_channels` or `moderate_members` may only clear it.
A channel takes 5 changes a minute; clearing and the text it has already do not
count. The text is one line of plain text: clients show no links, mentions or
formatting in it. A change is sent as `vst` at once; `since` and `status` also
come with every `r` snapshot, so a client that just saw a channel fill learns
the start with the next one. A client drops a channel's call when its roster
of the channel is empty.

### 5.2.3 Ringing a member into the call (v0.25, GEL-202)

Whoever sits in a voice channel may ring a member who may join it and is not
in it; a timed-out caller may not. `/api/channels/{id}/ring`:

| Call | Answer |
|---|---|
| `GET` | `200 {"members":[{"user_id"[,"retry_after"]}]}`: whom the caller may ring. `retry_after`: rung less than two minutes ago, the seconds until the next ring |
| `POST {"user_id"}` | `204`; `429 rate_limited` with `retry_after` (one ring per caller and person in two minutes, ten people per caller in ten minutes); `403` without a seat, in a timeout, or for someone who may not join or whom the caller blocked |
| `DELETE` | the one rung answers, by joining or not: `204` while a ring of the last hour is open, which then goes on all their devices; else `404` |

The one rung gets `rg`, and a push (kind "Voice", kept for two minutes) when
no page is in front. On do not disturb or with the server muted `rg` has `q`
and there is no push. A ring to someone who blocked the caller, and the sixth
ring to one person in ten minutes, answer `204` and reach nobody. Rings are
not stored and not in the audit log.

The push leads to `/s/{server}/c/{channel}#ring`. The page asks `DELETE` and
joins the call only on `204`, so a link with `#ring` from elsewhere joins
nothing.

### 5.2.4 The AFK channel (v0.25, GEL-198)

A server may have an AFK channel (`afk_channel_id`) and a time
(`afk_timeout_s`; `PATCH /api/servers/{id}`, protocol-rest-auth §4.1).
`backend/api/src/servers/afk.rs` looks every 15 s for members in the server's
other voice channels who had no input and did not speak for that long, and
moves them there like a moderator's move, with `r: "afk"` on the `vr`.

- **Who is idle.** The clients report it in `a` of their `p` frames. A report
  from any device of the account counts. The time starts again with a join.
  `sig` frames do not count as activity, because a client also sends them
  without its user.
- **Who stays.** Whoever is live or has the camera on, and whoever may not
  join the AFK channel. Watching a Live does not count.
- **In the AFK channel** nobody speaks, the owner and moderators included: the
  ticket's `a` is false, `sig p k:"a"` answers `forbidden`, the seat stays
  muted, and `m` with `on:false` changes nothing. This is not a moderator's
  mute (`sm`) and ends with the seat. The channel has no user limit, does not
  keep anyone online, and sends no "call started" push.
- Nobody is moved back. The moves are not in the audit log; the setting is.
- Each API process looks at the seats of its own sockets. A Redis claim
  (`gb:voice:afk:<server>:<user>`, 10 s) lets one of them move the person.
- Choosing another AFK channel ends the open media peers in it and in the one
  before. Deleting the channel clears the setting.

### 5.2.5 Seats of the room view (v0.25, GEL-205)

Everyone in a voice channel has a seat, numbered from 0 to 23: the first twelve
around the table, the rest in a second row (ui-voice §3.5). Joining takes the
lowest free one. All devices of a person share it. It
is free again with their last device, and after a lost connection once the
lease (5 s) is over. When all 24 are taken a person has none until one is
free. Seats live in Redis only (`gb:voice:places:{c}`).

`{"op":"sig","t":"seat","s","c","seat":4}` moves the sender to a free seat;
only being in the channel is needed, and nobody moves someone else. The
broadcast audience gets the same frame with `u`. Of two who ask at once the
first wins and the other gets `conflict` (§3.1). A person changes seats at
most ten times a minute; asking for the own seat does nothing and is not
counted. Out of range, or not in `c`: `bad_request`.

`seat` is on each snapshot row and each `j`, replayed or live, and is left out
for someone without one.


### 5.2.6 Calls in DMs and groups (v0.32, GEL-322)

A DM or group is a voice channel of its own: `s` and `c` of every `sig` frame
are the conversation's id, and so is the channel of its media ticket. `j`,
`l`, `p`, `u`, `m`, `d`, `w` and the roster work as in a server. There are no
permissions, moderation, user limit, AFK channel, seats of the room view
(`seat` is refused) or status (`vst`): every member may speak, turn the camera
on and go live. `calls[].since` of the roster is the start of the call.

`j` with `"ring":true` starts the call and rings the others. A client sends
`ring` only for a press on "Anrufen". Without it, `j` joins the running call,
also after a lost connection, and never starts one. `ring` in a running call
joins it and rings nobody.

A refused `j` is `{"op":"err","e":…[,"r":…],"s","c"}`; none is worth a retry:

| `e` | `r` | Cause |
|---|---|---|
| `not_found` | — | not a member |
| `forbidden` | — | a message request |
| `forbidden` | `call_over` | no call runs, and `j` had no `ring` |
| `forbidden` | `call_unavailable` | the other person of the DM blocks the caller, or is not available |
| `forbidden` | `blocked` | the caller blocks the other person of the DM |
| `forbidden` | `peer_deleted` | the other person's account is deleted |

- **Ringing** lasts 30 s, once per call. The ones rung get `cr` and a push
  (kind "Voice", kept for 30 s, `/d/{id}#ring`). On do not disturb, or with
  the conversation muted or its level "nothing", `cr` has `q` and there is no
  push. A caller rings the same person at most once in two minutes.
- **Answer:** `POST /api/dms/{id}/call/answer {"accept":bool}`. `204` stops
  the ring on all devices of the person, and with `accept` the client then
  sends `j`. `404`: no ring is open, so the client joins nothing. A page
  opened by the push asks the same first.
- **Blocks:** in a DM a block refuses the call in both directions and ends a
  running one. In a group it refuses nothing, but neither rings the other;
  the caller sees no answer.
- **Closed:** a block in the DM, or leaving the group, ends the person's open
  media at once (their media generation changes), and their socket gets `vr`
  with `r: "call_closed"`.
- **End:** the call ends with its last seat. A seat lost with its connection
  holds the call for 30 s. The conversation then gets a line
  (protocol-rest-auth §6.5).

### 5.2.6 Preview images of Lives (v0.26, GEL-222)

Whoever is live may send a still picture of their screen, which the members
who may join the channel see without joining. `/api/channels/{id}/live-preview`:

| Call | Answer |
|---|---|
| `PUT` with the JPEG as the body | `204`. At most 640×640 pixels (`400`) and 100 KiB (`413`), checked on the bytes; `403` without a running Live of the caller in the channel; `429` with `retry_after` less than ten seconds after their last one |
| `DELETE` | the caller's own picture goes: `204`, also without one |
| `GET …/{user}` | `200 image/jpeg`, `cache-control: private, no-store`. It needs what joining needs, channel access and `join_voice`, on every request; everyone else, and a Live without a picture, gets `404` |

Redis keeps the newest picture only (`gb:voice:preview:{c}:{u}`), for 120 s
after it came. It goes at once with the Live: ended, the call left, the
connection lost or `go_live` taken away. A new Live starts without one.

`lp` says that there is a new picture (`n`, higher each time) or, after a
`DELETE`, none. It is not sent when a Live ends (`sig` `u` or `l` says so) or
a picture runs out, and not replayed: a client asks for the picture when it is
about to show one, again on each `lp` while it shows it, and shows none older
than 120 s.

The sender sends a picture when the Live starts, then every 60 s, and at once
after its source was switched.

### 5.2.7 What limits a Live (v0.26, GEL-226)

`{"op":"sig","t":"q","s","c","r":"bw"}` says what makes the sender's Live
stutter: `bw` their upload, `cpu` their device, no `r` nothing any more. It
carries no figures. The seat must publish `s`; otherwise, and for another `r`:
`bad_request`. The people in the channel get the same frame with `u`, nobody
else does. Of two devices that are live `cpu` goes before `bw`. A frame that
changes nothing publishes nothing. It shares the limit of every `sig` frame.

The limit lives on the seat in Redis (`q`) and is nowhere else. Every `p` and
`u` of the Live starts over without one, for the server and for clients, so a
client says it again after it announces its Live anew. A joiner gets `q` in the
replay after the owner's `p`; the snapshot does not carry it.

Clients send a change at most every 5 s.

### 5.3 Client-side roster (server-wide occupancy)

`web/src/voice/roster.ts:218-268`, wired in `web/src/ws/useLive.ts:20-46` (file line numbers):

| Frame | Store update |
|---|---|
| `t:"r"` | replace `byServer[s]` with `{u → {channelId:c, muted:m===true, deafened:d===true}}`; replace `live[s]` with `{c → {u → {s:true, since:ls}}}` for entries with `s:true`, inserted in `ls` order (without `ls` last, ties by user id) so Lives keep the order they began in. `since` tells a Live from the same person's next one (GEL-222); a `p` does not say it, the `r` that follows within a second does |
| `t:"j"` | `byServer[s][u] = {channelId:c, muted: m ?? prev ?? false, deafened: d ?? prev ?? false}` |
| `t:"l"` | if user is shown in another channel than `c`: only drop their live entry in `c`; else delete `byServer[s][u]` and their live entries in `c` and their old channel |
| `t:"m"` | patch `muted = on===true` (only if user present) |
| `t:"d"` | patch `deafened = on===true`; if `on` also `muted = true` |
| `t:"p"`, `k:"s"` | `live[s][c][u].s = true` (insertion order = "went live" order) |
| `t:"u"`, `k:"s"` | remove `live[s][c][u]` |
| `t:"seat"` | `seat` of `u`, if shown in `c`; `r` and `j` set it too, and a `j` without it keeps the one in the same channel |
| `t:"w"` | replace `watches[s][u]` with `w ?? []`; `l` deletes it, `r` drops watchers no longer listed |
| `t:"q"` | ignored by the roster; the call keeps it (§7) |
| other `k` on `p/u` | ignored by the roster (call participants handle them, §7) |

---

## 6. Presence, typing, focus, account frames

### 6.1 Presence

Server: socket status is `o` from the socket's start, `i` after 300 s without
activity (not while the socket sits in a voice channel undeafened) or on
`{"op":"p","st":"i"}`; aggregated per user across sockets;
`x` 5 s after the last socket went (`live.rs`, `Gateway::leave`), so that a
reload or a short reconnect tells nobody (GEL-1080); at once when the session
ended or was revoked, after a kick or ban, and when the server shuts down.
`@here` passes over whoever only waits like that (GEL-1082). When it starts, a socket is announced on every server its account is a member of,
whatever the client subscribes to, and on a DM when it subscribes to it
(GEL-164, `conn.rs:447-479`, `live.rs:707-771`). A join announces an account
that is connected anywhere on the new server at once (`live.rs:776-799`);
leaving, a kick or a ban removes it there. After a Redis restart a socket is
announced again before it gets `resync` (`conn.rs:400-404`). Broadcast as
`{"op":"p","s","u","st"}` to each server the user is announced in. Snapshot
per subscribe (§2.2 step 4); entries with missing keys come back as `x`
(`live.rs:843-979`).

Manual mode (#590, `backend/api/src/presence.rs`): the account's
`presence_mode` is applied on top of the sockets' aggregate before anyone
else sees it: `idle` → always `i`, `dnd` → `d`, `invisible` → treated as
offline (no frame, left out of snapshots and the friend list, and no `x`
when its last socket closes; `@here` still reaches the account, which alone
sees itself among the message's `mentions`). Sockets
only ever send `o`/`i`. The account's own sockets get the
mode itself as `pm` and show it instead of what the server reports (an
invisible account shows "Unsichtbar", not offline). While `invisible` the
server drops the account's typing starts, and the client does not send
them. While `dnd` the server sends no Web Push and the client plays no
message sounds and shows no toasts or system notifications; unread badges
stay. A mode with an end is automatic at once when it passes (its Redis copy
expires with it); a sweep every 15 s clears the record and sends `p` (what
the mode hid, worked out from the cleared mode) and `pm`. After a Redis
restart the record's mode is put back before a socket connects or
subscribes again (a marker key `p:mc:<user>` that goes with the copy keeps
that to about one database read per account; while it is still `pending`,
other sockets of the account check too, so none announces itself first).

Blocks (v0.28, GEL-316, `backend/api/src/blocks/mod.rs`): the sockets of
someone that A blocks read A as offline. A `p` frame about A arrives with
`st:"x"`, and presence snapshots leave A out (`ServerFrame::for_user`). Each socket reads
whom its account is blocked by when it opens. A block or an unblock sends that socket A's
`p` on each server and DM A is announced on, and A's `pf`, also without a
shared DM, so the change shows at once. Nothing is hidden from A, and voice
(`sig`) is unchanged.

Reduced cards (v0.29, GEL-102): a `pf` frame and a `profile` or `member` row
in a server event carry no `status_text`, `status_emoji`, `accent_color` or
`tag`
for a socket whose account does not read the person's whole card
(protocol-rest-auth §5.7: a block, or a card for friends only). The server
reads that from the database as it sends the frame, live or replayed
(`ServerFrame::card_owner`, `reduce_card`); when it cannot, the socket ends
and nothing goes out.

Client (`web/src/ws/idlePresence.ts`, `web/src/ws/useLive.ts`; native:
`desktop/client/src/presence.rs`):

| Constant | Value |
|---|---|
| `CLIENT_IDLE_MS` | 300 000 (5 min) |
| `BROWSER_IDLE_MS` (web only) | 900 000 (15 min) |
| `PRESENCE_PULSE_MS` | 10 000 |
| `ONLINE_PULSE_MS` (native: `CALL_PULSE`) | 60 000 |
| activity events | `pointerdown`, `keydown`, `mousemove` (not visibility) |

- On sign-in and on each activity event: if idle → send `{"op":"p","st":"o"}`; else send it at most every 10 s. Re-arm a timer that sends `{"op":"p","st":"i"}` once: 5 min in the native app, 15 min in the web (GEL-105; a browser tab cannot see input in other programs).
- In a voice channel other than the AFK channel and not deafened (#566): never send `i`; send `{"op":"p","st":"o"}` at once if idle, then every 60 s, and within 10 s after input or speech (GEL-198). Leaving or deafening re-arms the timer from that moment.
- Native app only: input anywhere on the computer counts as activity (system idle time read every 30 s: Windows `GetLastInputInfo`, Wayland `ext-idle-notify-v1`, X11 MIT-SCREEN-SAVER, GNOME `org.gnome.Mutter.IdleMonitor`; without one, window input only). `f` (in front) still follows window input alone.
- Web only (GEL-105): input in one tab counts for every tab of the account in that browser (`BroadcastChannel` `gelabber:input:<user>`, at most one message per 10 s; `web/src/ws/inputShare.ts`). A tab that hears another tab's input re-arms its timer and sends `o` only if it was idle. While online without own input the web repeats `o` every 60 s, so the server's own 5 min timer (`API_WS_IDLE_MS`) does not mark the socket idle first.
- Web only, opt-in (Settings → Benachrichtigungen → Abwesend; `web/src/presence/systemIdle.ts`): where the browser has `IdleDetector` and the user allowed it on a click, its `userState` decides instead of the timer: `idle` (5 min threshold) sends `i`, `active` sends `o` if idle. Without the permission it falls back to the 15 min timer.
- Store `byServer[s][u] = st`; `x` deletes the key. Snapshot replaces the server's map (dropping `x`). Unknown user ⇒ `x`.
- Member list groups (`live.ts:157-177`): order `o` "Online" (with `d`), `i` "Abwesend", `x` "Offline"; each sorted by `name.localeCompare(b, "de")`; empty groups hidden.
- Wire form: `sendPresence("o", true)` sends `{"op":"p","st":"o","a":true}` (`client.ts`). Frames while the socket is closed are dropped; input they would have reported goes out as `a` with the next frame.
- On every open the clients first send `p` with their present `st` and `a` (GEL-198), before subscribing and before joining the call again. A new socket becomes `o` on the server with its first subscribe (`announce_servers`), so a client that is idle says so.

### 6.2 Typing

Client (`web/src/ws/live.ts:20-23,79-150`, `web/src/ws/useLive.ts:135-183`):

| Constant | Value |
|---|---|
| `TYPING_TTL_MS` | 6 000 — remote typing entry expires `now + 6000` after the last `on:true` |
| `TYPING_REFRESH_MS` | 3 000 — while typing, re-send `on:true` every 3 s |
| prune tick | 400 ms (`useLive.ts:38`) |
| `TYPING_BAR_PX` | 28 — reserved strip under the message pane |

Send rules: on input change with non-empty text and not yet typing → send
`{"op":"y","s","c","on":true}` and start the 3 s refresh; empty text, message
sent, or channel change → `{"op":"y",…,"on":false}` once (to the channel it
was started in). Receive: `on:true` → `byChannel[c][u] = now+6000`; `on:false`
→ delete. Display excludes the own user and people the user blocks. An
`on:false` may arrive up to 150 ms late: the server holds it for the message
that usually follows and sends both together, the stop first (GEL-1079).

Style (v0.23, GEL-81): the server adds the account's own style
(`users.typing_style`, `GET`/`PUT /api/me/typing-style`) to each `on:true` as
`st`; a client does not send it. While one person types their style is drawn,
with several the default. With "Reduce motion" every style stands still at
full opacity. The same dots stand in a DM's row of the DM list
(`DmRowTyping` in `web/src/components/DmSidebar.tsx`; native
`screens/shell/dm_sidebar.rs`), from the events of the listed DMs that both
clients get anyway.

Strings (`live.ts:145-150`), German verbatim:
- 1: `"{name} tippt…"`
- 2: `"{a} und {b} tippen…"`
- ≥3: `"{a}, {b} und {n-2} weitere tippen…"`
- unknown member id → name `"Jemand"` (`web/src/components/TypingBar.tsx:28`)
- 0 typers → empty string, bar keeps its 28 px height (no relayout).

Typing bar visual (`web/src/components/TypingBar.tsx:31-46`, `web/src/components/chat.css:1810-1852`):

| Property | Value |
|---|---|
| height | 28 px fixed (`TYPING_BAR_PX`, inline style), `flex-shrink: 0` |
| layout | flex row, `align-items: center`, gap 7 px |
| padding | `0 22px`; at viewport width ≤ 800 px `padding-inline: 18px` (1280 / 1600 px: 22 px) |
| text | 12 px, weight inherited (400), font `"Gelabber Inter"`, colour `--lr-muted` = dark `#a4abb1`, light `#5c646b`; single line, truncated with ellipsis (`truncate`) |
| dots | shown only when ≥1 typer; inline-flex, gap 3 px; three 4×4 px circles (`border-radius: 50%`), fill `currentColor` (= muted) |
| dot animation (`typingDots.css`; native `widgets/typing.rs`) | "dots": `typing-dots-bounce` 1.2 s infinite ease-in-out; delays 0 / 0.15 s / 0.3 s; keyframes 0 %/60 %/100 % opacity 0.35, translateY 0; 30 % opacity 1, translateY −2 px. "pulse": all three together, 1.6 s, opacity 0.3 → 1 at 50 %. "still": none, opacity 1 |

### 6.3 Kicked / banned

`web/src/ws/useRealtime.ts:306-358`. Triggered by
`err` `kicked`/`banned` with `s`, or a server-topic `e` `t:"d"` with `i == me`
(`d.k == "b"` ⇒ banned). Actions in order:
1. If in voice on that server: `leaveVoice()` (sends sig `l`).
2. Toast: banned → `"Du wurdest vom Server gesperrt."`; kicked → `"Du wurdest vom Server entfernt."`
3. If currently viewing that server: navigate to `/` (home) and forget the server's cached data; otherwise just forget it.

`err` `server_blocked` with `s` (v0.10) takes the same steps, except that the
server stays in the server list, marked `blocked: true` (REST `ServerView`),
and opens to the blocked notice instead of its channels.

### 6.4 Recovery after ready / gap / resync / dm

`web/src/ws/useRealtime.ts:31-291` (`attachRealtimeRecovery`):

| Trigger | Effect |
|---|---|
| socket `ready` (every open) | schedule a round with `force`; wait for the subscribes' answers (web, §1.4 step 5), then `random(0, READY_SPREAD_MS=1000)` ms |
| `gap` | schedule a round (no spread wait if none running) |
| `resync` | mark "rediscover" + force round |
| `dm` (`c`) | add `c` to pending DMs, schedule round |

A round: snapshot pending gaps/DMs → cancel in-flight reads → re-fetch:
message histories **only if currently visible** (others stay invalidated and
refetch when opened), and all server/DM lists and details. Queries that fail
with `not_found`/`forbidden` are treated as removed (their topic is forgotten
via `forgetTopic("c:<id>")`). If rediscovering: fetch DM list and server list;
`addTopic({s:dm,c:dm})` for every DM; fetch first history for newly
announced/listed DMs. On success, `completeGap` for each gap in the snapshot
and `completeResync`. Bursts coalesce into one round; a reconnect during the
spread wait joins the waiting round.

Read state has its own recovery on `onCaughtUp` (§1.4 step 5; `messages/readState.ts`):
refresh read state and invalidate contexts.

### 6.5 Focus (`f`)

`web/src/ws/useLive.ts:101-133`, `client.ts:296-301`: in front = page visible
AND not idle (5 min without input). Send `{"op":"f","on":<bool>}` only on
change; re-send `on:true` after each reconnect; send `on:false` on sign-out.
Native equivalent: window focused/visible and user active within 5 min.

From v0.15 (GEL-125) the frame also carries `c`, the conversation shown,
and is sent again when that changes while in front. The native app adds
`n:true` while its message notifications are on, and sends its frame after
every connect, in front or not, so the account hears that it is there. A
claim with `c` or `n` runs out like the focus claim (twice the dead-socket
time without a renewal), and a closed socket gives it up at once.

### 6.6 Connection notice (UI behaviour driven by gateway status)

`web/src/ws/connectionNotice.ts:1-95`, `web/src/components/ConnectionNotice.tsx:11-61`:

| Constant | Value |
|---|---|
| `NOTICE_DELAY_MS` | 3000 — a dropped socket shows "reconnecting" only after 3 s |
| `RESTORED_MS` | 3000 — "restored" stays 3 s |

| State | Text (verbatim) | Icon |
|---|---|---|
| `offline` (OS reports offline; shown at once) | `Keine Verbindung – dein Gerät ist offline` | dot |
| `reconnecting` | `Keine Verbindung – wird wiederhergestellt…` | dot |
| `restored` | `Verbindung wiederhergestellt` | `CheckIcon` (from `components/Icons.tsx`) size 14 px |

Logic: status `idle` → hide. Offline → `offline`. `open` → if a trouble notice
was shown, show `restored` for 3 s, else nothing. `connecting`/`reconnecting`
while online → if already troubled show `reconnecting`, else (only for
`reconnecting`) start the 3 s delay, then show `reconnecting`. Starting that
delay also hides a still-visible `restored` pill at once
(`connectionNotice.ts:78-87`). `connecting` (first connect) never shows a
notice unless the device is offline. Inputs re-evaluated on every gateway
status change and on the OS `online`/`offline` events
(`ConnectionNotice.tsx:17-36`).

Pill visual (`web/src/components/connection.css:3-53`). Values for the
default themes "Gelabber Dunkel" / "Gelabber Hell" (`web/src/theme/defaults.json`,
`themeVariables()` in `web/src/theme/model.ts:295-399`, computed with
`fixContrast` + `derivedColors`):

| Property | Value |
|---|---|
| container | `position: fixed`, `top: 60px` (+ safe-area top, 0 on desktop), left/right inset 16 px, `z-index: 55`, flex, `justify-content: center`, `pointer-events: none`; it overlays the page (header is 52 px, so the pill starts 8 px below it); identical at 1280×800 and 1600×900 |
| pill layout | flex row, `align-items: center`, gap 8 px (`--lr-space-2`), `max-width: 100%`, `white-space: nowrap` (≤ 480 px viewport: `normal`) |
| padding | 6 px top/bottom, 14 px right, 12 px left |
| border | 1 px solid `--lr-border`: dark `#2c3032`, light `#dcd6cc` |
| radius | 999 px (full pill) |
| background | `--lr-elevated`: dark `#252829`, light `#fcfbf9` |
| text colour | `--lr-text`: dark `#eef0ee`, light `#252829`; `restored` uses `--lr-online-text`: dark `#85d69b`, light `#277643` (icon inherits it) |
| shadow | `--lr-shadow-1`: dark `0 8px 24px rgb(0 0 0 / 0.32)`, light `0 8px 24px rgb(60 45 20 / 0.12)` |
| font | `--lr-type-ui` = weight 500, 13 px, line-height 1.35 (17.55 px), `"Gelabber Inter"` (Inter 4.1 variable) |
| dot | 8×8 px circle, `flex-shrink: 0`, fill `--lr-warning`: dark `#d8a657`, light `#a27e44` |
| enter | from opacity 0, translate `0 -6px` to rest, 180 ms `cubic-bezier(0.2, 0.8, 0.2, 1)` (`--lr-dur`, `--lr-ease-enter`); 0 ms under reduced motion. Exit is instant (element removed). The `restored` pill re-enters (new React `key`), the offline→reconnecting swap does not |
| resulting height | 6 + 17.55 + 6 + 2 = ≈ 31.5 px |

### 6.7 The whiteboard (`wb`, `wbc`; v0.32, GEL-284)

Only a socket that opened a server's board gets its frames, so clients before
v0.32 get none. The elements are read and written with REST
(protocol-rest-auth §4.10); how a client keeps its copy is in
ui-whiteboard §4.1.

Client → server:

| Frame | Meaning |
|---|---|
| `{"op":"wb","s":"<srv>","on":true}` | opens the board; every member may. Again after each reconnect and `resync`. |
| `{"op":"wb","s":"<srv>","on":false}` | closes it; so does losing the server or the socket |
| `{"op":"wbc","s":"<srv>","x":12,"y":-40}` | the pointer's place in board units, both from -100000 to 100000. Ignored without the board open |

Server → client:

| Frame | Meaning |
|---|---|
| `{"op":"wb","s","n":7,"on":true}` | the board is open; `n` is its revision now |
| `{"op":"wb","s","n":8,"set":<Element>}` | an element is new, back or changed |
| `{"op":"wb","s","n":9,"del":"<id>"}` | an element is gone |
| `{"op":"wb","s","n":10,"reset":true}` | the board was cleared, or everything of a deleted account left it: read it again |
| `{"op":"wbc","s","u":"<user>","x":12,"y":-40}` | someone's cursor, the own devices' too |
| `{"op":"wbc","s","u":"<user>"}` | it is gone: they closed the board on that device |
| `{"op":"err","e":"not_found"\|"server_blocked","r":"whiteboard","s"}` | the board was not opened. No subscription is concerned |

`n` is the board's revision: each change raises it by one. Frames are sent once
the change is stored; two of them can arrive in the wrong order, and one can be
missing.

**Cursors** are relayed, never stored, and never in the replay log. A person's
go out at most 10 times a second over all their sockets, further ones are
dropped. They have a budget of their own (`WS_CURSOR`, 600/min, burst 10); past
it they cost a token of the frame budget and are dropped. While the account is
invisible (§6.1) none goes out, and none reaches someone the person blocked.

---

## 7. Voice session: gateway + media together (web `voice/session.ts`)

### 7.1 Topics while in a call

`web/src/ws/useGateway.ts:87-99`: while `status == "joined"` the subscribe set
additionally contains `{s: voiceServerId}` and `{s: voiceServerId, c: voiceChannelId}`
so `sig` keeps arriving even outside that server's view.

### 7.2 Join (order of operations)

`web/src/voice/session.ts:1207-1278` then `startPeer` `session.ts:1538-1700`:

1. If already joined elsewhere: local roster vacate + send `{"op":"sig","t":"l","s":old,"c":old}`.
2. Tear down the old media peer. Local state → `status:"joined"`, `connection:"connecting"`, participants `{me:{pubs:[]}}`; mute/deafen carried over only if moving between channels while joined.
3. Optimistically put self into the roster (`applyVoiceJoin`).
4. Send `{"op":"sig","t":"j","s":S,"c":C}`; then, if muted, `{"op":"sig","t":"m","s":S,"c":C,"on":true}`; if deafened, `{"op":"sig","t":"d",…,"on":true}` ("The join frame has no mute fields").
5. `POST /api/channels/{C}/media-ticket` → §8.1.
6. Open media socket at `ws(s)://<host>` + `media_path`; send `{"op":"j","id":1,"tk":"<ticket>","v":4}`.
7. On result: `device.load(routerRtpCapabilities)` → `capabilities` → `transport{direction:"recv"}` → flush queued consumer events (§8.4).
8. `connection = "connected"`, `sourceWatchSupported = true`; re-send `w on:true` for each remembered Live subscription.
9. Microphone: capture, `produce {k:"a",…}` (send transport created lazily: `transport{direction:"send"}`, then `connect` from the SDK's connect event), then gateway `{"op":"sig","t":"p","s":S,"c":C,"k":"a"}`.

Own `j` echo: when the gateway broadcast `j` for my own user id arrives and a
join is pending for that channel → join confirmed: play `joinSelf` sound if
entering a new channel; if this was a re-join after reconnect with live media,
re-announce pubs (§7.4).

### 7.3 Gateway error handling during voice

`web/src/voice/session.ts:497-536`:

| Condition | Action | Message (verbatim) |
|---|---|---|
| pending join and `err` with matching `s`,`c` and `e` ∈ `forbidden`/`not_found`/`bad_request` | stop media, reset voice state to idle, show error | `errorMessage(code)`: forbidden → `Dafür fehlt dir die Berechtigung.`; not_found → `Das gibt es nicht (mehr).`; bad_request → `Da ist etwas schiefgelaufen. Bitte noch einmal versuchen.` (`web/src/auth/rules.ts:369-416`) |
| pending Live (`p k:"s"` sent) and `err forbidden` for that room | keep seat, stop screen capture | `In diesem Server darfst du nicht live gehen.` (`session.ts:142`) |

### 7.4 Gateway reconnect while in a call (`onReady`)

`web/src/voice/session.ts:538-572`: on every gateway `ready` while joined:
clear peer bookkeeping; participants reset to `{me}` (keep remote video
streams if the media socket is still open); re-occupy self in the roster;
mark join pending; send `sig j`, then `m on:true` / `d on:true` if set. If the
media socket is still open, the own `j` echo triggers `reannounceActive`
(`session.ts:1084-1096`): `p a` (if mic sender live), `p v` (camera), `p s` and `p sa` (Live with audio). If the media socket is gone → seat rebuild (§8.6).

### 7.5 In-call frames from the client

| Action | Gateway frames | Ref |
|---|---|---|
| Leave | `{"op":"sig","t":"l","s","c"}` (after local teardown; media `l` sent first) | `session.ts:1280-1308` |
| Toggle mute | `m` with new value; if it also changed deafen, `d` | `session.ts:1313-1339` |
| Toggle deafen | on: `m on:true` (if changed) + `d on:true`; off: `m on:<pre-deafen mute>` (if changed) + `d on:false` | `session.ts:1341-1366` |
| Camera on | media `produce k:"v"` → then `p k:"v"` | `localVideo.ts:543-575` |
| Live (screen) on | media `produce k:"s"` → `p k:"s"`; if audio: `produce k:"sa", parent:<screenProducerId>` → `p k:"sa"` | `localVideo.ts:575-606` |
| Camera/Live off | `u k` (and `u sa` for screen) **first**, then media `closeProducer` | `localVideo.ts:496-540` |
| Media attempt failed but seat kept | `u` for every kind announced in this attempt | `session.ts:1061-1079` |

### 7.6 Incoming `sig` inside the current room

`web/src/voice/session.ts:391-495` (only frames with `s,c` == current room and `u` present):

| `t` | Action |
|---|---|
| `j` (other) | add participant; play `joinOther` unless already a participant; remember `{since: now, muted: m===true}` |
| `j` (me, pending) | join confirmed (see 7.2) |
| `w` (other) | while the own Live runs, `w` is whom they watch now: play `viewerJoin` when this client is newly among them, `viewerLeave` when it no longer is; nothing for a replayed frame, and at most one of the two every `VIEWER_SOUND_GAP_MS = 2000` ms |
| `q` (other) | keep `r` for their Live, or drop it without one; `p`/`u` with `k:"s"` and `l` drop it too. Shown on the picture (ui-voice §4.2) |
| `l` (other) | play `viewerLeave` if they watched the own Live; play `leaveOther` if they were a participant; remove participant (their media tiles stay until their tracks end) |
| `m` (other) | play `muteOther`/`unmuteOther` only if value changed and peer joined ≥ `PEER_SETTLE_MS = 2000` ms ago |
| `p`/`u` | update participant `pubs`; for remote `k:"s"`: `liveStart` on new Live (settled peers only), `liveEnd` when it ends; `u v`/`u s` → forget received video; `u sa` → drop that Live's audio |

---

## 8. Media socket `/media/ws`

### 8.1 Ticket (REST)

`POST /api/channels/{channelId}/media-ticket` — `backend/api/src/media.rs:33-90`.
No request body. Headers (REST CSRF rules, `backend/api/src/csrf.rs:1-60`):
`Cookie: gelabber_session=<tok>; gelabber_csrf=<csrf>` and `X-CSRF-Token: <csrf>`
(the header must equal the `gelabber_csrf` cookie; the value comes from the
`csrf_token` field of the JSON body of `GET /api/auth/session`, login,
register and logout, which rotate it — `backend/api/src/auth/mod.rs:6-7`).
Do not send `Sec-Fetch-Site: cross-site` (refused). Missing/mismatched → REST `csrf_invalid`.
Requires session; server row locked; caller member with `JoinVoice`; channel
kind voice (DM → 404; non-voice → 400 `"Media tickets are for voice channels."`).

Response 200:

```json
{
  "ticket": "abcdefghjkmn",
  "expires_in": 30,
  "media_path": "/media/ws",
  "ice_servers": [
    {"urls": ["stun:stun.example:3478"]},
    {"urls": ["turn:turn.example:3478?transport=udp"], "username": "…", "credential": "…"}
  ]
}
```

| Field | Rule | Ref |
|---|---|---|
| `ticket` | 12 chars from `abcdefghjkmnpqrstuvwxyz23456789` (no 0/o/1/l/i); single use (Redis `GETDEL`) | `backend/shared/src/ticket.rs:7-29`, `media/src/ticket.rs:38-57` |
| `expires_in` | seconds, default 30 | `config.rs:89` |
| `media_path` | always `"/media/ws"` | `media.rs:87` |
| `ice_servers[]` | `{urls:[string], username?, credential?}`; pass as WebRTC ICE servers | `backend/shared/src/ice.rs:16-22` |

The ticket also encodes `g` (may go live) — the SFU refuses `produce` of `s`/`sa` without it (`media/src/sfu/rpc.rs:296-300`).

### 8.2 Connection

| Item | Value | Ref |
|---|---|---|
| URL | `wss://<host>/media/ws` (scheme from app origin) | `web/src/voice/media.ts:191-194` |
| Auth | **no cookie, no Origin check**; first frame `j` with ticket | `media/src/ws.rs:1-7` |
| Protocol version | `v: 4` (`MEDIA_PROTOCOL_VERSION`) | `media/src/protocol.rs:6-7`, `web/src/voice/media.ts:11` |
| Upgrade refused | HTTP 429 (too many pending sockets per client IP, default 16) or 503 (total pending, default 1024), header `Retry-After: 1` | `ws.rs:50-65`, `media/src/config.rs:25-26` |
| Max frame | 256 KiB inbound (server); web drops inbound > 1 MiB | `ws.rs:31,66-68`, `media.ts:227` |
| Join deadline | 10 000 ms from connect (and after each `l`) to complete a join, else server closes | `config.rs:24`, `ws.rs:190-201,228-238` |
| Heartbeat | server sends WS **Ping** every 20 000 ms once joined; must answer **Pong** (auto in most WS libs) | `config.rs:27`, `ws.rs:205-214` |
| Idle timeout | closed if nothing (incl. Pong) received for 60 000 ms | `config.rs:28`, `ws.rs:208-212` |
| Binary frame | answered `{"op":"err","e":"bad_request"}` | `ws.rs:249` |
| Client pre-open queue | web queues up to 64 frames before `open`, else `request_overflow` | `media.ts:238-244` |

### 8.3 Request/response framing

Every client frame carries `"id"` (u32). Rules (`ws.rs:288-337`):
- `id` must be > 0 and strictly greater than the previous id on this socket, else `{"op":"err","id":<id>,"e":"bad_request"}`.
- Success: `{"op":"result","id":<id>,"data":<object>}`.
- Failure: `{"op":"err","id":<id>,"e":"<code>"}`; unsolicited/connection errors have no `id`.
- An `err` may carry `"detail"`, a code that narrows `e` (§8.6). It is absent when there is none. Clients from v0.17 read a `detail` they know as the code and fall back to `e`; clients before v0.17 read only `e`. Example: `{"op":"err","id":1,"e":"unavailable","detail":"room_full"}`.
- Unknown fields are rejected (`deny_unknown_fields`): the frame fails to decode → `err` (with `id` if one was readable) — `protocol.rs:61-62`, `ws.rs:128-138`.
- Before a successful `j`, any other op → `{"op":"err","id":<id>,"e":"unauthorized"}`, and because `unauthorized` is terminal the server **closes the socket** right after (`ws.rs:113-115,330-336`). Never send anything before the `j` result.
- `j` with `v ≠ 4` is answered before the id check: with `id > 0` → `{"op":"err","id":<id>,"e":"update_required"}`, with `id` 0/absent → `{"op":"err","e":"update_required"}`; terminal either way (`ws.rs:296-305`).
- Results and server events are **not ordered** relative to each other (`ws.rs:147-149`): a `consumer` event may overtake the `result` of the RPC that caused it.

Web client: ids start at 1 and increase; at most 64 outstanding; per-request
deadline `MEDIA_REQUEST_DEADLINE_MS = 10 000` → local `request_timeout`
(`web/src/voice/mediaPeer.ts:13-14,69-151`). On teardown it sends a final
`{"op":"l","id":<next>}` without awaiting (`mediaPeer.ts:187-224`).

### 8.4 Client → server ops (`ClientFrame`)

`backend/media/src/protocol.rs:61-164`; web request/result types `web/src/voice/media.ts:19-65`.

| op | Exact request | `data` of result | Server notes | Ref |
|---|---|---|---|---|
| `j` | `{"op":"j","id":1,"tk":"<ticket>","v":4}` | `{"c":"<chan>","u":"<user>","v":4,"generation":"<uuid>","routerRtpCapabilities":{…}}` | `v ≠ 4` → `update_required` (terminal) before the ticket is consumed; bad/used/expired ticket → `unauthorized` (terminal); second `j` → `bad_request`; room at 256 peers → `unavailable` with `detail` `room_full`; user at 8 peers across all rooms → `unavailable` with `detail` `too_many_devices` | `ws.rs:296-364`, `sfu/mod.rs:691-697` |
| `capabilities` | `{"op":"capabilities","id":2,"rtp":<RtpCapabilities>}` | `{"codecs":{"video":["video/vp8",…],"revision":3}}` | once per peer (second → `bad_request`); ≤64 codecs, ≤32 header exts; triggers consumer attach | `rpc.rs:34-53` |
| `transport` | `{"op":"transport","id":3,"direction":"recv"}` (or `"send"`) | `{"id":"<transportId>","iceParameters":{…},"iceCandidates":[…],"dtlsParameters":{…}}` | one per direction (second → `bad_request`); recv creation triggers attach | `rpc.rs:54-100` |
| `connect` | `{"op":"connect","id":4,"transportId":"…","dtls":<DtlsParameters>}` | `{}` | | `rpc.rs:101-117` |
| `restartIce` | `{"op":"restartIce","id":5,"transportId":"…"}` | `{"iceParameters":{…}}` | | `rpc.rs:118-128` |
| `closeTransport` | `{"op":"closeTransport","id":6,"transportId":"…"}` | `{}` | | `rpc.rs:129-132` |
| `produce` | `{"op":"produce","id":7,"k":"a","rtp":<RtpParameters>,"epoch":"<uuid>"[,"parent":"<screenProducerId>"][,"expectedOldProducerId":"…"][,"height":1080][,"paused":false]}` | `{"producerId":"…","epoch":"<uuid>"}` | `k` ∈ `a v s sa`; `epoch` non-nil (capture id); `s`/`sa` need ticket `g` → `forbidden`; `sa` needs `parent` = current `s` producer with same epoch; `expectedOldProducerId` must equal current producer of that kind (replace) else `forbidden`; created paused then resumed unless `paused:true` | `rpc.rs:133-153,281-470` |
| `pauseProducer` | `{"op":"pauseProducer","id":8,"producerId":"…"}` | `{}` | | `rpc.rs:154-159` |
| `resumeProducer` | `{"op":"resumeProducer","id":9,"producerId":"…"}` | `{}` | | `rpc.rs:160-181` |
| `screenMode` | `{"op":"screenMode","id":16,"producerId":"…","sharp":true}` | `{}` | GEL-32: the Live keeps text sharp (`Text scharf halten`). Own `s` producer only, else `forbidden`; a Live that never sent it counts as smooth. Sent right after the screen `produce` when sharp, and on every switch while live. Each viewer that wants the Live sharp (its `viewMode`, else this) is pinned to the full-size stream: every 0.5 s the gateway sets the viewer transport's minimum outgoing bitrate to 110 % of the full-size stream's lowest-frame-rate rate (peak of the last 10 s, 300 kbit/s to 3 Mbit/s per Live), so mediasoup drops frame rate instead of switching streams. A viewer whose consumer score stays ≤ 5 for 10 s is released to mediasoup's own choice for 30 s with a 300 kbit/s floor. Gateways before it answer `err`; clients ignore that | `rpc.rs`, `sfu/sharp.rs` |
| `viewMode` | `{"op":"viewMode","id":17,"u":"<ownerUserId>","sharp":true}` | `{}` | GEL-32: this viewer's own choice for that owner's Live: `true` sharp, `false` smooth, `null` or absent follows the owner's `screenMode`. Kept per seat (≤64 owners, the 65th → `bad_request`), also while not watching; own id or nil → `forbidden`. Clients send it on a change and again after `w` on a new seat. Gateways before it answer `err`; clients ignore that | `rpc.rs`, `sfu/sharp.rs` |
| `closeProducer` | `{"op":"closeProducer","id":10,"producerId":"…"}` | `{}` | idempotent for already retired ids | `rpc.rs:182-196` |
| `consumerReady` | `{"op":"consumerReady","id":11,"consumerId":"…","generation":"<uuid>"}` | `{}` | resumes the consumer; server then emits `consumerState` | `rpc.rs:197-236` |
| `consumerFailed` | `{"op":"consumerFailed","id":12,"consumerId":"…","generation":"<uuid>"}` | `{}` | server removes it and retries attach within a failure budget per producer | `rpc.rs:237-267` |
| `w` | `{"op":"w","id":13,"u":"<ownerUserId>","k":"s","on":true}` | `{}` | watch someone's Live: screen + screen audio consumers are only created for watched owners; ≤64 watches; own id → `forbidden` | `rpc.rs:268-271`, `sfu/attach.rs:336-398`, `sfu/mod.rs:50` |
| `w` with `k:"v"` | `{"op":"w","id":14,"u":"<ownerUserId>","k":"v","on":false}` | `{}` | GEL-180: `on:false` hides that owner's camera from this seat, `on:true` shows it again (the default). Hiding closes a running consumer (`consumerClosed`) and holds for cameras that start later and for owners not in the room yet; showing attaches a new consumer. Nobody else is told, and the gateway's `sig` `w` does not take it. ≤256 hidden owners, apart from the 64 watches, the 257th → `bad_request`; own id → `forbidden`. A new seat hides nobody: clients send it right after every `j`, before `capabilities`, so no hidden camera arrives | `sfu/attach.rs` `show_camera` |
| `l` | `{"op":"l","id":15}` | `{}` | leave room; socket stays, new 10 s join deadline | `rpc.rs:275-278`, `ws.rs:318-321` |
| `?` | `{"op":"?","id":16}` | `err` `bad_request` with its `id` | v0.34 (GEL-1107): a sign of life, asked while the path is in doubt (§8.7). Unknown to every server and refused with no other effect: `id` is not taken as the last one seen, the room is not touched. **A server must keep answering unknown ops this way and never give `?` a meaning**; servers since v0.4 do | `ws.rs` (`parse_frame`), `mediaPeer.ts` (`probe`) |

Mic (`a`) and camera (`v`) are consumed automatically by every other peer; no watch needed. A camera this seat hid (`w` with `k:"v"`) is not.

### 8.5 Server → client events

`backend/media/src/protocol.rs:187-250`:

| op | Exact JSON | Client action (web `mediasoupConnection.ts:990-1200`) |
|---|---|---|
| `result` | `{"op":"result","id":7,"data":{…}}` | resolve pending request |
| `err` | `{"op":"err","id":7,"e":"forbidden"}` / `{"op":"err","e":"gone"}` / `{"op":"err","id":1,"e":"unavailable","detail":"room_full"}` | reject request with `detail` if known, else `e`; or room-level handling (§8.6) |
| `consumer` | `{"op":"consumer","consumerId":"…","producerId":"…","owner":"<uuid>","k":"v","epoch":"<uuid>","generation":"<uuid>"[,"parent":"…"],"kind":"video","rtpParameters":{…},"paused":false}` | validate (`kind` must be `audio` for `a`/`sa`, `video` for `v`/`s`; `sa` needs `parent`); queue until recv transport exists; `recvTransport.consume(...)`; pause locally if `paused`; then `consumerReady`; on failure `consumerFailed` |
| `consumerClosed` | `{"op":"consumerClosed","consumerId":"…","generation":"<uuid>"}` | remove consumer (if generation matches); drop queued events for it |
| `consumerState` | `{"op":"consumerState","consumerId":"…","generation":"<uuid>","paused":true}` | pause/resume local consumer |
| `producerClosed` | `{"op":"producerClosed","producerId":"…","epoch":"<uuid>"}` | close own producer with that id+epoch |
| `codecs` | `{"op":"codecs","video":["video/vp8","video/h264"],"revision":4}` | video codecs every receiver can decode; publisher must use one; higher `revision` wins (may overtake the `capabilities` result) |
| `fullLayer` | `{"op":"fullLayer","producerId":"…","wanted":false}` | own camera, simulcast: no viewer takes its full layer (`false`, repeated every 20 s, holds 60 s) or one does again (`true`); a sender may ignore it and send every layer (`sfu/spare.rs`) |
| `layers` | `{"op":"layers","consumerId":"…","generation":"<uuid>","spatialLayer":2,"temporalLayer":null}` | diagnostics only |

Event queue cap in the web client: 3×1024 queued, 1024 pending consumes; overflow fails the recv side (`mediasoupConnection.ts:1046-1080`).

### 8.6 Media error codes and client reactions

Server codes (`backend/media/src/error.rs:32-43`, `ws.rs:113-115`):

| `e` | Meaning | Terminal (server closes socket) |
|---|---|---|
| `bad_request` | malformed / out-of-order id / protocol misuse | no |
| `forbidden` | not allowed (go-live bit, replace mismatch, watch self) | no |
| `unsupported_codec` | | no |
| `unavailable` | SFU worker/router unavailable; on `j` also a refused seat, narrowed by `detail` | no |
| `unauthorized` | ticket invalid, or access revoked mid-call | **yes** |
| `negotiation_failed` | mediasoup rejected parameters | no |
| `update_required` | client protocol version ≠ 4 | **yes** |
| `gone` | SFU shutting down | **yes** |

`detail` codes (`error.rs`), sent only on the `j` answer beside `e: "unavailable"`. Clients before v0.17 show `unavailable`'s text for both:

| `detail` | Meaning | Web and desktop message (DE / EN) |
|---|---|---|
| `room_full` | the room holds 256 peers | `Dieser Sprachkanal ist voll.` / `This voice channel is full.` |
| `too_many_devices` | the user holds 8 peers across all rooms (tabs, devices) | `Du bist auf zu vielen Geräten in Anrufen.` / `You are in calls on too many devices.` |

A refused first `j` ends the call with that message, as `unavailable` does; during a seat rebuild it schedules the next attempt.

Web reactions to unsolicited errors (`web/src/voice/session.ts:1149-1199`):

| Code | Action | Message (verbatim) |
|---|---|---|
| `ice_failed` | diagnostics only | — |
| `update_required` | leave call | `Bitte Gelabber aktualisieren und den Sprachkanal erneut betreten.` |
| `unauthorized` | leave call | `Bitte melde dich erneut an.` |
| `unavailable` | during rebuild: retry; else retract pubs, `connection:"failed"` | `Kein freier Sprachplatz.` |
| `forbidden` | toast | `Dafür fehlt dir die Berechtigung.` |
| other, before join accepted | leave call with `MediaError(code)` | — |
| other, after join | toast once per connection | `Der Stream konnte nicht verbunden werden. Der Sprachkanal bleibt aktiv.` (`sessionState.ts:433-441`) |

### 8.7 Media recovery constants

| Constant | Value | Ref |
|---|---|---|
| Seat rebuild backoff (`MediaRetry`) | attempt n (0-based): `min(250·2^n, 4000) × (0.8..1.2)` ms → 250, 500, 1000, 2000, 4000, 4000, 4000; after 7 attempts give up. A try that is replaced before it ran does not count. A seat that connected in this call is tried for 180 s instead, at most 1000 ms apart in the first 15 s (v0.34, GEL-1106; web only) | `web/src/voice/mediaPeer.ts:16-43` |
| Give-up message | `Die Sprachverbindung konnte nicht wiederhergestellt werden. Bitte erneut beitreten.`; state `connection:"failed"`, `lostCall {serverId, channelId, channelName ?? "Sprachkanal"}` | `session.ts:886-908,1489-1513` |
| Path in doubt (v0.34, GEL-1107; web only) | the browser reports `online` or another `navigator.connection.type`, the page becomes visible after 2.5 s without a gateway frame, or ICE gets `disconnected` or `failed` → `?` on the media socket. Neither a frame nor media bytes for `MEDIA_PROBE_MS = 3000`, or for twice the newest answer's round trip (at most 10 000) → close the socket, which rebuilds the seat. Received sound or video keeps it. Another event meanwhile asks once more | `mediaPeer.ts` (`probe`) |
| ICE `disconnected` | wait `ICE_DISCONNECTED_RESTART_DELAY_MS = 2000`, then `restartIce` | `session.ts:144,1099-1147` |
| ICE `failed` | `restartIce` immediately | same |
| ICE recovery deadline | `ICE_RECOVERY_DEADLINE_MS = 10 000` after restart → full seat rebuild | `session.ts:146` |
| Media socket close while joined | seat rebuild (new ticket, new socket, new `j`) | `session.ts:1560-1569` |
| Ticket errors retried during rebuild | `network`, `timeout`, `internal`, `rate_limited` (or non-API errors) | `session.ts:1531-1536` |

Voice connection states exposed to UI (`web/src/voice/voiceStore.ts:16-21`):
`status: "idle" | "joined"`, `connection: "idle" | "connecting" | "connected" | "reconnecting" | "failed"`.

---

## 9. Web startup order (to reproduce in native)

`web/src/components/AppShell.tsx:28-57`:

1. User known (session restored via REST `/api/auth/me` or login).
2. `useGatewaySession(userId)` → `gateway.start()` → open `/ws` (status `connecting`). On sign-out/user change: `resetSession()` (`web/src/ws/useGateway.ts:20-33`).
3. `useIdlePresence` → immediately `goActive` → `{"op":"p","st":"o"}` (dropped if the socket is not open yet; harmless) and arm the 5 min idle timer (`useLive.ts:48-90`).
4. `useFocusReport` → `setInFront(visible && !idle)`; remembered and re-sent on open.
5. `AuthenticatedRealtime`: `useAuthenticatedSubscriptions` computes topics = merge(view, notifications, media) and calls `setTopics` (`useGateway.ts:105-166`):
   - view: route server `{s}` + route channel `{s,c}`; or DM route `{s:dm,c:dm}`.
   - notifications: last-visited ("remembered") server `{s}` + every **text** channel `{s,c}` of it + every DM `{s:dm,c:dm}` from `GET` DM list.
   - media: voice server `{s}` + voice channel `{s,c}` while joined.
   - Mounts `useLiveBridge` (presence/typing/sig → stores, 400 ms typing prune) and `useRealtimeBridge` (events, kick/ban, recovery).
   - `useReadBridge` (`rd`), `useNotificationSettingsBridge` (`ns`) and `useDisplaySettingsBridge` (`ds`).
6. Socket opens → subscribes (§1.4) → per topic: replay/gap, `ok`, and with the first topic of each server its presence and voice snapshots (§2.2) → recovery round after 0–1000 ms random wait refetches visible histories and lists.
7. Voice module (`ensureBound`, `session.ts:194-215`) registers `onSig`, `onErr`, `onReady` once.

---

## 10. Gaps / caveats for implementers

- `replay` on sig `j` is never transmitted (§5.2). Distinguish existing occupants by timing (frames received before your own `j` echo).
- No live events for channel/server/role/profile changes; only kick/ban, deleted accounts, joins and leaves (v0.12) and the access/owner refetch hints. Native must refetch on reconnect/gap like the web, or poll.
- Typing expiry is client-side only (6 s); the server never sends `on:false` for a vanished typer except on its socket's disconnect cleanup.
- Media `result` vs event ordering is not guaranteed; queue consumer events until the recv transport exists, and key consumers by `(consumerId, generation)`.
- The desktop app of that time (`desktop/app`, removed in 0.9) embedded the web UI via Tauri and a native libwebrtc media device (`web/src/voice/native/*`, `desktop/core`); a pure egui client needs its own mediasoup-compatible client (device.load, transports, produce/consume) — mediasoup-client semantics (RTP capabilities/parameters JSON) are what `/media/ws` expects.
- `Origin`: omit it from native upgrades (`/ws` passes without Origin; `/media/ws` never checks).
