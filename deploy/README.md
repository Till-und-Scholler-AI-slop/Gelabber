# Deploy

One operator, one node. Stack: Caddy, Postgres, Redis, MinIO, coturn, api, web, media. No LiveKit.

```bash
cp deploy/compose/.env.example deploy/compose/.env
cd deploy/compose
docker compose up -d
```

App: `http://localhost` (Caddy :80). Data and MinIO on `127.0.0.1` only. Set the passwords in `.env` (see Security below).

## Security

Since v0.6 (#188) the stack no longer starts with known values:

- **No default passwords.** `POSTGRES_PASSWORD`, `MINIO_ROOT_PASSWORD`, `MINIO_APP_PASSWORD` and `TURN_PASSWORD` (plus `GRAFANA_ADMIN_PASSWORD` and `POSTGRES_MONITOR_PASSWORD` with observability) must be set in `.env`; otherwise `docker compose` stops with a message. Generate one with `openssl rand -hex 24`. `POSTGRES_PASSWORD` only applies when the database volume is created; an existing volume keeps its password until you change it with `ALTER USER gelabber PASSWORD '…'`.
- **With `API_COOKIE_SECURE=true`** (that is, behind TLS) the API refuses to start while one of these passwords is still a former repository default (`gelabber`, `gelabbergelabber`, `gelabberturn`, `change-me…`). Change the password first (Postgres as above, MinIO and TURN in `.env`), then restart.
- **The API has no MinIO root access** (#196). The one-shot service `minio-init` signs in as root, creates the bucket and the user `MINIO_APP_USER` (default `gelabber-api`) with a policy for `MINIO_BUCKET` only (read, write, delete objects; no other bucket, no admin API), and exits. The API gets only that user (`MINIO_ACCESS_KEY` / `MINIO_SECRET_KEY` in the container); the root credentials stay in `minio` and `minio-init`. A leaked API environment therefore exposes the attachments, not the whole MinIO instance. Upgrading an existing install: see "MinIO user" below.
- **Plain HTTP on this machine only.** The bundled Caddy listens on `127.0.0.1` by default. Without `API_COOKIE_SECURE=true` the API signs in only on `localhost`/`127.0.0.1`; other machines get `insecure_transport`, because the session cookie would otherwise cross the network unencrypted. For other machines put TLS in front (your own Caddy, see below) and set `API_COOKIE_SECURE=true`. For a trusted test network only: `API_ALLOW_PLAIN_HTTP=true`. In this mode browser tabs do not coordinate sign-in and sign-out with each other, and browsers allow microphone, camera and screen share only in a secure context, so voice and video in the browser need TLS (the desktop app uses native media).
- **HSTS.** With `API_COOKIE_SECURE=true` the API sends `Strict-Transport-Security: max-age=31536000` (without subdomains), whichever proxy terminates TLS.
- **Browser security headers.** The web image sends `X-Content-Type-Options: nosniff`, `Referrer-Policy: same-origin`, `X-Frame-Options: DENY` and a `Permissions-Policy` that turns off features the app never uses (geolocation, payment, USB, serial, HID, MIDI) with every file, and a Content-Security-Policy with the app shell (see "Content-Security-Policy" below). Camera, microphone, screen capture and the YouTube embed are not restricted.
- **Session lifetime.** Since v0.15 a sign-in ends after 14 days without use (`API_SESSION_IDLE_HOURS`, default `336`) and has no fixed end: a device in use stays signed in. Every request and every activity on the WebSocket (subscribing, typing, voice, focus) extends the idle window again; heartbeats do not, nor does loading an avatar (`/api/avatars/…`), which the service worker does for a push's notification while Gelabber is closed. The web app refreshes in the background, though: a visible tab checks the read state every 15 s, and new messages in an open conversation refetch data even in a hidden tab, so a tab that stays open keeps its session alive. "Idle" therefore means "no Gelabber tab or app open", not "nobody at the keyboard". `API_SESSION_TTL_HOURS` (unset by default; the idle window may not exceed it) adds an absolute end counted from sign-in, after which a session ends even in use; the API applies it to existing sessions at startup. A session never ends during a call: while one of its sockets holds a voice seat, its end waits, and comes at most two minutes after the call is left. When a session ends while the app is open, the sign-in page says why: it expired, another device signed it out, the password was changed, the operator disabled the account, or the account was deleted. A device that stays away longer signs in again, and its push notifications stop with its session; with push on, the device is told by one push up to two days before (see "Push notifications"). The session cookie lasts 400 days and is sent again as the session is renewed; the database alone decides whether a session is alive. Sessions from before v0.8 keep at most 14 days from the upgrade; the upgrade uses 14 days whatever `API_SESSION_IDLE_HOURS` says, so with a shorter idle value existing sessions get that longer window once.
- **Sign-in protection.** Besides 20 attempts per minute and address, the API counts wrong passwords per account and address: after 10 within 15 minutes, that address gets `429` for this account until the window ends, even with the right password (`API_RATE_LOGIN_FAILURES_PER_ACCOUNT`, `0` turns it off). A stranger who guesses therefore locks out only their own address, not the owner. For these counts IPv6 addresses are grouped per /56, the prefix a home connection usually gets. Password checks of a signed-in session (changing the password, deleting the account, connecting a provider) count in one allowance shared by all of the account's sessions instead, wherever they come from, and do not block signing in. All addresses together get at most 100 wrong passwords per account in 15 minutes (`API_RATE_LOGIN_FAILURES_ACCOUNT_CEILING`, `0` turns it off), so spreading guesses over many addresses does not multiply them. Ten addresses or /56 networks are enough to reach that ceiling, so someone holding them (one IPv6 /48 has 256) can still keep the owner out of new addresses for as long as they keep guessing. Past the ceiling only addresses that signed in to the account with its password within the session lifetime (`API_SESSION_TTL_HOURS`, 30 days when unset) plus 30 days (60 days by default), counted from the latest such sign-in, still get in; the API keeps them in memory, so after a restart an address counts as known again from its next sign-in. People who share an address or /56 (one household, one carrier-grade NAT) share its count. The address is the client's as the Caddy next to the API resolved it, with IPv6 counted per /64 for the 20 attempts per minute. Behind a proxy of your own, the bundled Caddy takes it from the proxies in `GELABBER_TRUSTED_PROXIES` (default `private_ranges`, see "Client addresses" below). The API believes the `X-Forwarded-For` header from whoever reaches it, so never publish the API port (the homelab overlay's `GELABBER_API_BIND`) beyond loopback or a network only your proxy can reach.

## Existing Caddy

UDP (TURN + SFU ICE 10000, one more port per extra media worker, see "Media workers") does not go through Caddy; the host/router ports stay open.

**Small diff:** bundled Caddy on loopback, your Caddy in front of it.

```bash
# deploy/compose/.env
GELABBER_HTTP_BIND=127.0.0.1
GELABBER_HTTP_PORT=8088
```

```
gelabber.example.com {
	reverse_proxy 127.0.0.1:8088 {
		header_up Host {hostport}
	}
}
```

`header_up Host {hostport}` is mandatory for the app vhost. `/ws` compares the browser's `Origin` with `Host`, port included: `{host}` cuts off a non-default port (for example `:8443` or `GELABBER_HTTP_PORT`), and every WebSocket handshake ends with 403. Without an override, Caddy passes the incoming `Host` through to **HTTP** upstreams by default; for **HTTPS** upstreams Caddy (from v2.11) sets the Host to the upstream. Explicit forwarding makes the intent clear and prevents signature/origin errors. See [reverse_proxy headers](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy#headers).

**Another proxy in front (Nginx, Traefik, …).** Since v0.6 the bundled Caddy also hands `Host` on to the services with its port; up to 0.5.x it cut the port off. What reaches the stack must therefore be the browser's `Host`: the same name and, when the browser uses a non-default port, exactly that port. Nginx: `proxy_set_header Host $http_host;` (`$host` is enough only while the browser uses the default port). The scheme's default port written out is allowed (`Host: example.com:443` for HTTPS, `:80` for HTTP).

If the proxy in front instead writes a port into `Host` that the browser does not use, `/ws` answers 403 since v0.6 ("Cross-origin WebSocket is not allowed."). That happens with `proxy_set_header Host $host:$proxy_port;` (the upstream's port, 8088 above) and with `$host:$server_port` behind a port translation (443 outside, Nginx on 8443). Under 0.5.x such a configuration worked because the port was cut off. With the v0.6 Caddyfile, login and the REST API keep working, but chat no longer updates and voice does not connect. The remedy is the `Host` line on the proxy in front, not the Caddyfile.

**Access logs.** The path of a webhook's address (`/api/webhooks/…`) holds its token. The bundled Caddy leaves the token out of its log, but a proxy in front with access logs writes the whole address to them: whoever reads those logs can post in the channel.

**Client addresses.** Sign-in, registration, email verification and password reset share 20 requests per minute and client address. Other changes count per account when signed in (all sessions of one account share the windows) and per client address otherwise, also with a session cookie that matches no live session. Behind your proxy the bundled Caddy sees only that proxy, and without help every user would share its one window. Since v0.7.1 the bundled Caddy therefore believes `X-Forwarded-For` from the peers in `GELABBER_TRUSTED_PROXIES` (`.env`; unset means `private_ranges`, the loopback and private IPv4/IPv6 ranges). It reads the header right to left, skips trusted hops and hands the API the one address it resolved.

- The default covers a proxy on the same host (it reaches the bundled Caddy through the Docker gateway) or on the LAN. The proxy in front must set or append `X-Forwarded-For`: Caddy does so by itself, Nginx needs `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;`.
- Behind a CDN or tunnel, also trust the addresses its requests arrive from, for example a CDN's published ranges: `GELABBER_TRUSTED_PROXIES=private_ranges 173.245.48.0/20 …`. A Caddy of your own in front then needs the same ranges in its global `servers { trusted_proxies static … }` options, or it replaces the header with the CDN's address; Nginx's `$proxy_add_x_forwarded_for` keeps the entry. Otherwise everybody counts as the CDN.
- `private_ranges` also trusts the clients on your LAN, and the bundled Caddy skips every trusted entry, a client's own private address included. LAN clients can therefore pick the address they are counted under when they reach the bundled Caddy directly (with a widened `GELABBER_HTTP_BIND`) and when they come through a proxy in front that appends to `X-Forwarded-For`. Behind a proxy that overwrites the header instead, all LAN clients count as that proxy (or the gateway) and share one window. The per-account ceiling on wrong passwords (`API_RATE_LOGIN_FAILURES_ACCOUNT_CEILING`), the count for signed-in sessions and the mail limit per recipient (5 an hour) still hold; the count per address does not. The exact address the bundled Caddy sees your proxy as avoids both (on the same host usually the gateway of the Compose network, `docker network inspect gelabber_default`), as long as no other client arrives from that address (next point).
- Some Docker setups do not pass client addresses on: every connection to a published port arrives from one private address, which `private_ranges` trusts. That is rootless Docker with the `builtin` port driver, its usual default, unless RootlessKit is 3.0 or later and the userland proxy is off (the gateway of the Compose network); Docker Desktop (an address of its internal network such as `192.168.65.1`); and rootful Docker for IPv6 clients of a port published on IPv6 (an IPv6 `GELABBER_HTTP_BIND`, or a proxy container's `ports:` entry without an address) while that container's network has no IPv6. Any client that reaches such a port, not only LAN clients, can then pick the address it is counted under and gets a fresh window with each one: at the bundled Caddy's own port, and through a proxy container in front that appends to `X-Forwarded-For`, whatever `GELABBER_HTTP_BIND` says. The per-account ceiling on wrong passwords, the count for signed-in sessions and the mail limit per recipient still hold; the count per address does not. Remedies, best first:
  1. Pass client addresses on, after which the points above apply. Rootless Docker does so with RootlessKit 3.0 or later and `"userland-proxy": false`, with the `slirp4netns` port driver, or with the `pasta` network and its `implicit` port driver ([rootless troubleshooting](https://docs.docker.com/engine/security/rootless/troubleshoot/)). Rootful Docker does so for IPv6 with `enable_ipv6` on that network and ip6tables on (the default since Docker Engine 27.0); publishing on IPv4 only also avoids it.
  2. Run the proxy in front on the host itself, keep the bind on loopback and set `GELABBER_TRUSTED_PROXIES` to exactly the address the bundled Caddy sees it as.
  3. With a proxy on another machine, trust that exact address as well and let only that machine reach the port (host firewall).
  4. Last resort, `GELABBER_TRUSTED_PROXIES=`: every client then shares one window, which one client can use up for all.
- An empty value (`GELABBER_TRUSTED_PROXIES=`) trusts no proxy, as before v0.7.1.

**Content-Security-Policy.** Since v0.7.1 the web image sends one with the app shell: `script-src 'self' 'wasm-unsafe-eval'` plus the hash of the inline theme script (`'wasm-unsafe-eval'` lets the noise filters and the camera backgrounds compile), `object-src 'none'`, `base-uri 'self'`, `form-action 'self'`, `frame-src https://www.youtube-nocookie.com` and `frame-ancestors 'none'`.

Since v0.8 it also limits where the app may load from and connect to, once the web container knows the MinIO origin. `compose.yaml` hands it `MINIO_PUBLIC_ENDPOINT`, the same value the API signs upload and attachment links with, and the policy then adds:

- `default-src 'self'`
- `connect-src 'self' <MinIO origin>`: the API, the gateway and media WebSockets, presigned uploads
- `img-src 'self' data: blob: https: <MinIO origin>`: attachments, upload previews, and link avatars, which may sit on any https host
- `media-src 'self' data: blob: https: <MinIO origin>`: video and audio attachments, call sounds, microphone test clips, and video or audio links, which play from their own host after a click (GEL-159)
- `style-src 'self' 'unsafe-inline'`

With `ATTACHMENT_DELIVERY=proxy` (see "Attachments through the API") the web container gets the same setting and the policy names no MinIO origin at all: `connect-src 'self'`, `img-src 'self' data: blob: https:`, `media-src 'self' data: blob: https:`.

The origin is scheme, host and port of `MINIO_PUBLIC_ENDPOINT`; the web container's log names it at startup. Without the variable, with a value no policy can name (an IPv6 address, a host with `_`) or with a web container from a `compose.yaml` before v0.8 (an update of the images alone), the policy keeps these directives out, as in v0.7.1, and the log says so. Set `MINIO_PUBLIC_ENDPOINT` in `.env`, not in the `api` service: a value only the API has breaks uploads and attachments in the browser with a Content-Security-Policy error in its console. After changing it, recreate `web` together with `api` (`docker compose up -d api web`).

A policy you set for the app host on your own proxy is enforced in addition to this one: a request has to pass both. Such a policy must allow `media-src https:` for the play button of video and audio links to work. The native desktop app (since 0.9) does not load the web client, so no policy affects it. To drop the stack's policy, remove the header on your proxy: Caddy `header -Content-Security-Policy` in the app's site block, Nginx `proxy_hide_header Content-Security-Policy;`.

**Without the Compose Caddy:** the overlay publishes web/api/media (and MinIO) on loopback. Template: `deploy/compose/Caddyfile.homelab` (two active site blocks: app + MinIO).

Important: the Compose `.env` does **not** automatically export variables to an external Caddy service or to a Caddy container in another stack. Setup:

1. Copy/import both site blocks from `Caddyfile.homelab` into the Caddy configuration actually in use.
2. Set the domain and upstream on the Caddy service/container **or** write them into the Caddyfile. Keep host and URL apart:
   - `GELABBER_MINIO_DOMAIN=minio.example.com` (Caddy site / host)
   - `MINIO_PUBLIC_ENDPOINT=https://minio.example.com` (API presign URL, scheme included)
3. With a changed `MINIO_API_PORT`, adjust the upstream; in the Docker network `gelabber` the upstream is `minio:9000` (no host port needed). App upstreams likewise: `web:80`, `api:8080`, `media:8081`.
4. MinIO block: `header_up Host {hostport}` (keep the port, for example `:8443`), URI unchanged; presigns sign host and path.
5. Behind a CDN or tunnel, add the global `servers { trusted_proxies … }` snippet from the top of `Caddyfile.homelab` to your Caddy, with the CDN's ranges; otherwise every client counts as the CDN (see "Client addresses"). Keep `GELABBER_API_BIND` and `GELABBER_MEDIA_BIND` on loopback: the API and media believe `X-Forwarded-For` from whoever reaches their ports.
6. Add the global `log` snippet from the same place, so that Caddy's log leaves out the addresses of webhooks.
7. Validate the configuration (`caddy validate` / `caddy adapt`) and reload Caddy.
8. With `.home.arpa`: make the browser clients trust the local CA ([Local HTTPS](https://caddyserver.com/docs/automatic-https#local-https)).

**Another proxy that talks to the API directly:** let at most 16 `GET` requests to `/api` reach the API at once and queue the rest, without `/ws`, uploads, pictures and files, as the `@reads` block of `Caddyfile.homelab` does (HAProxy: `maxconn` on the server line of a backend of its own). Otherwise the reads of many people who come back after an API restart fail with 500; leave the limit out where the proxy would refuse requests instead of queueing them, as the open-source Nginx does with `max_conns`.

Environment variables in Caddy: [Caddyfile environment variables](https://caddyserver.com/docs/caddyfile/concepts#environment-variables).

```bash
cp deploy/compose/.env.homelab.example deploy/compose/.env
# Set the app and MinIO domains, IPs and secrets; both names must be in DNS.
# Give Caddy both site blocks + the same domain/upstream values separately.
cd deploy/compose
docker compose up -d
```

## TURN credentials

Two modes. They must be the same on the API and on coturn.

Compose offers TURN over UDP and TCP. TCP is the fallback for clients whose network blocks UDP to the server; coturn still relays from there to the SFU over UDP. With your own `TURN_URLS` entry, include both variants, for example `stun:example.com:3478,turn:example.com:3478?transport=udp,turn:example.com:3478?transport=tcp`. An image update does not extend existing `.env` overrides. TCP 3478 must be reachable next to the documented UDP ports; the bundled coturn publishes both.

**Static (default).** Leave `TURN_AUTH_SECRET` empty. The ticket sends `TURN_USERNAME` / `TURN_PASSWORD`. The bundled coturn checks exactly these long-term credentials (`--lt-cred-mech`). An external TURN that already knows the user/password stays reachable this way, even when the homelab overlay turns the bundled coturn off.

**REST.** Set the same private secret on the API and on coturn (`TURN_AUTH_SECRET`, coturn `--use-auth-secret` / `--static-auth-secret`). Every ticket then gets time-limited HMAC credentials (`expiry:user`) instead of the static password. `TURN_CRED_TTL_SECS` (default 21600) is their lifetime. The bundled coturn switches to REST on its own.

`gelabberturnsecret` is not a secret. The old Compose default wrote it into every stack; the API and the bundled coturn no longer start with it. If it is in your `.env`, delete the line (static) or set your own secret on both sides.

### Migration

1. Only `TURN_USERNAME` / `TURN_PASSWORD` so far (external TURN, homelab without a rebuilt coturn): do not set `TURN_AUTH_SECRET`. Relays keep the existing credentials.
2. Bundled coturn without your own `TURN_AUTH_SECRET` line: add nothing. The API and coturn move together from the public REST default to static user/password credentials.
3. REST wanted: generate a new, non-public secret, write it identically into the API environment and into coturn (`static-auth-secret`), restart both. Only then issue tickets with HMAC credentials. An external TURN must get the same secret before the variable is set.

### After changing TURN values

The API and coturn read `TURN_*` from `.env` only when their containers are created. Watchtower swaps images and keeps each container's old environment, and `up … api` recreates only the services it names. After any change to `TURN_AUTH_SECRET`, `TURN_USERNAME` or `TURN_PASSWORD` (also when a release removes a default, as v0.6 did for `TURN_PASSWORD`), recreate both:

```bash
cd deploy/compose
# Homelab overlay without COMPOSE_PROFILES=bundled-coturn: leave out `coturn`
# (naming it starts the bundled one) and update your own TURN server instead.
docker compose up -d --no-deps --force-recreate coturn api
./turn-check.sh
```

For a digest rollout use the same `--env-file` / `-f` arguments as the rollout. If you started the bundled coturn by mistake on the homelab overlay, remove it with `docker compose rm -sf coturn`.

`turn-check.sh` compares the values the running API and coturn were started with and names the keys that differ, without printing them. A mismatch looks like a working call without sound: the client connects, but coturn refuses the relay. With an external TURN (homelab overlay without `bundled-coturn`) the script only reminds you to check that server yourself.

### TURN relay targets

Every user who joins a voice channel gets the TURN credentials, and a call only ever relays to the SFU. The bundled coturn therefore relays over UDP only (`--no-tcp-relay`), never to multicast addresses, and refuses loopback, private (RFC 1918), link-local, CGNAT (`100.64.0.0/10`) and IPv6 unique-local and link-local peers. Without these rules a TURN user could reach Redis, the API, the Docker host and your LAN through the relay.

`MEDIA_ADVERTISED_IP` stays allowed, so an SFU on a LAN address (as in the homelab example) keeps working; a loopback value is not allowed. A hostname there (dynamic DNS) cannot be allowed: coturn logs a warning and starts without it, so put the SFU's private address into `TURN_ALLOWED_PEER_IPS` if it has one. More targets go into `TURN_ALLOWED_PEER_IPS`, separated by commas or spaces, each an address, a range `first-last` or an IPv4 CIDR (for example `TURN_ALLOWED_PEER_IPS=192.168.1.20,10.0.0.1-10.0.0.9,172.20.0.0/16`); write IPv6 networks as ranges. Any other entry stops coturn at start with a message naming it (`docker compose logs coturn`). Allowed entries win over the refused ranges. Recreate coturn after a change (`docker compose up -d --no-deps --force-recreate coturn`). An external TURN server needs equivalent rules of its own (coturn: `denied-peer-ip`, `allowed-peer-ip`, `no-tcp-relay`).

## TURN port in use

`Bind for 0.0.0.0:3478 failed`: usually a coturn is already running.

- The overlay (way 2) does not start Gelabber's coturn. Point `TURN_PUBLIC_HOST` / `TURN_PORT` / user / password at the existing server. From a container, `127.0.0.1` is wrong (use the LAN IP or `host.docker.internal`).
- A second coturn: `COMPOSE_PROFILES=bundled-coturn` plus a free `TURN_PORT` (for example 3479) and relays (`TURN_RELAY_MIN` / `TURN_RELAY_MAX`). `TURN_URLS` goes on the API ticket; the SFU does not read it.
- Without the overlay: only `TURN_PORT=3479` in `.env` (and free relays).

## Media signaling

The SFU's control WebSocket (`/media/ws`) closes a socket that has not joined a voice channel within `MEDIA_JOIN_DEADLINE_MS` (default 10000 ms), counted from the upgrade and again from a leave. Pings and invalid frames do not extend it. The web client sends its join right after the socket opens, so Compose leaves the key at its default; to change it, add it to the `media` service's `environment` in a Compose override.

Until it joins, a socket holds no ticket, so anyone can open one. Each client address (IPv6 per /64) may therefore hold `MEDIA_PENDING_PER_IP` such sockets (default 16), and the whole SFU `MEDIA_PENDING_MAX` (default 1024). Past either cap the upgrade is answered with `429` or `503` and no socket is opened. A joined socket no longer counts; after a leave it counts again until it rejoins. The address is the rightmost `X-Forwarded-For` entry, which the Caddy in front sets to the client it resolved, as for the API (see "Client addresses"); without the header it is the TCP peer. Behind a Caddy of your own, add `header_up X-Forwarded-For {client_ip}` to the media upstream as in `Caddyfile.homelab`; without it, clients behind a CDN or tunnel your Caddy trusts all count as that proxy and share its slots. A proxy other than Caddy must send the client address in `X-Forwarded-For` (Nginx: `$proxy_add_x_forwarded_for`). When the cap refuses a private or loopback address that sent no such header, media logs a warning (at most every 10 minutes), since that is usually a proxy that forwards no client address. The phase before the join lasts well under a second for the app, so 16 is enough for a household or office behind one address; under a large shared NAT (carrier-grade NAT, a university) raise `MEDIA_PENDING_PER_IP` in a Compose override if `gelabber_media_refused_sockets_total{reason="per_ip"}` climbs. The app retries a refused connection with a growing delay. `/metrics` reports `gelabber_media_pending_sockets` and `gelabber_media_refused_sockets_total`.

A joined socket is pinged every `MEDIA_HEARTBEAT_MS` (default 5000 ms). Browsers and the desktop app answer on their own; a socket from which nothing arrived for `MEDIA_IDLE_TIMEOUT_MS` (default 10000 ms, longer than the heartbeat) is closed at the next ping, and its peer leaves the call. This removes peers whose connection died without a close, for example after a crash, a power loss or a network change, within about 15 seconds instead of keeping them in the room. The API does the same for the call's member list: it pings a gateway socket that holds a voice seat every 4 s and drops the seat after 10 s without an answer (at most `API_WS_DEAD_MS`). Clients rebuild a seat these timeouts closed on their own.

Media expects to run behind the reverse proxy. Its HTTP server has no read timeout for the request and header phase, so a client that connects to `media:8081` directly and never finishes its request keeps the connection open. Caddy connects upstream only once it has the full request headers, so this matters only when port 8081 is reachable from outside: keep `GELABBER_MEDIA_BIND` (homelab overlay) on loopback. Media also believes `X-Forwarded-For` from whoever reaches that port.

## Media workers

The SFU runs `MEDIA_WORKERS` native mediasoup workers (default 1). Each worker uses one CPU core and its own UDP port: worker 0 binds 10000, worker 1 binds 10001, and so on. A new voice channel goes to the live worker with the fewest participants; all participants of one channel stay on the same worker, so one very large channel is still limited to one core.

To use more cores, set both values in `.env` and recreate `media`:

```bash
# deploy/compose/.env
MEDIA_WORKERS=4
MEDIA_ICE_PORT_MAX=10003
```

`MEDIA_ICE_PORT_MAX` must be at least `10000 + MEDIA_WORKERS - 1`; otherwise the media service refuses to start and names the missing port. Compose publishes UDP 10000 up to `MEDIA_ICE_PORT_MAX`. Open and forward the whole range in the host firewall and on the router: a port that is missing breaks voice only for the channels that land on that worker, which is easy to miss. The startup log line `gelabber-media listening` lists `udp_ports`, and `/media/ready` reports `workers.live` and `workers.total`.

If one worker stops or stops answering, only the calls on that worker end; clients reconnect on their own and land on a live worker. The service replaces the worker on the same port in the background. With a single worker, or when no worker is left, the service exits as before and Docker restarts it. Prometheus gets `gelabber_media_workers`, `gelabber_media_workers_live`, `gelabber_media_worker_failures_total`, `gelabber_media_worker_restarts_total` and per worker `gelabber_media_worker_rooms` / `gelabber_media_worker_peers`.

## Layer probe

When a viewer's download loses packets, mediasoup moves that viewer to a smaller video layer, and its estimate for the viewer's connection then stays too low to move back up, also once the loss is over (GEL-489). The SFU therefore probes such a connection: for one second it caps the connection's outgoing bitrate at mediasoup's estimate, then lifts the cap, which makes mediasoup send a probe burst of up to twice what all of the viewer's streams together want. A connection that carries more gets its layer back; one that does not stays where it is. Only a viewer whose layer was taken while its stream showed loss is probed: the first probe about 5 s later, then after about 10, 20, 40 s and so on, at most 8 times, never while the stream still shows loss, and after a probe that was followed by another step down with loss, only 5 to 30 minutes later.

To turn it off, set `MEDIA_LAYER_PROBE=off` in `.env` and recreate `media` (`docker compose up -d --no-deps --force-recreate media`). Viewers that lost a layer then stay on the smaller one, as before GEL-489. The media log says `layer probe off` at start. `/metrics` counts what the probes did:

- `gelabber_media_layer_probes_started_total`: probes that capped a connection.
- `gelabber_media_layer_probes_not_started_total`: due probes that found no estimate and changed nothing.
- `gelabber_media_layer_probes_failed_total`: probes after which a stream of that viewer stepped down with loss within 15 s. If it grows about as fast as the started ones, the probes do not help your viewers' links, and you may turn them off.
- `gelabber_media_layer_probes_lifted_late_total`: probes whose cap could only be lifted on a retry (the media log warns `the cap was lifted late`). It should stay 0.
- `gelabber_media_layer_probe_waits_total{reason}`: seconds a connection that would be probed went without one, per connection: `losing` (its stream shows loss now), `limit` (its worker started 16 probes that second), `max_probes` (it had its 8), `off` (`MEDIA_LAYER_PROBE=off`, so with it off this shows how many probes it holds back).

## Download estimate

mediasoup measures how much a viewer's connection carries with a short burst of padding every 5 s. A burst that is merely late, without a lost packet, reads as a slow connection, and the viewer would get a smaller picture for up to a few seconds (GEL-668). The SFU takes back the first dip that follows a burst; a second one within 4 s stands. `/metrics` counts them in `gelabber_media_estimates_taken_back_total`.

To see why a viewer's layer changed, set `RUST_LOG=info,gelabber_media::sfu::estimate=debug` for `media`: the log then has every estimate, score and layer of each viewer, up to about 20 lines a second per viewer.

## Behind TLS

- `API_COOKIE_SECURE=true`. The API then accepts the WebSocket (`/ws`) only from `https://` pages; `http://` stays allowed for `localhost` only.
- `GELABBER_MINIO_DOMAIN` (Caddy host, for example `minio.example.com`) and `MINIO_PUBLIC_ENDPOINT` (full URL, for example `https://minio.example.com`) must match the active MinIO site in the **real** Caddy config (the Compose `.env` alone is not enough for an external Caddy); no path prefix, presigns sign host and path. `MINIO_API_CORS_ALLOW_ORIGIN` = the Gelabber origin. Without a second domain for MinIO, set `ATTACHMENT_DELIVERY=proxy` instead (see "Attachments through the API")
- `TURN_PUBLIC_HOST`, `TURN_EXTERNAL_IP`, `MEDIA_ADVERTISED_IP` = the address clients reach

### MinIO user

Since #196 the API signs in to MinIO as a bucket-scoped user, not as root. `minio-init` (image `ghcr.io/till-und-scholler-ai-slop/gelabber/mc`, the pinned MinIO client built from source like the server; `GELABBER_MC_IMAGE` overrides it) runs before the API on every `docker compose up`. It creates the bucket if missing, writes the policy `gelabber-app-<bucket>`, sets the user's password from `.env` and attaches the policy. It never touches objects, so it is safe on an existing volume and on every rerun.

**Upgrading an existing install** (data stays where it is, same bucket, same volume):

1. Nothing breaks if you do nothing: a new API image under the old `compose.yaml` (for example Watchtower pulling `latest`) still accepts `MINIO_ROOT_USER` / `MINIO_ROOT_PASSWORD`, but logs a warning at startup that it runs as root.
2. Update the checkout to the release tag and add a new password to `.env`:
   ```bash
   cd deploy/compose
   grep -q '^MINIO_APP_PASSWORD=' .env || echo "MINIO_APP_PASSWORD=$(openssl rand -hex 24)" >> .env
   ```
   Without it, `docker compose` stops with `set MINIO_APP_PASSWORD in .env`. `MINIO_APP_USER` defaults to `gelabber-api` and must differ from `MINIO_ROOT_USER`.
3. `docker compose up -d`. Compose starts `minio-init` after MinIO is healthy and recreates the API with the new user once `minio-init` has finished. `docker compose logs minio-init` ends with `MinIO user gelabber-api may use bucket gelabber only.`; the API log no longer shows the root warning.
4. Check in the app that an existing attachment still loads and a new upload works.

If `minio-init` fails (for example `MINIO_APP_PASSWORD` shorter than 8 characters), Compose has already removed the old API container and does not start the new one: Gelabber is down until you fix `.env` and run `docker compose up -d` again. `docker compose logs minio-init` names the cause. Changing `MINIO_APP_PASSWORD` later: edit `.env`, `docker compose up -d` (`minio-init` sets the new password, the API is recreated with it). Renaming `MINIO_APP_USER` leaves the old user in MinIO; remove it with `mc admin user remove` if you want. Links the API signed as root before the switch stay valid until they expire, because root still exists. A changed `MINIO_APP_PASSWORD` ends links signed with the old one at once: open pages show missing images until a reload, and uploads in flight fail once.

### MinIO on 443

With the default `ATTACHMENT_DELIVERY=redirect`, browsers upload and download attachments directly from MinIO through presigned URLs (only the small previews of pictures come from the API, so that a browser can keep them), so `MINIO_PUBLIC_ENDPOINT` is public by design and must be reachable from every browser; otherwise images stay empty boxes and uploads fail. If you cannot give MinIO a host of its own, use "Attachments through the API" below. Put it on its own subdomain behind your TLS Caddy, not on a published port such as `https://example.com:9000`: networks that only allow 80/443 then load no images, and the S3 API (plus the console on 9001, if published) faces the internet without the proxy in front. The move fixes reachability and removes the directly published 9000/9001 (console included), but it does not shrink the S3 API's attack surface: the Caddy MinIO site forwards every path and method, so `https://minio.example.com` still serves the whole S3/admin API. Since #196 the API signs with a bucket-scoped user instead of root, so presigned links and a leaked API environment reach only the Gelabber bucket; the root password still guards the admin API, keep it private. The API logs a warning at startup when an `https://` endpoint carries a port other than 443, and, with `API_COOKIE_SECURE=true`, when the endpoint is a loopback address (`localhost`, `127.0.0.1`) or plain `http://`, which browsers on other machines cannot use.

1. DNS for `minio.example.com`, and the MinIO site from `Caddyfile.homelab` in your Caddy with `minio.example.com` as its address (the default is `minio.home.arpa`; `header_up Host {hostport}`, URI unchanged).
2. `.env`: `MINIO_PUBLIC_ENDPOINT=https://minio.example.com`, `MINIO_API_CORS_ALLOW_ORIGIN=https://example.com`. Leave `MINIO_API_BIND` and `MINIO_CONSOLE_BIND` as they are for now: open browsers cache the attachment redirect for the rest of its signing window and keep following the old `:9000` link for up to 30 minutes, so the old port must stay reachable that long.
3. `docker compose up -d minio api web` (`web` allows the new origin in its Content-Security-Policy). Check from outside that `curl -I https://minio.example.com/minio/health/live` answers 200, and that an attachment link now redirects to `https://minio.example.com/…`: with `curl -I` and your session cookie, or in a private window.
4. About 30 minutes later, set `MINIO_API_BIND=127.0.0.1` and `MINIO_CONSOLE_BIND=127.0.0.1` in `.env`, run `docker compose up -d minio`, and close 9000/9001 in the firewall. Check from outside that `curl -I https://example.com:9000/minio/health/live` fails. In the app, upload a new image and check that it loads (its redirect cannot come from a cache), then hard-reload (Ctrl+Shift+R) and check that an existing image still loads.

If you cannot wait, do step 4 right after step 3: browsers that were already open may then miss some images for up to 30 minutes, until their cached redirects run out or the page is hard-reloaded. The same holds after step 3 for a page loaded with the new policy: it no longer allows the old `:9000` origin, so a redirect a browser cached before the move shows a missing image until it runs out or the page is hard-reloaded.

A path prefix (`https://example.com/s3/…`) does not work: presigns sign host and path.

### Attachments through the API

`ATTACHMENT_DELIVERY=proxy` (since v0.8, #348) keeps MinIO off the internet entirely: browsers upload to `PUT /api/attachments/{id}/upload` and load attachments from `GET /api/attachments/{id}` on the app's own origin, and the API streams both to and from MinIO over the internal endpoint. One domain is enough; no MinIO site in Caddy, no CORS setting, and `MINIO_PUBLIC_ENDPOINT` is not used. Membership, upload rules (only the uploader, ten minutes, signed type and size) and cache times stay the same as with presigned links. Video seeking works: the API passes a single byte range on to MinIO.

The cost is traffic: every attachment byte now passes through the API and your reverse proxy instead of going to MinIO directly. For a small instance that is fine; a busy one with many large videos is better off with a MinIO host of its own.

1. `.env`: `ATTACHMENT_DELIVERY=proxy`. Keep `MINIO_API_BIND=127.0.0.1` (the default).
2. `docker compose up -d api web`. Both need the setting: the API for the links, the web container for its Content-Security-Policy (its log says `uploads and attachments go through the API`). The API logs `attachments go through the API (ATTACHMENT_DELIVERY=proxy)` at startup.
3. A proxy in front of the stack must let request bodies as large as the largest attachment through on `/api`: 25 MiB by default, `API_ATTACHMENT_MAX_MB` when set (see "Attachments"; Nginx: `client_max_body_size 26m;`, or one MiB above the setting, its default is 1 MiB). Caddy has no limit by default.
4. In the app, upload a new image and check that it loads, then hard-reload (Ctrl+Shift+R) and check that an older one still loads.

Switching from `redirect`: pages that are already open keep their cached redirects to the old MinIO URL for up to 30 minutes; if that URL was never reachable, nothing gets worse. Once every client has reloaded, the MinIO site in your Caddy and any published 9000/9001 can go. Switching back to `redirect` needs a reachable `MINIO_PUBLIC_ENDPOINT` again, and `docker compose up -d api web`.

## Attachments

How the bytes travel: see "MinIO on 443" (`ATTACHMENT_DELIVERY=redirect`, the default) and "Attachments through the API" (`proxy`). A picture that does not load shows "Bild konnte nicht geladen werden." with a retry and a download link instead of an empty box; if that happens for every picture, check the API's startup warnings about `MINIO_PUBLIC_ENDPOINT`.

A message carries up to 10 files, by default at most 25 MiB each and 100 MiB together.

**File types.** Users can share files of any type, programs included. Gelabber does not scan them for viruses and has no setting to block a type. It shows pictures (JPEG, PNG, GIF, WebP), common audio and video formats and small text files in the chat. Every other file is only a download, shown with its full name and size. HTML, SVG and XML are never shown in the browser. Gelabber removes location and other metadata from JPEG, PNG, GIF, WebP, HEIC/HEIF and AVIF pictures only; other formats, such as TIFF, keep it.

**Largest file.** `API_ATTACHMENT_MAX_MB` sets the largest file in MiB, from 1 to 1024 (default `25`; other values stop the API at start). A message may then hold 100 MiB or one file of that size, whichever is larger: with `API_ATTACHMENT_MAX_MB=500` a message takes up to 500 MiB. Change it in `.env` and recreate the API (`docker compose up -d --no-deps --force-recreate api`). The web and desktop apps read the limit from the server when a chat opens (the web app at most every five minutes, so an open tab can use the old limit that long), refuse a larger file before uploading it and name the limit ("Die Datei ist zu groß (max. 500 MB)."); apps older than v0.20 still check against 25 MiB, so they refuse a larger file before the server is asked. Keep in mind:

- A proxy in front of Gelabber must let a request body of that size through on `/api` (Nginx: `client_max_body_size` one MiB above the setting) with `ATTACHMENT_DELIVERY=proxy`, and on the MinIO host with `redirect`, where the browser uploads to MinIO directly. Caddy, including the bundled one, has no limit.
- Uploads stay limited by the daily quota below; a file larger than the quota never goes up.
- The upload link is valid for ten minutes from its signing; a large file on a slow line must start within that time.
- The API reads a picture whole once to remove its metadata. It holds at most 50 MiB of pictures at a time for this, or one larger picture alone, so a raised limit costs the API up to the largest picture in memory, twice over while it strips one.

Uploads count against a per-user daily quota, `API_UPLOAD_QUOTA_BYTES_PER_DAY` (default 1 GiB, `0` turns it off):

- The size is reserved when the upload is signed.
- An upload that never joins a message waits up to one hour for it (ten files go up one after another on slow lines), plus 15 minutes for an unfinished transfer. Only then is it removed: bytes that never arrived go back to the quota, bytes that did stay counted.
- So a user who abandons a large set can see "quota exceeded" for up to 75 minutes afterwards.
- Users see the day's total under Settings → Account ("Uploaded today: 320 MB of 1 GB, resets at 01:00", in their local time; the day ends at midnight UTC). Deleting files does not give quota back. A refused upload names the limit it hit: the daily quota with its reset time, or the hourly upload count (`API_RATE_UPLOAD_PER_HOUR`) with the time it frees up.
- Avatar and banner uploads count against the same quota. Their bytes are counted when the image is uploaded and stay counted, even if storing it fails. A user who has used up the day's quota cannot upload a new avatar or banner until the next UTC day; removing either, or setting an avatar link, still works.

## Link previews

Links in messages get a preview card (title, description, image; YouTube with a thumbnail and a player that loads only on click). The API fetches the pages itself, in the background after sending: up to three links per message, only public addresses on ports 80 and 443, every redirect checked again, 5 s and 1 MB per page, 5 MB per image. Private, loopback, link-local, CGNAT and multicast addresses, single-label and local names (`postgres`, `minio`, `*.internal`, …) and the hosts of the database, Redis, MinIO and TURN settings are refused; add more with `API_LINK_PREVIEW_DENY_HOSTS`. Images are copied into MinIO under `previews/` and served by the API, so browsers never contact the linked site. At most 8 s per message; a site that times out is skipped for 10 minutes. Results are cached for a day, and a message keeps the card it got even when the page changes later; unused previews are dropped after a week. Links to the instance itself get no preview.

The linked sites see the server's IP address. `API_LINK_PREVIEWS=false` turns previews off; links stay clickable. Authors (and moderators) can remove the previews of a message.

Hosts on your own network get no preview, on purpose: a name like `wiki.example.org` that resolves to a LAN address (`192.168.x.x`, `10.x.x.x`, …) from the server is refused like any internal target, so a message cannot make the API probe the LAN. Only cards for public sites appear. The API sends a user agent that ends in `like Twitterbot`, as Telegram's preview bot does; some sites (TikTok, for example) serve their title and image only to preview bots they know. Previews appear only for messages sent or edited after the update that brought them, and only for bare links (not in code or in `<…>`). The card of a link in `||spoilers||` stays covered until it is clicked. A link straight at a PNG, JPEG, WebP or GIF shows the picture, copied to MinIO like a card image (same 5 MiB and 4096 px limits, charged to the author's upload quota). A link straight at an mp4, webm, mp3, ogg or m4a file gets a card with a play button: the API reads none of the file, and the viewer's browser loads it from its host only after the click. A PDF or other link gets no card.

When a link shows no card, the API log says why, at the default `info` level, with the host but not the full URL: `docker compose logs api | grep "link preview"`. Each line has a `reason`:

| `reason` | Meaning |
|---|---|
| `refused` | Private or local address, local name, denied host, port other than 80/443, or a redirect to one of those. `detail` says which (`Refused("address")`, `Refused("host")`, …). |
| `dns` | The name did not resolve from the API container. |
| `timeout` | No answer within 5 s; the host is skipped for 10 minutes. |
| `backoff` | The host timed out less than 10 minutes ago. |
| `http` | Connection or TLS error; `detail` has the client's text. |
| `status` | The site answered with an error status (`detail`: `Status(403)` and so on), often bot protection. |
| `redirects` | More than three redirects. |
| `content_type` | Not an HTML page, picture, video or audio file of a kind previews show (a PDF, an SVG, a download). |
| `not_an_image`, `dimensions` | A link straight at a picture whose bytes are no PNG, JPEG, WebP or GIF, or one larger than 4096 px. |
| `quota`, `store_failed` | A link straight at a picture that could not be stored: the author's daily upload quota is used up, or MinIO failed. |
| `too_large` | Body larger than the limit. |
| `no_metadata` | The page has no title, description or image. |
| `budget` | The message's 8 s were spent on its earlier links. |
| `retry_later` | The same link failed less than an hour ago and is not fetched again yet. |

A card whose image could not be fetched keeps its text (`link preview: card without its image`). If MinIO cannot store the image, the card also keeps its text and the API logs a warning, `link preview image not stored`. `/metrics` counts each link under `gelabber_link_previews_total{outcome}` (the reasons above, plus `ok` and `cached`) and each card image under `gelabber_link_preview_images_total{outcome}` (`stored`, `store_failed`, `quota` when the author's daily upload quota is used up, or the fetch reason, `not_an_image` or `dimensions`). For the full URL as well, set `RUST_LOG=info,gelabber_api::previews=debug`.

## GIFs

GIF search and trending in chat and direct messages come from [KLIPY](https://klipy.com) and are off until `KLIPY_API_KEY` is set in `.env`. Without it `GET /api/gifs` reports `enabled: false`, the composer shows no GIF button and the search, trending and media routes answer 404. Favourites and their stars are hidden, and kept for when the key is back.

The API makes every KLIPY call itself and relays the GIF images from KLIPY's media hosts (`static*.klipy.com`) under `/api/gifs/media`; browsers and the desktop app talk only to Gelabber and never see the key. KLIPY sees each user only as a hash of the account ID and the key, not as a name or address. A sent GIF is an ordinary chat message that stores KLIPY's slug, title, size and media URLs; it does not touch voice signaling or the SFU. A favourite (at most 100 per account) stores the same in `gif_favourites`, never the picture; opening the list asks KLIPY nothing.

KLIPY's terms require their written approval for server-side requests and for proxying or caching their media (developers@klipy.com). Get it before you set the key.

Testing keys are limited to 100 requests per hour, shared by every user of the instance. Every search page, trending page, sent GIF and new favourite is one request, so a handful of people looking for GIFs uses that up within minutes, and the picker then stays empty until the hour is over. A testing key is fine for trying GIFs out; for regular use, ask KLIPY for a production key.

- `KLIPY_CONTENT_FILTER`: `off`, `low`, `medium` (default) or `high`.
- `KLIPY_CACHE_SECS`: how long a search or trending page stays in Redis (default 600, `0` turns the cache off, at most 86400). The cache is shared by all users: the same search (case and extra spaces do not count) or trending page within that time costs no request and answers without waiting for KLIPY. Trending is then the same for everyone instead of KLIPY's per-user order. Only the result lists are cached, not the images.
- `API_RATE_GIF_PER_MIN`: search, trending, sent GIFs and new favourites (each a KLIPY API request) per user per minute (default 30, `0` turns the limit off). It is per user; it does not keep the whole instance under a testing key's 100 per hour.
- `API_RATE_GIF_MEDIA_PER_MIN`: image loads through the relay per user per minute (default 240, `0` turns the limit off). They go to KLIPY's media hosts, not its API. At most 128 relay streams run at once across all users, 32 of them for one user; past that a load waits for its turn. It gets a 502 after 8 s, or at once when 1,024 loads wait already.

When KLIPY itself answers 429, the key's quota is used up for every user. The API logs it once, counts it as `gelabber_rate_limited_total{bucket="klipy"}` and stops asking KLIPY for as long as its `Retry-After` says (60 s without one, at most an hour). Meanwhile search, trending and sending a GIF answer at once with 503 `upstream_quota` and a `Retry-After`, and the picker says that the server's GIF quota is used up and when to try again, instead of loading. Cached pages are still served.

`/metrics` shows how long KLIPY takes (`gelabber_upstream_request_duration_seconds{upstream="klipy",operation="search|trending|items"}`, a histogram that includes failed and timed-out calls; the API gives up after 8 s) and how often the cache answers (`gelabber_cache_total{cache="gif_feed",result="hit|miss"}`).

After changing these values, recreate the API: `docker compose up -d --no-deps --force-recreate api`.

Migration 0012 adds the nullable `messages.gif` column. As with every migration, an older API binary does not start against the migrated database (SQLx ledger); roll back with the backed-up snapshot pair as described below.

## Push notifications

Messages can reach a phone or browser whose Gelabber tab or PWA is closed (Web Push). It is off until `VAPID_PRIVATE_KEY` and `VAPID_SUBJECT` are set in `.env`:

```sh
docker compose run --rm api gelabber-api vapid-keys
```

Copy the printed `VAPID_PRIVATE_KEY=…` line into `.env`, set `VAPID_SUBJECT=mailto:you@example.org` (a contact the push services can reach), then `docker compose up -d api`. Keep the key: a new one silently ends every existing subscription, and people only get pushes again after they open Gelabber once more.

What is pushed: every direct message, and in a server what each member's notification level for the channel says, as in the app. A mention (`@name`, `@everyone`, `@here`) reaches everyone it names except at "nothing", and wakes a sleeping phone as a direct message does (`Urgency: high`). A message that names nobody reaches the members at "all messages" with `Urgency: normal`, at most once per channel in 30 seconds, and not while they use Gelabber on any device. A member without a setting of their own has the server's default level, which its owner chooses in the server settings ("Standard-Benachrichtigungen": "all messages" or "only @mentions"); new servers start at "all messages", and servers that had more than 50 members when they updated to v0.21 at "only @mentions". When more than 500 members would hear such a message by the default, only those who chose "all messages" themselves get it. Someone going live in a voice channel is pushed like a message that names nobody in that voice channel's chat ("Ada ist live in Lounge."): the voice channel's level and mute decide, else the server's, else the server's default level. It is not pushed to people who sit in a voice channel of that server, comes at most once per person and voice channel in 10 minutes, and the push service keeps it for 10 minutes only. A call that begins (someone joins a voice channel nobody was in) is pushed only to members who asked for it: "Push, wenn ein Anruf beginnt" in the server's notification settings, off by default. It wakes a sleeping phone (`Urgency: high`), comes at most once per voice channel in 10 minutes, is kept for 10 minutes, and skips people who sit in a voice channel of that server or use Gelabber right now. New requests to join a server are pushed to the people who answer them ("Kai möchte beitreten"), at most once per server in 5 minutes. A declined request is pushed to the person who asked, as the kind for requests. Nothing is pushed for a conversation someone muted or set to "nothing", nor to someone whose page is in front and shows the conversation. A push holds the sender, the channel with its server's name ("Ada · #general · Server name"; a direct message only "Ada") and up to 180 characters of the message, encrypted for that browser (RFC 8291); the push service (Google, Mozilla, Microsoft or Apple) sees only who to wake and when. The API posts only to those services' hosts; `PUSH_ALLOWED_HOSTS` changes the list. Signing out ends the pushes for that browser.

Limits: `@everyone` and `@here` need the server permission "@everyone und @here" (owners always have it) and count at most 3 per author and server in 10 minutes. `@everyone` pushes at most 5 times per server in 10 minutes, and in a server with more than 500 members it pushes only to the people named in the message. At most 16 direct messages, 16 messages with mentions and 16 other server messages are being pushed at once; a burst beyond that is dropped and counted as `gelabber_rate_limited_total{bucket="push_dropped"}`. A page counts as in front while it is visible and someone used it in the last 5 minutes. Subscriptions that keep failing are removed once they have not taken a push for 30 days.

On iPhone and iPad (iOS 16.4 or later), push works only in Gelabber added to the home screen, not in a Safari tab.

A subscription ends with the session that made it (see "Session lifetime"), so a phone whose app stayed closed for two weeks would go silent without a word. Up to 48 hours before that, each of the session's subscriptions gets one push that says so: "open Gelabber" while opening it still renews the session, "sign in again" once the session reaches its absolute end (only with `API_SESSION_TTL_HOURS` set). The notice carries no content, waits while the account is in Do not disturb, and is sent again only after the session was used in between. With an idle window under 8 days it comes later, a quarter of the window before the end. Migration 0043 adds `push_subscriptions.warned_at` for it, migration 0044 `notification_settings.voice` for the call push.

Every push is a declarative push message (`"web_push": 8030` of the Push API). Safari from iOS 18.4 and macOS 15.5 builds the notification from it and shows it even where Gelabber's service worker is gone or fails, so a push that the worker could not show no longer costs the subscription; the worker still gets it first and keeps one notification per conversation. Other browsers hand the same JSON to the worker as before. A tap on a notification that Safari showed by itself opens `APP_PUBLIC_URL` plus the conversation's path; without `APP_PUBLIC_URL` the message carries the path alone.

A message's notification shows its sender's picture where the browser shows one, and one that replaces an older notification of its conversation ends with "3 new messages"; a channel's is then titled by its place ("#general · Server"), as the messages may come from several people, with "Ada: …" before the count. An open page counts every message, also those that came within 5 seconds of the conversation's last notification and got none of their own. A push counts the pushes: a message that names nobody and is held back by the 30-second window above is not counted, so there the number can be lower than the messages that came; direct messages and mentions are each pushed and counted. For both the push carries only data for Gelabber's service worker: the path of an avatar this server stores (never a linked one on another host), which the worker fetches with the browser's session, and the text for the count. A notification that Safari builds by itself, a browser whose session has ended, a picture over 256 KiB or one that takes longer than 2 seconds keep Gelabber's icon. With "Inhalt in Benachrichtigungen verbergen" a notification still names neither the channel nor the server, and its text stays empty, without a count: the title says "New messages from Ada" once there are several; the picture stays, as it says no more than the sender's name.

## Account mail

With outgoing mail, new accounts confirm their address and people who forgot their password get a reset link. It is off until `SMTP_HOST` is set in `.env`; the API then sends through that relay (your mail provider, a transactional mail service, or a Postfix on the same network). Gelabber runs no mail server of its own.

```sh
SMTP_HOST=smtp.example.org
SMTP_USERNAME=gelabber@example.org
SMTP_PASSWORD=…
MAIL_FROM=Gelabber <gelabber@example.org>
APP_PUBLIC_URL=https://chat.example.org
```

- `SMTP_SECURITY`: `starttls` (default, port 587, the upgrade must succeed), `tls` (port 465) or `none` (port 25, only for a relay on a private network; refused together with `SMTP_PASSWORD`). `SMTP_PORT` overrides the port.
- `MAIL_FROM`: the sender. Most providers only accept addresses they host; set SPF/DKIM for its domain or the mails land in spam.
- `APP_PUBLIC_URL`: the address people open Gelabber at. The links in the mails point there, never at the host a request named, and so do beta invitation links (see Betrieb). It must be `https://` while `API_COOKIE_SECURE=true`. Since v0.10 the API checks it also without `SMTP_HOST`: a value that is not an http(s) URL, or `http://` while `API_COOKIE_SECURE=true`, now stops the API at start where it used to be ignored.

Then `docker compose up -d --no-deps --force-recreate api`. A wrong value stops the API at start with the variable's name; an unreachable relay does not, failed mails are logged (`account mail failed`, with the user id, never the address) and counted in `/metrics` as `gelabber_mail_failed_total{kind}` (`confirm_email`, `reset_password`, `beta_invitation`, the feedback mails and so on). While the newest mail the API handed to the relay failed, Betrieb → Konten says so above the list; the next mail that goes out clears it. Both are per API process and start from zero at a restart.

What changes with mail on:

- Registration answers the same whether or not the address already has an account ("check your inbox"), so it no longer tells strangers who is registered. A new address gets a confirmation link (valid 24 hours); a confirmed one gets a note that the account exists, with links to sign in and to reset the password, and the account does not change. A registration that nobody confirmed yet is replaced by the newer one (name, password, a fresh link), so a stranger who registers someone's address first never holds the password of the account its owner later confirms.
- An unconfirmed account cannot sign in. The right password answers "confirm your address first" and sends a new link. The link page asks for the account's password; with it the address is confirmed and that browser signed in. The link alone is not enough, so someone who registered a stranger's address cannot share the account the stranger confirms, and mail scanners that open links do not use it up. A wrong password counts like a failed sign-in and leaves the link usable.
- "Link erneut senden" under that refusal, and "Bestätigungsmail senden" when a Google sign-in found an unconfirmed account (`account_unverified`), mail a new link without a password (`POST /api/auth/verify-email/resend`, web and desktop app). The answer is the same `202` for every address; a link goes out only to an account that is unconfirmed and not disabled, and it still asks for the password. The Google refusal also offers "Passwort vergessen?", since a reset confirms the address too; after either, the Google sign-in connects to the account.
- "Passwort vergessen?" on the sign-in page mails a reset link (valid one hour, once) if the address has an account; the answer is the same either way. Setting the new password confirms the address, ends every session of the account on every device and signs this browser in. It also disconnects a Google account connected under another address, and any connected while the address was unconfirmed, since whoever knew or chose the old password may have connected it; the owner connects their own again under Sicherheit. Changing the password in the settings makes open reset links invalid.
- A sign-in from a device the account did not use in the last 90 days mails its owner ("New sign-in to your Gelabber account") the device, such as "Firefox on Windows", and the time, with a link to Einstellungen → Sicherheit. A device here is the client and the system, so a second Firefox on Windows sends nothing. The account's first sign-in sends none, and each account gets at most one such mail an hour (`gelabber_rate_limited_total{bucket="mail_new_sign_in"}`). The sign-in itself never waits for the mail.
- At most 5 mails per address and hour; further requests are answered as usual and nothing is sent (`gelabber_rate_limited_total{bucket="mail"}`). Confirmation links share one budget, whoever asks for them (registration, a refused sign-in, the button, an operator); reset links have their own. The links carry their token after `#`, so it does not reach proxy logs, and only its SHA-256 is stored.

Feedback adds four mails (a visitor's confirmation, operator notices, and the two "reply to your feedback" mails); see "Feedback" for who gets which.

Accounts that existed before migration 0021 count as confirmed. Accounts registered later while mail was off are unconfirmed and never got a link: once mail is turned on, their owners confirm once, by the link a sign-in or the button sends, or by a password reset. Betrieb → Konten shows them as "Nie bestätigt" (filter "Unbestätigt", which lists pending registrations too); see "Betrieb" for what an operator can do there. Without mail, registration signs in at once and answers `409` for a known address, as before.

Migration 0021 adds `users.email_verified_at` and the `account_tokens` table. As with every migration, an older API binary does not start against the migrated database; roll back with the backed-up snapshot pair as described below.

## Sign-in with Google

People can sign in with their Google account next to email and password ("Über Google anmelden" on the sign-in and register pages, and in the desktop app). It is off until both Google values are set; email and password stay available to everyone either way. Gelabber talks to Google through OpenID Connect directly, with no SDK, script or tracking from Google in the pages.

**In the Google Cloud console** (a project of your own):

1. Under "Google Auth Platform" (formerly "OAuth consent screen"), set the app name, a support address and your domain ("Branding"), and publish the app under "Audience" ("In production"). While it is in testing, only the test users listed there can sign in. Gelabber asks only for `openid`, `email` and `profile`, which need no entry under "Data Access".
2. Under "Clients" (or "Credentials" → "Create credentials" → "OAuth client ID"), create a client of type **Web application**. Its one **authorised redirect URI** is exactly `APP_PUBLIC_URL` followed by `/api/auth/oidc/google/callback`, for example `https://chat.example.org/api/auth/oidc/google/callback`. No JavaScript origin is needed. Google accepts `http://` redirect URIs only for `localhost`, so a public instance needs TLS (see "Behind TLS").
3. Copy the client ID and the client secret into `.env`:

```sh
APP_PUBLIC_URL=https://chat.example.org
OIDC_GOOGLE_CLIENT_ID=1234567890-abc.apps.googleusercontent.com
OIDC_GOOGLE_CLIENT_SECRET=…
```

Then `docker compose up -d --no-deps --force-recreate api`. Only one of the two values, or either without `APP_PUBLIC_URL`, stops the API at start with the missing variable's name. The API does not contact Google at start; it fetches Google's discovery document and keys on the first sign-in (cached 24 hours and 1 hour). If Google cannot be reached, the sign-in page shows that sign-in with Google failed, and the reason is logged (`oidc callback failed`). `OIDC_GOOGLE_ISSUER` stays empty; it exists for test setups.

- **Web sign-in works only at `APP_PUBLIC_URL`.** Google sends the browser back there, and the flow is tied to the browser that started it by a cookie only that address sees (`gelabber_oidc`, `Path=/api/auth/oidc`, 30 minutes, `HttpOnly`, `SameSite=Lax`). Opened at another address (the LAN IP, a second domain), the button answers `oidc_wrong_origin` and the page asks to open the instance's address. A proxy of your own must pass the original `Host` header through. The desktop app works with any address of the instance: it gets the result on a temporary port on `127.0.0.1` and proves with its own secret that it started the flow.
- **Transport:** as with password sign-in, the API signs in only over TLS with `API_COOKIE_SECURE=true`, on `localhost`, or with `API_ALLOW_PLAIN_HTTP=true`.
- **Registration:** a first sign-in that would create an account passes the same gate as registration with a password (`API_REGISTRATION`, see "Betrieb"). With `invitation`, the register page sends the beta invitation along, and a server invite link (`/invite/…`) admits the person as it does for registration; without a valid one, the person is sent back to the register page with "invitation required" or "invitation invalid", before the name step. Signing in to an existing account is never gated.
- **Rate limits:** every request of the flow, the return from Google included, counts against the per-address `auth` bucket (`API_RATE_AUTH_PER_MIN`).

**Which account a Google sign-in opens.** Google's account ID, not the address, identifies a connected Google account; the address only decides the first sign-in:

- A Google account connected before signs in to its Gelabber account, even if its Google address changed since.
- Google must report the address as verified. Otherwise nothing is created or connected (`email_unverified`), so no Google account (or another provider later) can claim someone else's address.
- A Gelabber account with that address whose address is **confirmed** (by account mail, or because it existed before account mail) gets the Google account connected and is signed in. With account mail on, its owner gets a mail that Google was connected.
- A registration with that address that nobody confirmed yet (account mail on) counts as no account: the Google sign-in takes it over after the name step, and the password whoever registered it chose no longer works, nor does its confirmation link. Otherwise a stranger who registered someone's address first would share the account its owner opens with Google.
- An account with that address that was **never confirmed** (registered while account mail was off) is refused (`account_unverified`): nothing proves that the person who chose its password owns the address. Without account mail, its owner signs in with the password and connects Google under Einstellungen → Sicherheit, which also marks the address confirmed when it is the Google address. With account mail, the sign-in page offers a new confirmation link and "Passwort vergessen?" instead (see "Account mail"); once the address is confirmed, the Google sign-in connects to the account.
- A disabled account is refused (`account_disabled`), also through a connected Google account, and is never taken over.
- Otherwise a new account is created: the person picks a display name once (Google's name is suggested) and has no password.
- The return from Google is used once and only in the browser that started it, so a link to a captured callback cannot sign anyone in to the sender's account (login CSRF), and an old callback answers `expired`.

**Connecting while signed in** (Einstellungen → Sicherheit, "Verbinden") needs the account's current password, counted like a failed sign-in when wrong, so a stolen session alone cannot add a permanent way in. With account mail on, the owner gets a mail that Google was connected. A Google account already connected to another Gelabber account is refused (`identity_taken`). If the browser signed in to another account meanwhile, the link is refused (`session_changed`).

**Accounts without a password.** An account created through Google has none; password sign-in answers "wrong email or password" for it. Its owner sets one under Sicherheit ("Festlegen"), which needs a sign-in less than 10 minutes old (the page offers to confirm with Google again), or with a password reset mail when account mail is on. Disconnecting Google ("Trennen") works only while the account has a password, so nobody locks themselves out; sessions stay signed in. Registering with a password for the address of a Google-only account behaves as for any existing address.

**Turning it off:** empty both values and recreate the API. The buttons disappear and nobody can sign in with Google any more, so accounts without a password need a reset mail (account mail on) to get back in. Connected Google accounts stay recorded and still show under Sicherheit, where they can be disconnected; setting the values again reconnects them as they were.

Logs name the provider, the account ID and the outcome, never an address, code or token. Migration 0033 makes `users.password_hash` optional and adds `user_identities` (connected Google accounts) and `oidc_flows` / `oidc_results` (sign-ins in progress, kept at most 30 minutes; their state and result codes are stored only as hashes). As with every migration, an older API binary does not start against the migrated database.

## Two-factor sign-in

People can protect their account with an authenticator app (Einstellungen → Sicherheit, "Authenticator-App"): signing in, with a password or with Google, then also takes a code from the app or one of ten one-time recovery codes. Nobody can set it up until `API_TOTP_KEY` is set in `.env`:

```sh
echo "API_TOTP_KEY=$(openssl rand -hex 32)" >> .env
docker compose up -d --no-deps --force-recreate api
```

The key encrypts each account's app secret in the database, so a copy of the database alone yields no codes. A value that is not 64 hex characters stops the API at start.

**Keep the key, and never change it.** Without the key, or with another one, the API cannot check app codes any more: everyone who turned two-factor sign-in on gets an error at the code step and the log names `API_TOTP_KEY`. Only their recovery codes still work. Store the key with your backups (see "Backup") but not in the same place as the database dump.

- **Wrong codes:** after five wrong ones in a row, an account's codes are refused for 15 minutes, also the right one. This counts per account, not per address.
- **Someone lost the app and the recovery codes:** check that the request comes from the account's owner, then turn two-factor sign-in off under Betrieb → Konten ("Authenticator-App abschalten"). The account gets a mail about it while account mail is on, and the action is in the audit trail (`accounts.totp_off`).
- **The only operator is locked out:** nobody can do it for their own account in Betrieb. Turn it off in the database, with your `POSTGRES_USER`, `POSTGRES_DB` and the account's address:

```sh
docker compose exec postgres psql -U gelabber gelabber -c "
  DELETE FROM user_totp USING users
  WHERE users.id = user_totp.user_id AND users.email = 'lena@example.org'"
```

- **Password reset:** a reset link sets a new password, but signing in still takes the code.

Migration 0091 adds `user_totp` and `user_recovery_codes`. As with every migration, an older API binary does not start against the migrated database.

Migration 0093 (GEL-287) adds `users.deactivated_at` and a `restore` flag to `oidc_flows` and `oidc_results`.

## Passkeys

People can add passkeys and security keys (Einstellungen → Sicherheit, "Passkeys") and sign in with them without a password, or use one in place of the authenticator code. A passkey checks the person (fingerprint, face, screen lock or PIN) as well as the device, so a sign-in with one counts as two-factor. Passkeys need `APP_PUBLIC_URL` (see "Account mail"); without it they are off and the pages do not offer them.

- **The relying party is the host of `APP_PUBLIC_URL`.** Browsers create a passkey for that domain and offer it only there, so people must open Gelabber at that address; at the LAN IP or another domain the browser has no passkey to offer. An IP address as `APP_PUBLIC_URL` turns passkeys off (the log says `passkeys are off`). Browsers allow passkeys only over `https://`, or `http://localhost`.
- **Changing the domain makes every registered passkey stop working.** They stay in the account's list but cannot sign in any more (`passkey_rejected`). Everyone then signs in another way and adds a passkey again. Before a move, make sure people keep a password or a connected Google account; the API never lets an account remove its last way to sign in.
- **A lost device:** the owner removes its passkey under Einstellungen → Sicherheit after signing in another way. The owner gets a mail whenever a passkey is added, while account mail is on.
- **Limits:** 20 passkeys per account. Sign-in requests count in the same per-address window as a password login (`API_RATE_AUTH_PER_MIN`).

Migration 0095 adds `user_passkeys` (each passkey's public key and name; nothing secret) and `passkey_ceremonies` (sign-ins in progress, kept at most 5 minutes, stored only as hashes). As with every migration, an older API binary does not start against the migrated database.

Migration 0096 (GEL-291) adds `users.deletion_due_at`, `users.deletion_keep_messages` and `users.purged_at`, and lets a purged account's username be its id. From v0.22 on, a person's own deletion waits `API_ACCOUNT_DELETION_GRACE_DAYS` (default 14) before the purge; set it to `0` to keep the immediate deletion of v0.21 (see "Account data"). Deleted accounts now leave a tombstone row in `users` (no name, address, password or settings); accounts purged before the upgrade are gone as before. **Update your privacy text** if it says that deleting an account removes everything at once: see `deploy/compose/legal/README.md`.

## Database connections

The API keeps two pools of Postgres connections:

- `API_DB_MAX_CONNECTIONS` (default 20) for requests, sign-ins and the worker that hands new messages to the gateway.
- `API_DB_GATEWAY_CONNECTIONS` (default 10) for the checks of open WebSockets. A socket's session and access are checked before it writes a batch of events, on every frame the client sends except heartbeats, whiteboard cursors and leaving a channel, and on a timer (once a second while in a voice channel, otherwise every 10 seconds). Sockets that wait to write messages, typing, presence, voice or whiteboard changes of the same server at the same moment are checked together, in one transaction; `API_WS_SHARED_CHECKS=false` gives each its own again. With their own pool, thousands of sockets cannot hold up requests or the delivery of new messages; when the sockets wait for this pool, each check carries more events at once. `0` puts the checks back into the main pool.
- Open files: every connection is one. The API raises its soft limit to 4,096 at start (Docker's default is 1,024), or to the hard limit if that is lower. A higher soft limit set with Compose's `ulimits` is kept; each request under way costs the API about 170 kB of memory.

The stack runs one API process, so keep both together well below Postgres' `max_connections` (100 in the bundled Postgres). After changing them, recreate the API: `docker compose up -d --no-deps --force-recreate api`.

### Frames from WebSockets

Each WebSocket has a budget for the frames its client sends, so one client cannot keep the gateway pool busy or flood a channel or server with typing, voice or presence frames that every member then has to receive. The budget applies before the socket's check, so a frame over it costs no database or Redis work. Each budget refills per minute up to its burst; `0` per minute turns it off, a burst is at least 1:

- `API_RATE_WS_FRAMES_PER_MIN` (default 1200) and `API_RATE_WS_FRAMES_BURST` (300): all frames. Past the budget the socket stops reading until it refills; the client's frames wait in the connection and none is lost. Leaving a channel, and entering one together with others of the same server, counts a sixteenth. The burst covers a reconnect, which subscribes to every text channel of the open server and every direct message at once.
- `API_RATE_WS_TYPING_PER_MIN` (30) and `API_RATE_WS_TYPING_BURST` (10): typing frames. Past the budget they are dropped; the apps repeat them every 3 seconds while someone types.
- `API_RATE_WS_SIG_PER_MIN` (120) and `API_RATE_WS_SIG_BURST` (20): voice frames (join, leave, camera or screen on and off, mute, deafen, watching a Live). Past the budget they wait like other frames.
- `API_RATE_WS_PRESENCE_PER_MIN` (30) and `API_RATE_WS_PRESENCE_BURST` (10): presence frames (away, back online). Each change is sent to every member of every server the user is in. Past the budget they wait like other frames.

The socket stays open either way and gets no error, so the apps do not reconnect. Frames that had to wait count as `gelabber_rate_limited_total{bucket="ws_frames"}`, `{bucket="ws_sig"}` or `{bucket="ws_presence"}`, dropped typing frames as `{bucket="ws_typing"}`.

## Public pages

An instance can publish a landing page and the legal pages Impressum, Datenschutz (privacy) and Nutzungsbedingungen (terms), in German and English. They are static HTML. The legal pages have no script; the landing page loads two from the instance itself, for its light or dark design and for what moves and answers there, and reads in full without them. The web container builds them at every start from values in `.env` and text files in `deploy/compose/legal/`; Gelabber ships no legal texts of its own. With none of it set, `/` goes to sign-in, no links to these pages appear, and only the help pages and the page on accessibility are published.

The help pages (`/de/hilfe`, `/en/help` and three pages below each: microphone, Go Live, invites) come with the web image and need no value, so every instance has them. "Hilfe" ("Help") in the account menu opens them. The page on keyboard use and accessibility (`/de/barrierefreiheit`, `/en/accessibility`) is there on every instance too and cannot be replaced. It describes Gelabber and is not a legal accessibility statement; if you need one, write your own. The settings under "Darstellung" ("Appearance"), the help and the public pages link it.

| Page | German | English |
|---|---|---|
| Landing | `/de/` | `/en/` |
| Impressum | `/de/impressum` | `/en/imprint` |
| Datenschutz | `/de/datenschutz` | `/en/privacy` |
| Nutzungsbedingungen | `/de/nutzungsbedingungen` | `/en/terms` |
| Feedback | `/de/feedback` | `/en/feedback` |
| Help | `/de/hilfe` | `/en/help` |
| Accessibility | `/de/barrierefreiheit` | `/en/accessibility` |

Values, all empty by default (commented in `.env.example`):

| Variable | Use | When empty |
|---|---|---|
| `GELABBER_LANDING` | `true` turns the landing page on | `/` goes to sign-in; `/de/` and `/en/` show the app's not-found page |
| `GELABBER_OPERATOR_NAME`, `GELABBER_OPERATOR_STREET`, `GELABBER_OPERATOR_CITY`, `GELABBER_OPERATOR_EMAIL` | Impressum: operator (person or company), street and number, postcode and city, email | Any one missing: no Impressum |
| `GELABBER_OPERATOR_PHONE` | Impressum phone line | the line is left out |
| `GELABBER_CONTENT_RESPONSIBLE` | Impressum "Verantwortlich für den Inhalt", one line with name and address | operator name, street and city |
| `GELABBER_REPORT_EMAIL` | address for reporting content, in the Impressum | `GELABBER_OPERATOR_EMAIL` |
| `GELABBER_SOURCE_URL` | "GitHub" and "Code on GitHub" on the landing page | the Gelabber repository on GitHub |
| `GELABBER_OPERATOR_GUIDE_URL` | "Documentation" on the landing page | this file on GitHub |
| `GELABBER_STATUS_URL` | a status page you run elsewhere; the app's card "Server antwortet nicht" links it as "Status ansehen" ("View status") in a new tab, and the desktop app opens it in the browser | the card has no such link |
| `APP_PUBLIC_URL` | the same value as for account mail; absolute canonical and language links, and the sitemap | those links and the sitemap are left out |

An email value that is not a plain address (`name@host`, nothing after it), or a URL value that does not start with `http://` or `https://`, is treated as empty, and the log warns. `GELABBER_STATUS_URL` must also be printable ASCII without spaces, `"` or `\` (write an international domain in its `xn--` form), because it is written into `/public-pages.json` as it is. Host the status page outside this instance, or it is down whenever the app is.

Text files in `deploy/compose/legal/`, mounted read-only into `web` (details in `legal/README.md`; `.gitignore` keeps them out of commits):

- `privacy.de.html`, `privacy.en.html`: Datenschutz / Privacy.
- `terms.de.html`, `terms.en.html`: Nutzungsbedingungen / Terms.
- `imprint.de.html`, `imprint.en.html`: optional sections added to the end of the Impressum, such as a register entry or a VAT ID.

They are UTF-8 HTML fragments (headings from `h2`, paragraphs, lists, links), inserted as they are. Without a file in either language the page is not published. A file in one language only is shown under both languages' addresses, with a notice that the text exists only in that language.

What is left out when something is missing: a page that is not published has no file, so its addresses show the app's not-found page and no link to it appears, neither on the public pages nor under the sign-in card. Placeholders are never shown. The landing page can be on without an Impressum (outside Germany one may not be needed); the log then warns.

- **Who sees the landing page:** `/` serves it only to visitors without a session cookie and without a query string, in German when the browser's first language is German, otherwise in English. Signed-in people get the app as before.
- **Search engines:** `/robots.txt` allows only `/`, `/de/`, `/en/` and the published legal pages while the landing page is on, and points to `/sitemap.xml` when `APP_PUBLIC_URL` is set. The sitemap lists the help pages and the page on accessibility too. It disallows `/de/feedback` and `/en/feedback`, which the sitemap does not list either. With the landing page off it answers `Disallow: /`.
- **`/public-pages.json`** says which pages are published (the help pages under `help`), and holds `status_url` when `GELABBER_STATUS_URL` is set; the sign-in pages and the desktop app read it for their links.
- **Proxies:** the bundled Caddy and `Caddyfile.homelab` already hand these paths to `web`; a proxy of your own needs no change either, as long as it sends everything that is not `/api`, `/ws` or `/media` to `web`.

**The feedback form** (`/de/feedback`, `/en/feedback`) lets visitors without an account send feedback to the operators (see "Feedback"). It is static HTML without script like the legal pages, and it is published only when all three hold:

- the landing page is on (`GELABBER_LANDING=true`); the landing page's footer and the legal pages' side navigation link the form;
- account mail is on;
- `API_OPERATOR_EMAILS` names at least one address.

The web container cannot ask the API, so it learns the last two from `GELABBER_ACCOUNT_MAIL` and `GELABBER_FEEDBACK_OPERATORS`, which `compose.yaml` derives from `SMTP_HOST` and `API_OPERATOR_EMAILS` (only the flags, never the addresses). A flag is on as soon as its key is not empty, even when the API finds no usable value in it (a blank `SMTP_HOST`, an `API_OPERATOR_EMAILS` of only commas); the form is then published but its posts end in a 404, so leave an unused key empty. After changing either key, apply it with `docker compose up -d api web`. A web container run without the bundled compose file shows no form.

How the form works: it posts to `/api/public/feedback`, which refuses posts from other sites and counts 5 posts per client address and hour. The visitor gets a mail with a confirmation link, valid 24 hours; only opening it delivers the entry to the operators, and the confirmation page thanks them. Opening the link again within the 24 hours lands on the same page and changes nothing. Entries nobody confirmed are deleted after the 24 hours. The mail never quotes the visitor's text, because anyone can make the form mail any address.

The confirmation token sits in the link's query string (`/api/public/feedback/confirm?token=…`), because a page without script cannot read it from after `#` as the other account mails do. The API logs only the path, but a proxy that logs query strings logs the token. It is used for nothing but confirming that one entry, and only within its 24 hours.

Apply a changed value with `docker compose up -d web`. The pages are built only at start, so after editing a text file run `docker compose restart web`. Check the result with `docker compose logs web | grep public-pages`: every page that is left out has one line naming the reason (the missing values or files), and the last line lists the published legal pages and, when it is on, the feedback form.

## Betrieb

"Betrieb" is the operator area of the web app (`/operator`; the old address `/betrieb` forwards there): beta invitations, accounts, servers, reports, feedback, usage and the notice of this instance. Only operators see it; other accounts get `404` from `/api/operator/*`, as if it did not exist. The native app has no operator pages; its user menu opens them in the browser.

**Operators** are named in `.env`, never in the app:

```sh
API_OPERATOR_EMAILS=lena@example.org,tom@example.org
```

- Register the accounts first, then list their addresses and recreate the API (`docker compose up -d --no-deps --force-recreate api`). Addresses are compared without regard to case. An entry that is not a valid address stops the API at start.
- With account mail on, an address counts only once its account has confirmed it. With mail off, nothing proves who owns an address: whoever registers a listed address first holds operator rights. Register operator accounts before you list them, and keep mail on for a public instance.
- Removing an address from the list and recreating the API takes the rights away. Nobody can grant them in the app, and operators cannot disable each other.

**Contact for objections** is set with `API_OPERATOR_CONTACT`:

```sh
API_OPERATOR_CONTACT=mailto:abuse@example.org
```

- Either `mailto:` with one address, or an `https://` page such as a contact form. Any other value stops the API at start.
- People whose server is blocked or delisted, or whose account is disabled, see it next to the reason and the end date, and so does the mail they get about it. Without it, the apps and the mail point to the imprint (`/de/impressum`, `/en/imprint`; see "Public pages").
- Replies to that mail go to the `mailto:` address, or else to the first address of `API_OPERATOR_EMAILS` in alphabetical order.

**Registration** is set with `API_REGISTRATION`:

- `open` (default): anyone may register; invitation codes are ignored.
- `invitation`: a new account needs one of two codes, and registration without one answers `403 invitation_required`. The first is a beta invitation an operator creates under "Beta-Einladungen": once, optionally for one address, valid for 1, 7 or 30 days or without end, and sent by mail when account mail is on and an address is given. Its link is `APP_PUBLIC_URL/register?invitation=<code>` (without `APP_PUBLIC_URL`, the address the operator's browser used). The second is the invite link of a server that is not blocked, so the people a group founder invites can register too; registering does not use up the invite. An unknown, used, revoked, expired or wrong-address code answers `410 invitation_invalid`. Existing accounts sign in as before.

The page shows the mode but cannot change it; change `.env` and recreate the API.

**Minimum age** is off by default. With `API_MIN_AGE` set to a whole number from `1` to `99` (for example `16`), "Registrieren" and the name step of a provider sign-in show a required checkbox "Ich bin mindestens 16 Jahre alt", and the API refuses a registration without it (`422 {"age_confirmed":"required"}`). No birth date is asked or stored; the account stores when it confirmed (`users.age_confirmed_at`). Any other value stops the API at start.

**Terms and privacy policy:** while terms or a privacy policy are published (see "Public pages"), both registration forms say "Wenn du ein Konto anlegst, akzeptierst du die Nutzungsbedingungen und die Datenschutzerklärung" with links, and the account stores when it registered so (`users.terms_accepted_at`, also in its data export). Without published pages the line is not shown and nothing is stored. Migration 0092 adds both columns.

**Common passwords:** registration, password change and password reset refuse the 10,000 most common passwords (any case) with "Dieses Passwort ist zu verbreitet. Wähle ein anderes." The list ships with the API (`backend/shared/data/common-passwords`); no outside service is asked. Existing passwords keep working.

**Blocking, delisting and disabling** each need a reason (at most 500 characters) and may have an end date. The person affected reads the reason, the end date and the contact (`API_OPERATOR_CONTACT`) in the app, and gets them by mail while account mail is on: the owner of a blocked or delisted server, the holder of a disabled account. A measure taken again while it holds changes nothing and mails nobody. At its end date the API lifts the measure within a minute, as unblocking, relisting or enabling would; the audit row of that lift names the operator `system`, has no `operator_id` and has `{"expired": true}` in `detail`. Unblocking, relisting and enabling by hand clear the reason and the end date.

**Official messages** (Konten, "Offizielle Nachricht senden") go to one account: Markdown like a message, at most 2000 characters. The account reads them in a conversation "{instance} (Operator)" at the top of its direct messages, with the instance named by the host of `APP_PUBLIC_URL`, and cannot reply there; with `API_OPERATOR_CONTACT` set it offers that contact instead. A new one counts as unread and notifies like a DM, whatever the account set for message requests. The account never sees which operator wrote; the operators' list shows the sender. No account can name itself "… (Operator)". Blocking, delisting and disabling can post their notice there as well as by mail. A disabled account reads its messages once it is enabled. Migration 0078 adds the table `operator_messages`.

**Disabling an account** (Konten) ends all of its sessions at once: open sockets close, voice seats and media tickets end, and its cookies stop working. Sign-in with the right password then answers `403 account_disabled` with the reason, the end date and the contact, and password reset and address confirmation do not sign it in either. A wrong password still answers `401 invalid_credentials`, so the answer tells nothing to someone who does not know the password. Its messages and its servers stay as they are; a server it owns keeps working for its members. Enabling it restores sign-in.

**Unconfirmed addresses** (Konten, filter "Unbestätigt"): a pending registration, or an account registered while account mail was off ("Nie bestätigt"; while mail is still off it shows as active, since nothing asks for the confirmation then). Its menu has up to two actions. "Bestätigungsmail senden" mails a new link, as a sign-in would; it needs account mail and comes out of the address's 5 confirmation mails an hour (`429` past them). "Adresse als bestätigt markieren" confirms the address without a link and drops the open ones. Do that only after you checked with the person who owns the address: the account keeps the password whoever registered chose, and a confirmed account also takes a Google sign-in with that address, which is why Google refuses an unconfirmed one. A pending registration does not get it: its password is replaced by anyone who registers the address again, so nobody can vouch for it, and its owner gets a new link instead (the API answers `422 {"account":"pending"}`). A disabled account gets neither action (`422 {"account":"stale"}`).

**Turning two-factor sign-in off** (Konten, "Authenticator-App abschalten", only on accounts that have it on) lets an owner back in who lost the app and the recovery codes: signing in then takes only the password or Google again, and the old recovery codes stop working. The account gets a mail. Check who asks first, because this removes a protection the owner chose. Operators cannot do it for their own account (`422 {"account":"self"}`); another operator can, or see "Two-factor sign-in" for the database.

**Blocking a server** (Server, or Meldungen) closes it for everyone, its owner included: every request answers `403 server_blocked`, members in voice are removed, open sockets get `{"op":"err","e":"server_blocked"}`, and its invite links answer as invalid. It stays in its members' server list with a notice that names the reason, the end date and the contact; members can still leave it and the owner can still delete it. Its open reports are closed as actioned. Unblocking restores access; nothing was deleted. **Delisting** only removes a server from the directory and closes its open reports; its members notice nothing, its owner gets the mail, and only an operator (or its end date) lets it be listed again.

**Feedback** from people and visitors is read and answered under "Feedback"; see the section "Feedback".

**Notice** (Hinweis) tells everyone signed in about maintenance or an outage. An operator picks Wartung (maintenance) or Störung (outage), writes the text in German and in English (plain text, at most 500 characters each; markup and links show as typed) and may give a start and an end. Within seconds every open web and desktop client shows it as a card under the top bar, in the viewer's language; a maintenance with a start is titled with its date and time in the viewer's time zone. Clients that were offline fetch it when they reconnect. Each person can close it; it stays closed in that browser or app until an operator publishes again, because every publish, a changed text included, makes a new notice. After its end the notice hides by itself. "Entfernen" takes it down for everyone. One notice is active at a time; there is no history page. Clients older than this version, and this version against an older server, simply show no notice.

**Reports** come from members of a server and, while the directory is on, from anyone who can see its listing (`POST /api/servers/{id}/reports`, at most 10 per account and hour; see "Verzeichnis"). Owners never see them; operators close them under "Meldungen".

**Audit:** every operator request that succeeds writes a row to `operator_audit`, reads included (`*.list` with the search in `detail`). Opening the area writes none, nor does changing your own settings there, nor loading the image or the diagnostics of a feedback entry, nor disabling an account that is disabled already. Any other request that changes nothing, such as blocking a server twice, writes a row with `"changed": false` in `detail`. Rows are never purged, and there is no page for them. Read them with SQL (with your `POSTGRES_USER` and `POSTGRES_DB`):

```sh
docker compose exec postgres psql -U gelabber gelabber -c "
  SELECT created_at, operator_email, action, target_user, target_server,
         target_report, target_invitation, target_feedback, detail
  FROM operator_audit ORDER BY created_at DESC LIMIT 50"
```

The actions are `invitations.list|create|revoke`, `accounts.list|disable|enable|resend|confirm|delete|message|messages` (a confirm records `changed`; a delete records the note and, per server the account owned, whether it was handed over and to whom or deleted; `message` records the id of an official message, never its text, and `messages` is reading the ones an account was sent), `servers.list|delist|relist|block|unblock|transfer|members` (a transfer records the note and the former and new owner; `members` is the list of members who could take a server over), `reports.list|resolve`, `feedback.list|read|reply|done|reopen|delete`, `notice.publish|remove` (`detail` names the notice and, on publish, its kind; reading the notice is not audited, since everyone signed in reads it) and `usage.read`. The targets carry no foreign keys, so a row outlives the account, server, report or feedback it names. Each row is also logged by the API.

**Badge.** An operator can show "Betreiber" on their profile card: Betrieb → Konten → "Abzeichen im Profil zeigen", off at first and each operator's own choice (GEL-106). It shows only while the account is an operator.

**Usage** (Auslastung) shows numbers from the database, from Redis (who is in voice and live) and from this one API process (open sockets). Media-server numbers (rooms, peers, forwarded bytes) are not there: they stay in Grafana, on the dashboard under "Metrics" (SFU rooms, SFU peers, Forwarded RTP).

Migration 0032 adds the columns and tables for this. Migration 0053 adds `operator_notices` for the notice operators publish under Betrieb (GEL-308). Migration 0073 adds the end dates and the delisting's reason (GEL-176). Migration 0127 adds the badge's switch (GEL-106). As with every migration, an older API binary does not start against the migrated database.

## Feedback

People tell the operators of the instance what they notice, and operators answer:

- **Signed-in people** pick "Feedback geben" in the user menu of the web or desktop app: an idea, a problem or praise, a text of up to 4,000 characters and one optional image. With a problem they can also send the diagnostics of their last call (off by default; the dialog shows the content, which holds no addresses and no device names); operators download them with the entry. Under Einstellungen → Feedback they read their entries as small threads, see the operators' replies (an unread reply puts a dot on the user menu and on the entry) and answer. Replies read "Betreiber" / "Operators", never an operator's name.
- **Operators** read them under Betrieb → "Feedback", next to Meldungen: filter open or done entries and by kind, open one (sender, time, kind, text, image, technical details, thread), reply, mark it done or open it again, or delete it as spam. The sidebar counts the open entries.
- **Visitors without an account** use the public form at `/de/feedback` and `/en/feedback` (see "Public pages"). Their entry reaches the operators only once they confirmed their address.

There is no switch: feedback is on whenever `API_OPERATOR_EMAILS` names at least one address, and off (no menu item, no settings area, `404` from `/api/feedback*`, except `GET /api/feedback/status`, which answers `enabled: false`, and from `/api/operator/feedback*`) while it names none. An address listed before its account exists already turns it on, so people can send feedback that nobody can read yet; register the operator accounts first, as for Betrieb.

**What is sent along** with an entry from the apps, shown in the dialog before sending: the app (web or desktop), the operating system, the app version, the interface language and the page path without query or fragment. With a problem, and only when ticked, the diagnostics of the last call as JSON (at most 256 KiB): measurements, the audio and video settings and the browser's name and version. Nothing else: no logs, no addresses, no device names. The public form sends only the kind, the text, the address and the form's language.

**Images:** one PNG, JPEG or WebP of at most 5 MB per entry, none on replies or in the public form. They are stored in the bucket under `feedback/{user}/` and delivered like attachments, so `ATTACHMENT_DELIVERY` applies, and they count against the daily upload quota (`API_UPLOAD_QUOTA_BYTES_PER_DAY`) and the `up` bucket. Loading an image writes no audit row.

**Limits:**

| Bucket | Limit | Per | Counts |
|---|---|---|---|
| `feedback` | 5 per hour | account | new entries from the apps |
| `feedback_reply` | 30 per hour | account | a person's replies |
| `feedback_public` | 5 per hour | client address (IPv6 per /64) | posts of the public form |
| `mail_feedback` | 5 per hour | address | confirmation mails of the public form |
| `mail_notice` | 30 per hour | address | operator notices and "there is an answer" mails |
| `feedback_form_hour`, `feedback_form_day` | 20 per hour, 100 per 24 hours | the whole instance | posts the public form accepts |

Refusals are counted in `gelabber_rate_limited_total{bucket=…}` under these names. Over all visitors together, the public form accepts at most 20 posts per hour and 100 per 24 hours (a post is accepted when it stores an entry and sends its confirmation mail), so your relay sends at most 100 confirmation mails a day, whoever posts from however many addresses. The API counts them from the `feedback` table, so a restart does not reset them and several API processes share them. Past either ceiling the visitor lands on the form's error page, nothing is stored and no mail is sent; the API logs `feedback form: hourly ceiling reached` or `feedback form: daily ceiling reached` at info, without any address, and counts the refusal under `feedback_form_hour` or `feedback_form_day`. Feedback from the apps is not affected. The form opens again by itself as the oldest posts leave the window; if the lines keep showing up, someone is posting from many addresses, and you can block the sources at your proxy. At most 200 visitor entries wait for their confirmation at once; past that the form answers with its error page and the API logs `feedback: too many pending entries`. Operator replies have no bucket of their own.

**Mails**, while account mail is on (see "Account mail"):

| Mail | To | When |
|---|---|---|
| Confirmation | the visitor | after posting the form; the link is valid 24 hours |
| New feedback / new reply to feedback | every operator whose account has confirmed its address and is not disabled | an entry arrives (from a visitor: once confirmed), or its sender replies |
| Reply to your feedback | the sender's account | the first operator reply the person has not read yet |
| Reply to your feedback (with the text) | the visitor | every operator reply |

Operator notices quote the first three lines of the text (at most 300 characters) and link the entry in Betrieb. The "there is an answer" mail to an account does not quote the reply; it points to Einstellungen → Feedback, and further replies send no mail until the person has read them. Replies to a visitor go out by mail, quoting the reply; the visitor cannot answer by mail and is pointed to the form. With account mail off, operators can still reply to accounts, but not to visitors, and nobody gets mail.

**Deleting** an entry under Betrieb removes its text, image and thread for good. **Audit:** the actions `feedback.list|read|reply|done|reopen|delete` (see "Betrieb"); a reply records its length and whether it went out by mail, a delete the kind, the client, whether there was an image and the number of messages, never the text or an address.

Migration 0036 adds the `feedback` and `feedback_messages` tables and `operator_audit.target_feedback`.

## Verzeichnis

The server directory "Entdecken" lets owners list their servers so that other accounts of this instance can find and join them. It is off by default. Turn it on in `.env` and recreate the API:

```sh
API_DIRECTORY=true
docker compose up -d --no-deps --force-recreate api
```

While it is off, `GET /api/directory` answers `enabled: false`, the apps show no compass tile, "Verzeichnis" in the server settings says that it is off, and the listing routes (`/api/directory/listings*`, `/api/servers/{id}/listing`) answer `404`. Listings, requests and reports already stored stay in the database. The queue routes (`/api/servers/{id}/join-requests…`) keep answering, and the apps show the queue to whoever answers it, so pending requests can still be accepted or declined; operators can still delist servers. Turning it on again shows the listings as they were.

**Listing** is opt-in per server. Only the owner lists a server, under server settings → "Verzeichnis", with a description (at most 300 characters), a language from a fixed list (`de`, `en`, `es`, `fr`, `it`, `nl`, `pl`, `pt`, `tr`, `uk`), a topic from a fixed list (Gaming, Musik, Kunst, Technik, Lernen, Community, Sonstiges; servers listed before v0.30 have Sonstiges) and a join mode: "Offen" (anyone joins at once) or "Auf Anfrage" (a request queue). A server that nobody listed never appears anywhere. The join mode says nothing about invite links. While a server can be found, all its members see so on the overview and in the server menu, with the join mode.

**Approval for new members** (migration 0141) is a setting of its own under server settings → "Einladungen", for the owner, off at first and independent of `API_DIRECTORY`. With "Neue Mitglieder brauchen eine Freigabe" on, an invite link leads to a request to join, and the directory takes only requests as well. Links made by the owner or by members who may moderate members still let people join at once.

**What non-members see** is only the listing: name, icon, description, language, topic, member count and join mode. No owner, channels, members or messages. The directory is for signed-in accounts only; signed-out visitors and the landing page show nothing of it. A listing is hidden from everyone while its server is delisted or blocked, and from the people banned from that server, for whom every directory route of it answers `404`. A kicked (not banned) person can join again through the directory.

**Requests to join**, from the directory or an invite link, go to the owner and to members whose role holds "Mitglieder moderieren". While requests wait, the server's tile shows how many, and the server menu and the overview lead to them. They accept or decline them in server settings → "Verzeichnis", one by one or all at once ("Alle ablehnen"); a decline shows the requester "Nicht angenommen", and the same person cannot ask that server again for 7 days. In the listing form the owner can ask people a question and require a message ("Frage an Anfragende", "Nachricht erforderlich"; migration 0137). A ban removes the person's request. While a request is pending, the people who answer it can open the requester's profile and send them a message request ("Rückfrage stellen"); the dialog to ask says so. "Verlauf" shows for 30 days who accepted or declined whom; the text of a request is deleted with the decision, and a job deletes older entries (migration 0135, `server_join_decisions`).

**Their own requests** are on a page of their own, "Deine Anfragen" (`/join-requests`), linked from "Entdecken" and from "Server hinzufügen": what waits, and what was declined in the last 7 days. People can withdraw a request there also after the server left the directory or while the directory is off. A decline is announced to them in the app and as a push, with the server's name and the date from which they can ask again, but not who declined; someone who was banned is told nothing.

**Notices of new requests** reach the same people in the app and as a push. The first request of a server is announced at once, the ones after it together, at most once per server in five minutes. They follow the server's mute and level as messages do, and name the person but not their text.

**Limits**, per account:

- 10 joins and requests to join per hour together (`dir_join` in `gelabber_rate_limited_total`), then `429 rate_limited`;
- 60 searches and result pages per minute (`dir_search`), then `429 rate_limited`;
- 10 pending requests across all servers, and 100 pending requests per server, then `409 join_requests_full`;
- 10 reports per hour (`report`), shared with reports made from inside a server.

**Reports:** "Melden" on a listing files a report through the same route as from inside a server, and it lands under Betrieb → "Meldungen" like any other. Anyone who can see the listing may report it, members or not. The report keeps a copy of the listing as it was then (name, icon, description, language, topic and join mode), so a later edit by the owner does not change what was reported; it is stored in `reports.snapshot`. Owners never see reports.

**Delisting** is under Betrieb → "Server": "Aus dem Verzeichnis nehmen" hides the listing at once and closes the server's open reports as actioned. Members notice nothing, and pending requests stay in the queue. The owner can still edit the listing, but it stays hidden and the settings say that the operator took it out, with the reason, the end date and the contact (for the owner and members with "Server verwalten"); only an operator, or the end date, lets it back in ("Wieder zulassen"). It then shows again if the owner still has it listed. Blocking a server hides its listing too.

Migration 0035 adds the tables for this (`server_listings`, `server_join_requests`).

## Bans

A server ban applies to one account. `server_bans` stores the server, the account, who banned it, when and the optional reason; Gelabber stores no IP address and no device data for a ban. The banned account cannot join through an invite link, the directory or a join request.

A second account of the same person is a new account and can join through any link that still works. A ban therefore deletes the invite links the banned account made, and the ban section in the server settings offers "Alle aktiven Einladungslinks widerrufen" to members who may manage the server. To keep a person off the whole instance, an operator disables the account under Betrieb → "Konten"; that, too, stops only that account.

Moderators ban from a member's menu, from several selected members at once (up to 50, `POST /api/servers/{id}/bans`), from a join request and from the menu of a message by a former member. `POST /api/servers/{id}/ban` bans a single account.

## Account data

Under Einstellungen → Sicherheit people see their signed-in devices, export their data and delete their account. There is nothing to turn on; the settings are how long an export is kept, how large it may get, and whether unused accounts are deleted.

**Signed-in devices.** Each session records a client (desktop app, Firefox, Chrome, Edge, Safari, another browser) and an operating system, read from the `User-Agent` of the request that signed in. Only these two codes and a short version ("133" for a browser, "0.22" for the desktop app) are stored, never the `User-Agent` itself, an IP address or a location. Sessions from before the upgrade show as an unknown device until their next renewal fills them in. Each account also keeps when it last used each kind of device (client and system, nothing else) after the session has ended, until the account is deleted. A device it had not used for 90 days is marked "Neu" for 24 hours after it signs in; with account mail on, the owner gets a mail too (see "Account mail"). Signing out one device ends its sockets, media tickets and push notifications at once, as "Überall abmelden" does for all of them.

**Data export.** A request queues an archive (a ZIP) that the API builds in the background. The person chooses its parts, all of them at first, and `README.txt` in the archive lists what was chosen and what was not:

- **Account and profile:** the account's details and settings, in which weeks it was active on which server, its profile images, the feedback it sent with the replies to it (`feedback.json`; replies read "operators", without names), the official messages the operators sent it (`operator_messages.json`, without names), and its requests to join a server (`join_requests.json`): those that wait, with their text, and those accepted or declined in the last 30 days, without who decided.
- **Messages:** every message it wrote (in servers and DMs, also in servers it has left), the reactions it gave, its votes in polls, which messages it saved or pinned, and when it last opened the pin list of each channel. Without the files, a message still names its attachments.
- **Files I sent:** the files in those messages, and the images of its feedback under `feedback/`.
- **Servers I own:** one `servers/<id>.json` per server with its categories, channels and who has access, roles with their permissions, and the server settings. It says nothing about the members, only how many single members a limited channel is opened to.

Other people's messages, push keys, the password hash and session tokens are not part of it.

- One request per 24 hours; a failed export can be requested again at once. After the 24 hours "Neuer Export" stands beside the download, and a new request deletes the previous archive. With account mail on, the person gets a mail when the archive is ready; without it, the page shows when it is ready.
- The archive is stored in the bucket under `exports/{user}/` and downloaded only by its signed-in account (like an attachment, so `ATTACHMENT_DELIVERY` applies). It is kept for `API_EXPORT_RETENTION_HOURS` (default `168`, 7 days; 1 to 720, other values stop the API at start), then deleted within seconds. Change it in `.env` and recreate the API (`docker compose up -d --no-deps --force-recreate api`); archives that are ready already keep their expiry.
- The API writes the archive to a temporary file in the container (`/tmp`) before uploading it, one export at a time. Leave room on the Docker host's disk for the largest archive; the file is removed when the upload ends or fails. An archive may be at most `API_EXPORT_MAX_BYTES` (default `10737418240`, 10 GiB; a positive number of bytes, other values stop the API at start). A larger export fails at once without further attempts, and the person reads that the archive would be larger than this limit and can leave out their files.

**Deactivating an account** (Einstellungen → Sicherheit → Kontodaten) is the reversible step before deletion. It asks for the same confirmation and is refused while the account owns a server. Every session ends at once; messages, files, memberships and friends stay. Others see the account as deactivated on its profile card and in member lists, and cannot open a new DM with it, send it a friend request or hand it a server. Signing in again offers "Konto wiederherstellen", and then everything is as before. The operator account list shows it as "Deaktiviert" (filter "deactivated"). An operator's block wins: a disabled account cannot restore itself. With `API_ACCOUNT_RETENTION_DAYS` set, a deactivated account counts as unused like any other and is warned and deleted after that time.

**Deleting an account** needs the account's password (wrong guesses count like failed sign-ins), or for an account without a password its address, typed within 10 minutes of signing in. Someone who owns a server must hand it to another member or delete it first; the deletion dialog offers both for each server ("Übergeben…", "Server löschen"), and the API answers `409 owns_servers` with those servers until then, blocked ones included. The person also chooses what becomes of their messages: they stay for the others without the name (the default), or they are deleted too.

What happens and when:

- **The grace period.** `API_ACCOUNT_DELETION_GRACE_DAYS` (default `14`, a whole number from `0` to `365`; other values stop the API at start) is how long the person can still change their mind. Until then the account is deactivated as described above: every session ends, nothing else changes, and others see it as deactivated. With account mail on, the address gets a mail at once ("Your account will be deleted on {date}") with the link to sign in. Signing in offers "Konto wiederherstellen", which cancels the deletion and keeps everything. With `0` there is no grace period and no undo: the next step starts at once, as before v0.22. Operators' deletions and the retention rule below never wait. Change the setting in `.env` and recreate the API; deletions already scheduled keep their date.
- **When the period ends** (the worker checks every 2 seconds), in one transaction: the account is marked deleted, every session ends (sockets, voice and media tickets close), and its sign-in tokens, server memberships with their roles, the invite links it created and its data export are removed. Other members see it leave their servers. Its pending requests to join listed servers are removed at once too, so they leave the moderators' queues (a declined request stays until the purge, and a moderator can no longer accept an account under deletion). From then on nobody can sign in to it, a password reset sends nothing, and its profile and DMs cannot be opened.
- **Within seconds**, a background worker purges the rest. Its messages go (500 per batch; replies to them show the original as deleted, mentions read "@Unbekannt"), unless the person chose to keep them: then they stay, with their files, and show "Gelöschtes Konto" without avatar. A DM stays for the other person with that person's own messages; it shows a deleted account and takes no new messages. A DM whose other side is deleted too, and an open message request, is removed. The files it uploaded and never sent, its avatar and banner, the reactions it gave, its connected Google account, two-factor secrets, devices, settings and read state go too. Their objects in MinIO are deleted through the same cleanup queue as deleted attachments (a file still being uploaded is held until its upload window has passed). The account row stays as a tombstone so the kept messages keep an author: only its id, creation date and deletion dates are left, and every other column is reset (the address and username become the id). Every table with a foreign key to `users` is cleared the way its `ON DELETE` rule says. With account mail on, the address then gets a confirmation in the account's language. Only after the purge can the address register again.
- **What stays:** the messages the person chose to keep, copies of their messages that other people forwarded (without their name, also when the person chose to delete their messages), bans the person issued (the issuer becomes empty), reports they filed and the beta invitation they used (without the link to their account), the feedback they sent and its threads (without the link to their account; its images are deleted), and the rows of `operator_audit` (no foreign keys). Servers they own cannot exist at that point.

The logs record `account deletion scheduled`, `account deleted, purge queued` and `account purged` with the user id, never the address. A purge that fails is logged (`account purge failed, will retry`) and retried on the next pass. Deleted data is still in backups made before the purge until those backups rotate out, and recent message bodies can stay in a channel's Redis replay log until it rolls over.

**Deleting unused accounts** is off by default. `API_ACCOUNT_RETENTION_DAYS` turns it on: a whole number of days from `365` to `3650`; any other value stops the API at start. Change it in `.env` and recreate the API (`docker compose up -d --no-deps --force-recreate api`).

```sh
API_ACCOUNT_RETENTION_DAYS=730
```

- The API stores the day of each account's last sign-in or session use (`users.last_seen_on`). Accounts that exist at the upgrade start at the day of migration 0068, so nobody is due before a whole period has passed after it.
- Once an account has not been used for the period minus 30 days, it gets a deletion date: the end of the period, but at least 30 days away. With account mail on, it gets a mail in its language ("Your account will be deleted on {date}. Sign in to keep it.") and a second one 7 days before the date. A reminder that goes out late moves the date so that it still comes 7 days ahead, and an account is deleted only after both mails went out; a mail the relay refuses is sent again on the next pass. Without account mail, Betrieb → Konten shows the account as "Löschung fällig am …" (filter "Löschung fällig") for at least 30 days.
- Signing in, or any use of a signed-in session, cancels the deletion. Nothing else is needed.
- On the date, the account is deleted as described above. Each server it owns goes to the member with the highest role, then to the member who joined first, with a mail to the new owner as for an operator's transfer; a server without another member who can sign in is deleted.
- Skipped, and their date cleared: operators, disabled accounts (a disabled account is an operator's ban, and deleting it would let the person register the address again) and accounts with a data export that is queued, being built or ready to download.
- The worker runs every hour, on the database's date. Each pass sets at most 200 dates and deletes at most 50 accounts. The log records `unused account scheduled for deletion` with the date, `account used again, deletion cancelled`, the servers handed over or deleted, and `unused account deleted`, each with the user id, never the address.
- Unsetting the variable stops the process; dates already set wait and are not shown in Betrieb until it is set again. State the period in your privacy policy (see `compose/legal/README.md`).

Migration 0034 adds the device columns of `sessions`, `users.deleted_at` and `account_exports`, and makes `server_bans.banned_by` nullable (`ON DELETE SET NULL`), so a ban outlives the account that issued it. Migration 0036 adds the feedback tables, whose sender and author columns are set to empty in the same way when an account is purged. Migration 0068 adds `users.last_seen_on`, `retention_delete_on` and `retention_mails` for deleting unused accounts. Migration 0089 adds `account_devices_seen`, filled from the sessions that exist; for an account whose sessions have all ended, the next sign-in counts as one from a new device. As with every migration, an older API binary does not start against the migrated database.

## Backup

PostgreSQL metadata and MinIO attachments form **one snapshot pair**. Before
the backup, stop all app writers, including API background jobs and still
valid direct MinIO uploads. Drain the API first, then stop MinIO; only then
back up both data sets. A `tar` of a running PostgreSQL data volume is not a
consistent physical backup. Here we use `pg_dump` with the complete SQLx
migration ledger instead. Redis is volatile and not part of a data restore.

Back up `.env` as well, apart from the dump: `API_TOTP_KEY` is not in the
database, and a restore without it locks out everyone who uses an
authenticator app (see "Two-factor sign-in").

Example for the Compose stack with a maintenance window (the MinIO volume
actually mounted and the running image are determined before the stop):

```bash
cd deploy/compose
sh ../backup.sh
```

Encrypt backups that leave the server: with
`GELABBER_BACKUP_AGE_RECIPIENT=age1…` (an [age](https://age-encryption.org)
public key) the dump and the MinIO archive are encrypted while they are
written, inside the maintenance window, and stored only as `*.age`; they never
reach the disk in plain text. A recipient that age does not accept ends the
script before anything is stopped. `SHA256SUMS` names the files as stored, so
it can be checked without the key: before a restore, run
`sha256sum -c SHA256SUMS`, then decrypt with `age -d -i key.txt -o
database.pgdump database.pgdump.age` (likewise `minio-data.tgz`). Backups made
by 0.7.0 or earlier list the plain names; check those after decrypting.

On an error the writers stay stopped until the incomplete backup has been
examined. A backup directory without `SHA256SUMS`, or with `*.part` files, is
incomplete. Archive the released `image-set.json`/`image-set.env`, the active
Compose configuration and the backup time with the pair; keep secrets private.
A local image ID alone is not a portable replacement for the archived registry
digest.

Test a restore on **fresh targets** first: `sha256sum -c SHA256SUMS`, then fill
a new empty PostgreSQL database and a new empty MinIO volume with
`pg_restore --exit-on-error --no-owner` and the fully extracted MinIO archive
respectively. Start the object store with the same MinIO pin and configure the
matching API/image version for this pair. Keep the source data until byte
hashes, file type, message metadata, membership, DM scope and refused
downloads/uploads have been checked. Use new presigns, not expired download
URLs from the backup.

Going back to an old snapshot with a binary/image deliberately loses all
changes after its time. Starting an old binary against the new schema is a
separate gate: even additive SQL changes can fail on the SQLx migration
ledger. That is why an image change does not replace the tested restore of the
matching old DB/object store pair.

## PostgreSQL major upgrade

A release that moves the bundled PostgreSQL to a new major version (v0.12.1:
18 → 19) needs one extra step. The image keeps each major version's data in a
folder of its own on the volume (`/var/lib/postgresql/18/docker`,
`…/19/docker`). The new image finds no data of its own version and refuses to
start: `docker compose up` shows "there appears to be PostgreSQL data in
/var/lib/postgresql/18/docker".

Move the data with dump and restore, in a maintenance window, after updating
the checkout to the release and before `up`. Before you start:

- **Pause Watchtower** (or whatever updates your containers) until the rollout
  is done, so nothing starts api or media in between.
- **Free disk space:** about three times the database size. During the
  upgrade the volume holds both clusters, and `backups/` holds the dump next
  to the one from `backup.sh`. The size: `docker compose exec postgres sh -c
  'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Atc "SELECT pg_size_pretty(pg_database_size(current_database()))"'`.

```bash
cd deploy/compose
sh ../backup.sh              # as in "Backup": the usual snapshot pair first
sh ../postgres-upgrade.sh
# then the rollout as in "Rollout and rollback with exact digests"
```

Only the Gelabber database (`POSTGRES_DB`) is moved, owned by
`POSTGRES_USER`, as the bundled setup has it. Roles, databases or settings
you added to this PostgreSQL yourself are not copied: recreate them on 19.

`postgres-upgrade.sh` stops api, web, media and postgres, starts the old
version (`postgres:18.6-alpine3.24`, or `GELABBER_POSTGRES_OLD_IMAGE`) on its
data without a network, creates the new cluster with the user, password and
database from `.env`, copies the database with `pg_dump`/`pg_restore`, and
checks that every table has the same number of rows on both sides. The dump
and both row counts stay in `backups/<time>-postgres-18-to-19/`. On success
the new postgres runs and the rest of the stack is still stopped; on an error
nothing on the old cluster has changed. Running it again after a successful
run does nothing; after a failed one it starts over. The new cluster is built
in `19/upgrading` on the volume and becomes `19/docker` only once the row
counts match, so PostgreSQL 19 does not start on an incomplete one.

Before v0.34 a failed run left its incomplete cluster in `19/docker`. The
script finds this by a `backups/*-postgres-18-to-19/` folder without
`SHA256SUMS`, changes nothing and stops. If you never let the instance run on
that cluster, remove it and run the script again. If the instance has run on
it, keep it: everything written since is only there. These commands show the
messages in 19, then remove 19 if the 18 cluster is still on the volume:

```bash
volume=$(docker inspect --format '{{range .Mounts}}{{if eq .Destination "/var/lib/postgresql"}}{{.Name}}{{end}}{{end}}' "$(docker compose ps -aq postgres)")
docker compose up -d --no-deps --wait postgres && docker compose exec postgres sh -c \
  'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -c "SELECT count(*), max(created_at) FROM messages"'
docker compose stop postgres
docker run --rm -v "$volume:/var/lib/postgresql" postgres:19.0-alpine3.24 sh -c \
  'test -s /var/lib/postgresql/18/docker/PG_VERSION && rm -rf /var/lib/postgresql/19'
```

If the instance runs well on 19 and only the old dump folder is left over,
delete that folder from `backups/`.

The old cluster stays on the volume. Going back means the previous release's
`compose.yaml` again: it starts PostgreSQL 18 on the old data, as it was
before the upgrade, so everything written since is lost. Once the new version
runs well, free the space:

```bash
docker run --rm -v "$(docker inspect --format '{{range .Mounts}}{{if eq .Destination "/var/lib/postgresql"}}{{.Name}}{{end}}{{end}}' "$(docker compose ps -q postgres)"):/var/lib/postgresql" \
  postgres:19.0-alpine3.24 rm -rf /var/lib/postgresql/18
```

## Metrics

No debug UI in `web`. Grafana does not start with `docker compose up`:

```bash
cd deploy/compose
docker compose -f compose.yaml -f compose.observability.yaml up -d
# Homelab: a third -f compose.homelab.yaml
```

Grafana 13.4.0: `http://127.0.0.1:3000/d/gelabber/gelabber` (user `GRAFANA_ADMIN_USER`, default `admin`, with the `GRAFANA_ADMIN_PASSWORD` from `.env`; anonymous viewer). File: `deploy/compose/grafana/dashboards/gelabber.json`. Prometheus v3.17.0: `http://127.0.0.1:9090`, scrapes `api:8080/metrics`, `media:8081/metrics` and the exporters below. Not behind Caddy. Process tracing is JSON on stdout (`RUST_LOG`), no Jaeger.

The overlay needs `GRAFANA_ADMIN_PASSWORD` and `POSTGRES_MONITOR_PASSWORD` in `.env` (`openssl rand -hex 24` each). An instance that already runs the overlay adds `POSTGRES_MONITOR_PASSWORD` before its next `up`; Compose stops with a message until it is set. Besides Prometheus and Grafana it starts:

- `node-exporter` (v1.13.1): host CPU, memory and free disk space. It reads the host's root file system read-only (`/:/host:ro,rslave`) and reports the host's mount points. Docker volumes live in `/var/lib/docker`, so the free space of the file system holding it is the space left for PostgreSQL and MinIO.
- `postgres-exporter` (v0.21.1): connections, transactions and database size. It logs in as `gelabber_monitor`, a role with `pg_monitor` that reads statistics and no table. `postgres-monitor-init` creates the role on every `up` and sets its password from `POSTGRES_MONITOR_PASSWORD`; it changes no data. Without the overlay the role is never created. To remove it later: `docker compose exec postgres sh -c 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -c "DROP ROLE gelabber_monitor"'`.
- `minio-metrics-init`: writes the token Prometheus sends to MinIO's bucket metrics into the volume `minio_metrics_token`. The MinIO API is public, so its metrics stay behind this token. MinIO counts bucket usage in the background, so the bucket size appears a few minutes after the first start.

The "Gelabber" dashboard shows, besides the SFU and API panels:

| Panel | Shows |
| --- | --- |
| Host CPU | Share of CPU time the host is busy, all cores together. |
| Host memory | Used and total memory of the host. |
| Free disk / Free disk space | Free share and free bytes per host file system. Orange below 20 percent, red below 10. |
| Postgres connections | Open connections and `max_connections`. |
| Postgres transactions/s | Commits and rollbacks per second in the app database. |
| Database size | Size of the app database on disk. |
| MinIO bucket size | Bytes stored in each bucket (attachments). |

Check free disk first when a backup fails: `backup.sh` writes the dump and the MinIO archive to `deploy/compose/backups/` on the host.

An error the server caused shows a reference in the app ("Referenz: 9f2c41d07ab3e815"). It is the `request_id` of that request's lines in the API log, the error line and the access line, so `docker compose logs api | grep 9f2c41d07ab3e815` finds them. Every answer also carries the id in its `x-request-id` header.

## Container logs

Compose limits the log of every container: 10 files of 20 MB, 200 MB in all, and the full files are compressed. After that Docker deletes the oldest file, so an old error reference may no longer be found. `docker compose logs` reads the compressed files too. Recreating a container, as an update does, also deletes its log.

The setting overrides the log driver and limits in the host's `daemon.json`. To keep your own, set them in an override file and add it to your `-f` files or `COMPOSE_FILE`, for each service:

```yaml
services:
  api:
    logging:
      driver: journald
```

A running container gets the limit only when it is recreated. The first `docker compose up -d` with this setting recreates every container once, PostgreSQL, Redis, MinIO and coturn included, so plan a short interruption; the volumes stay. The commands in "Rollout and rollback with exact digests" recreate only the services they name: PostgreSQL and Redis keep an unlimited log until a plain `docker compose up -d`.

## Images and release gate

The API and media Docker builds keep compiled external Rust dependencies in a layer cache stage of their own. The recipe takes the manifests, the lockfile and the toolchain, but contains only placeholder sources. Only the versions of the three local workspace packages are set to `0.0.0` in this temporary recipe; external versions, checksums and features stay as they are. The member manifests lose what a release build never reads: dev-dependencies, test, bench and example targets, the switches that find them, and comments. Cargo then drops the dev-dependencies from the recipe's copy of the lockfile, so this one stage builds without `--locked`. Source changes, pure app version bumps and test-only changes therefore do not invalidate the dependency layer, and the root `.dockerignore` keeps the crates' `tests/` folders out of the image builds. Before the actual build, the placeholder artifacts are removed with a per-package `cargo clean`, and all original manifests, the original lockfile and the real sources are taken over. The finished build still uses `--locked` and the actual release version. API source changes do not invalidate the media build and vice versa; changes to `shared` affect both.

Each image keeps two layer caches in the registry: `buildcache`, which `publish-images.yml` writes from main, and `buildcache-dev`, which CI's `image-cache` job writes on pushes to the development line. Pull requests and the release read both and write neither. Cold builds have to compile the dependencies once; warm builds can reuse them. On a builder that lives on, such as a local one, a cache mount also keeps the last compiled dependencies, so a dependency change compiles only what it changes; CI's builders start empty and use the layer caches only. Cache recipe checks run with the deployment configuration tests; actual run times and container readiness must also be checked with Docker.

The slow local cache acceptance starts with `python3 backend/build/check-rust-cache.py --baseline-ref <commit-before-cache-change> --output /tmp/gelabber-rust-cache`. It checks source, shared, version, feature and test-only changes in buildx caches of their own and compares three different source rebuilds with the previous Dockerfiles. JSON and full logs contain the cache hits and the measured run times of the build stage, without image export; at least 20 percent improvement is checked. `--keep-images` then exports images from the unchanged source state for a separate readiness check. This runner belongs to local acceptance and does not run in CI.

The Compose default is the published version `v0.33.0`. Existing release tags are not overwritten. MinIO independently uses the existing CE pin `RELEASE.2025-10-15T17-29-55Z`. Org packages can be private: `docker login ghcr.io` or build locally. All stack pins stay. The source build sets `CARGO_HTTP_CAINFO`. Behind a TLS-inspecting proxy the build stops when crates.io's certificate does not verify; `docker build --build-arg TRUST_PRESENTED_CRATES_CA=true` (or `docker compose build --build-arg TRUST_PRESENTED_CRATES_CA=true api media`) makes `backend/build/rust-build-ca.sh` trust the chain the proxy presents, for the build stage only.

CI runs every area for each push to main, so that deploy/workflow changes have a definite CI SHA too. Pushes that arrive while a run is going wait in one queue, and GitHub keeps only the newest waiting run: the commits in between get no CI run and no images. A pull request runs only the areas its files touch (`.github/workflows/scripts/changes.py`); `ci-ok` sums them up. CI builds the touched images for a PR without pushing. The image workflow starts on main only after a successful `CI` push run of the same SHA; failed/cancelled CI starts no publish job.

First, app tags `sha-<full SHA>-<run ID>-<attempt>` are created; OCI labels contain revision, version, commit time and source URL. The extra run fields prevent a rebuild of the same SHA from overwriting an earlier build. The promotion checks CI again and checks **all three** version digests before the first write. An existing version digest must be exactly identical. An existing Git release tag with another SHA, or main having moved on in the meantime, leads to a plain candidate set without version promotion. The build/promotion run writes no `latest`. Only the successful `Release` workflow sets the `latest` alias for API, web, media and MinIO to the digests of the published stable release. Before that it checks the whole set, the Git tag, CI and the publish run; older releases and candidates must not reset the aliases. MinIO keeps its separate pin; its `latest` points to the MinIO digest from the release set.

The `image-set` artifact contains:

- `image-set.json`: revision, version, CI/publish run, promotion status, API/web/media digests and the separate MinIO pin/digest.
- `image-set.env`: four `GELABBER_*_IMAGE=ghcr.io/…@sha256:…` references for Compose.

Candidate sets are **not releases**. A finished hotfix gets a new workspace/Compose version only after coordinated acceptance. The same version belongs in `desktop/Cargo.toml` and `desktop/Cargo.lock`: the desktop apps (Windows installer, Linux tarball, pacman package) carry the version of this workspace of their own, `Release` stops on a different one before tag and release are created, and the desktop workflow attaches the apps only to a release with exactly their version. Once the image publish run of a main commit has promoted a new stable version (`vX.Y.Z`, no tag yet), the `Release` workflow starts by itself with that run's image set. It checks manifest, CI, the current main state and version digests again, keeps existing tags/releases and attaches the set to the new GitHub release. A main commit that keeps the shipped version publishes its SHA images but releases nothing; pre-releases and repeats are started by hand **on main** with `tag` and `image_run_id`. A pre-release (`vX.Y.Z-rc.1`) becomes a GitHub pre-release and leaves Latest and the `latest` image aliases alone. No release of feature/major intermediate states, no trigger by arbitrary `v*` tag pushes.

If an alias update was interrupted or was missing for an older release: start `Release` on **main** with its `tag` and `image_run_id` and turn on **refresh_latest_only**. That repairs only the aliases of the stable GitHub release currently published as latest, without builds, new releases or changes to fixed tags. For v0.2.5: `tag=v0.2.5`, `image_run_id=36549037951`. All four aliases are written one by one; on an error the workflow stays red and can be started again.

## Supported upgrades

An upgrade is supported from the previous minor version in one step: a
v0.14 release from any v0.13 release (all patch releases of a minor version
count as one). On an older version, upgrade through each minor version in
between, to its latest patch release: from v0.12.1, for example, to v0.13.1,
then to v0.14. The latest patch release of each minor version is in the
[releases list](https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases).
Read the upgrade notes of every release on the way.

Before the first step:

- **Find the running version.** `/health` and `/ready` do not report it.
  Each published image carries it as a label:
  `docker inspect --format '{{ index .Config.Labels "org.opencontainers.image.version" }}' "$(docker compose ps -q api)"`.
  `docker compose images` shows the tag when the images are pinned by tag.
- **Pause Watchtower**, or whatever else pulls `latest` for you, until the
  last step is done. It would take the server straight to the newest
  release, past the steps in between.
- **Take a backup** as in "Backup". Going back means restoring it: once a
  step has applied migrations, an older API does not start against the
  database.

Each step is one rollout as in "Rollout and rollback with exact digests",
with that release's `image-set.env` (attached to its GitHub release) and
the checkout at that release's tag: `compose.yaml` and the `Caddyfile`
belong to the set and change from step to step too. Wait until `/ready`
answers before the next step: the API applies the step's migrations when it
starts.

The data in the database is carried across a step by its migrations, which
every later release keeps. Code that reads what an older version left
elsewhere (Redis, a browser's storage, an app's settings) stays only as long
as that step is supported.

A server supports the web client and the desktop apps of its own minor
version and of the one before. The web client comes with the server's
image set. The desktop apps follow the newest release (the Windows app
updates itself every 6 hours, Arch gets it with `pacman -Syu`), and the
server's download links point at the newest release too, whatever version
the server runs.
An app works with servers one minor version apart from its own, either way,
not further: so keep the server at most one minor version behind the newest
release, or your users' apps move past what it supports.

## Rollout and rollback with exact digests

After acceptance, download the set from the released release and archive it permanently with the deployment. For the first migration, record the previous set **actually running**: capture `docker compose images` / container inspect and registry digests; do not assume that an old mutable tag matches the running container. Save this old set as `previous.env` (all four image variables). Credentials stay in `.env` only, not in the manifest.

The set pins MinIO by the digest the release was built with, so a later rebuild of the MinIO tag (its build image changed) does not reach a server that follows the set. `minio-init`'s `mc` is not in the set: it comes from its pinned tag, which is rebuilt the same way, so every release gets the newest `mc` build.

```bash
cd deploy/compose
# Put the released image-set.env here as next.env.
# .env holds the secrets as before, and COMPOSE_FILE for homelab if used.
docker compose --env-file .env --env-file next.env config -q
docker compose --env-file .env --env-file next.env config --images
# Backup as in the Backup section; keep the old manifest/env files.
docker compose --env-file .env --env-file next.env pull --policy always api web media minio minio-init
docker compose --env-file .env --env-file next.env up -d --no-deps --no-build --pull never --force-recreate minio minio-init api web media
# Bundled coturn only (skip with the homelab overlay unless COMPOSE_PROFILES=bundled-coturn):
docker compose --env-file .env --env-file next.env up -d --no-deps --force-recreate coturn
./turn-check.sh
# Then: /ready, /media/ready, login, upload and a real media/relay acceptance.
```

coturn is not part of the image set, but it carries the TURN credentials from `.env`. Without this step it keeps the values from its last start while the API hands out the new ones (see "After changing TURN values").

`--no-build` prevents an unnoticed local replacement build; the explicit pull solves the earlier `pull_policy: missing` problem. Remove `GELABBER_*_IMAGE` variables already exported in the shell environment first, since they override env files. Homelab keeps its `COMPOSE_FILE`; alternatively use the same `-f` overlays with **all** commands. Images are pulled ahead as a set; container switches are not atomic and need a maintenance window.

**The deploy files belong to the set.** The commands above swap only images; `Caddyfile` and `compose.yaml` come from the checkout. If a release changes them, bring the checkout to its tag before these commands and, after the image switch, recreate the proxy too, **only where the bundled Caddy runs** (default Compose without the homelab overlay):

```bash
# Do not run with compose.homelab.yaml (see below).
docker compose --env-file .env --env-file next.env up -d --no-deps --force-recreate proxy
```

A `caddy reload` is not enough for this. The proxy mounts `./Caddyfile` as a single file, and `git` replaces the file when updating: the running container keeps seeing the old one, and a reload loads the old text again. Only the restarted container (`docker compose restart proxy` is enough when only the Caddyfile changed) reads the new one. **v0.6 is such a release:** the Caddyfile hands `Host` on with its port (`{hostport}`, see "Existing Caddy") and compresses responses. Without this step both stay off and arrive unannounced with the container's next restart. **So is v0.7.1:** its Caddyfile and `compose.yaml` hand the API the client address from behind a proxy (see "Client addresses"). With rootless Docker, Docker Desktop, a proxy container in front, or an IPv6 or widened `GELABBER_HTTP_BIND`, read that section before this step: in some of those setups the default lets clients pick the address they are counted under. **So is v0.8:** its Caddyfile hands media the client address as well (see "Media signaling"). **So is v0.34:** its Caddyfile queues the reads that all clients send after an API restart; without this step they fail as before.

**Do not run this step with the homelab overlay (`compose.homelab.yaml`, your own Caddy in front).** The overlay only puts the bundled `proxy` into the `bundled-caddy` profile; a service named explicitly starts anyway. `up … proxy` would therefore start the bundled Caddy on `${GELABBER_HTTP_BIND:-127.0.0.1}:${GELABBER_HTTP_PORT:-80}`: next to your own Caddy, which usually holds port 80 already (the start fails), or, with a wider `GELABBER_HTTP_BIND`, open on the network without TLS. Homelab operators instead carry the change from `deploy/compose/Caddyfile.homelab` (v0.6: `header_up Host {hostport}`) into their own Caddy's configuration and reload it there (v0.7.1: `header_up X-Forwarded-For {client_ip}` on the API upstreams; v0.8: the same line on the media upstream; v0.34: the `@reads` block, above `@api`).

**Going back over a migration does not work through an image change:** the
older API does not start against the newer SQLx migration ledger. Restore
the PostgreSQL/MinIO snapshot pair backed up before the upgrade to tested
targets instead; changes since that backup are lost.

Only with proven schema/ledger compatibility, use the archived previous
complete API/web/media set (no single old media image):

```bash
docker compose --env-file .env --env-file previous.env config -q
docker compose --env-file .env --env-file previous.env pull --policy always api web media minio minio-init
docker compose --env-file .env --env-file previous.env up -d --no-deps --no-build --pull never --force-recreate minio minio-init api web media
```

Here too the Caddyfile and `compose.yaml` belong to the set: when the release you go back from changed them, reset the checkout to the previous release's tag before the commands above and recreate the proxy as above, with `previous.env`; with the homelab overlay, restore the old lines in your own Caddy instead.

No `down -v`, do not delete or rename volumes: Postgres/MinIO data stays on the same volumes. An image rollback does **not** replace a database restore; before releases, migrations must be checked for backward compatibility and backups made. After incompatible migrations the separately tested restore is required. Readiness alone is not a media/storage acceptance.

The pipeline prevents overwrites within these workflows through a shared promotion/release lock and digest checks. GHCR thereby offers no transaction-wide immutability against external maintainer pushes. With an aborted promotion, single new version tags may already exist; the run then delivers no released set, and `Release` stays locked. Rebuilds with other digests are locked as well, instead of repairing/overwriting tags. CI/artifact retention is 90 days; archive released sets permanently as well.

Compose and browser smoke tests run by hand against a running stack: in `web/`, `npm run test:browser-smoke` or `npm run test:e2e-app`.
