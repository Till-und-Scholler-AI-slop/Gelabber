# Prototype `server`: one Blood process instead of Postgres, Redis, MinIO and Caddy

Blood 0.0.20 on the shared Mac (load average 15 to 45 during the runs). Every number below comes
from 0.0.20 unless it says 0.0.19. "Measured" means run here with the command shown; "read" means
taken from source or docs of 0.0.20 and not run.

Build and test from a clean checkout (`package.blood`, `package.lock`, `src/`; checked in an empty directory):

```sh
export BLOOD_JOBS=4
blood test                      # 15 tests, no service, no socket
blood test --seeds 100          # the 4 seeded whole-server tests, 100 seeds each
blood build --release -o gs     # one binary, 8.8 MB
mkdir -p run/tls && bash run/make-cert.sh run/tls                # throwaway CA and leaf
./gs serve 23431 run/a.db run/uploads run/web [run/tls/cert.pem run/tls/key.pem]
```

## 1. Verdict

**Go, with changes.** One Blood process replaces Postgres, Redis and MinIO, and the whole server
runs in-process in a test, deterministic per seed, which is the strongest argument for the rewrite.
The changes: write our own event loop (691 lines here) instead of using `http.BoundServer`, keep
every query inside the narrow set of shapes bsqlite plans well, and keep a TLS terminator in front
for the public internet, because Blood's TLS is unaudited, 1.3 only, and has no ACME client.

**Store: bsqlite** (`sql.sqlite`, WAL, `synchronous = FULL`), behind the `store` namespace. Reasons:
- a page of 50 messages out of 1 million takes 42 µs against 402 µs for the same code on Postgres;
- tests need no service and can cut the power at random points of a simulated disk;
- backup is a file copy, and stock `sqlite3` opens the file, so the data is never locked in.

The risk is the young engine: a weak planner, few `MATCH` operators, no `DROP COLUMN`. The escape
hatch is real: the same `store.blood` ran on Postgres with two differences, schema text and search query.

## 2. What works

### The whole slice, real binary, no other service
`bash run/slice.sh http 23445 final` (server: `./gs serve 23445 run/final.db run/uploads run/web`):
```
register: 201 0.015334s                    <- argon2id 19 MiB, t=2, on a worker thread
login: {"id":30819917140000} 200 0.015743s
wrong password: {"error":"wrong_password"} 401
signed out: {"error":"signed_out"} 401
post: {"id":...,"body":"Hallo",...} 201 0.001449s
page 1: [50,"nr 60","nr 11"]   page 2: [11,"nr 10","Hallo"]
search: ["Hallo"]
upload 90 MB: 201 0.025452s {"id":30819917835000,"size":90000000}
HTTP/1.1 206  Content-Range: bytes 1000000-1999999/90000000   range matches
download 200 90000000 bytes 0.039920s   whole file matches
static: ETag, again: 304  spa route: 200
```
Resident memory after the 90 MB upload and download: 32 MB, so uploads really stream. SIGTERM ends it with exit 0.

Over HTTPS (`slice.sh https`, own CA, TLS 1.3) the results are the same; 90 MB up in 1.59 s, down in 1.20 s,
about 75 MB/s, because encryption runs on the loop thread.
WebSocket over TLS, `./gs wss wss://localhost:23431/ws run/tls/ca.pem "sid=..."` (client: `http.WsConn`):
```
event: WsMessage.Text { 0: {"type":"message","message":{...,"author":"wss","body":"ueber TLS",...}} }
```

### Tests without anything running
`blood test` → `ok picked=15 executed=15 passed=15`, 17 s including a cold compile.
`blood test --seeds 100` → 4 tests × 100 seeds pass, 21 s. The network delays, splits and refuses at random per seed.
- a message reaches the other client's WebSocket (register, sign in, post, receive);
- an upload is stored and served in ranges (206, 304, 401, 416);
- broken connections lose no acknowledged message (resets, 3 pipelined posts);
- acknowledged messages survive a power cut (3 boots on `SimDisk` with `disk_crash()`);
- not seeded: slow client dropped, silent client pinged and dropped (10 virtual minutes), shutdown says goodbye and finishes a running upload.

The tests catch real mistakes (0.0.19). I broke the code on purpose: a partial write counted as a whole one,
a lost "buffer has room" wake-up, an event lost while older bytes wait, `synchronous = NORMAL`. All four fail,
mostly at seed 0. The third was **not** caught until I added pipelined posts, so the tests need such checks.

### Load: 1,000 WebSockets in one channel
`bash run/load.sh PORT DB 1000 10 RATE WRITERS [SLOW]`, file database, `synchronous = FULL`, load generator on the same Mac.

| Case | Delivered | Delivery p50 / p99 | Answer to writer p50 / p99 | Server CPU in 10 s |
|---|---|---|---|---|
| 20 msg/s | 200,000 of 200,000 | 3.9 / 12.6 ms | 1.2 / 11.5 ms | 0.9 s |
| 100 msg/s | 1,000,000 of 1,000,000 | 2.7 / 15.4 ms | 0.6 / 12.1 ms | 3.4 s |
| 8 writers without pause | 9,332,000 of 9,332,000 (933 msg/s) | 11 / 51 ms | 7.4 / 36 ms | 6.3 s |
| same, 10 more clients never read | 9,284,000 of 9,284,000 to the others | 12 / 32 ms | 8.0 / 24 ms | 7.3 s |

In the last case the server dropped exactly the 10 slow clients (`dropped_slow: 10`).
The two runs without pause are lower bounds: server and generator each used 60 to 75 % of a core. An earlier run at load 35 to 40 gave 610 msg/s.
4,000 mostly idle sockets: 168 MB resident against 66 MB at 1,000, about 34 KB each, not optimised.
I stopped at 4,000 because the Mac's 16,384 temporary ports are shared.

### Stores, 1 million messages, same code
`./gs dbbench sqlite run/big/m2.db 1000000 trusted` and `./gs dbbench pg postgres://…/big 1000000`:

| p50 (p99) | bsqlite | Postgres 19, own container |
|---|---|---|
| newest 50 of a channel | 42 µs (95) | 402 µs (815) |
| 50 at a random place | 62 µs (133) | 471 µs (926) |
| search, word with 60,000 hits | 5.1 ms (6.6) | 3.7 ms (4.6) |
| search, rare word | 0.14 ms (0.28) | 1.4 ms (2.4) |
| session lookup | 2 µs (3) | 365 µs (818) |
| write one message, safe on disk | 0.33 ms (1.5), `FULL` | 0.93 ms (3.6) |
| write, `NORMAL` / with `fullfsync` | 0.05 ms / 3.0 ms | |

Postgres runs in the colima VM behind a port forward, so most of its time is the round trip: the page itself takes
0.68 ms in `EXPLAIN ANALYZE` (0.0.19, higher load). On Linux both would be faster. `own-postgres.sh` switches fsync off, so I used
the same kind of container with fsync on. File size: 366 MB against 361 MB. On macOS only `fullfsync` reaches the platter;
on Linux `FULL` does.

### bsqlite safety
- `bash run/crash.sh run/crash/full20.db FULL 40` and the same with `NORMAL`: 80 × `kill -9` while writing:
  `40 kills, last check: rows=17637 top=17637 acknowledged=17636 search=1 integrity=ok; stock sqlite3: ok`
  Kill -9 loses nothing in either mode; a power cut loses acknowledged rows in `NORMAL` (simulated disk, 0.0.19), not in `FULL` (100 seeds).
- `./gs backup run/big/m2.db run/big/copy20.db` → `backup up to 1000010690 in 493 ms, 3500 messages written meanwhile`;
  stock `sqlite3` says `ok` for `integrity_check` and the FTS check. Stock `sqlite3 FILE .backup` also works on the live file (0.0.19).
- `./gs readers run/big/m2.db 4 5`: one writer (423/s) and three readers (1,900 to 2,300 queries/s each) on their own connections, no wrong snapshot.
- In memory: `sql.sqlite.Memory`. Migrations: `sql.migrate`, forward only, idempotent, fails on a changed version.
- Works (0.0.19): foreign keys, partial indexes, `json_extract`, `->>`, upsert, `RETURNING`, triggers, `ADD COLUMN`, `VACUUM`,
  FTS5 with `unicode61 remove_diacritics 2`, phrases, prefix search `"wort7"*`.

### Cryptography, against published vectors or OpenSSL
`blood test src/push_tests.blood` → `picked=5 executed=5 passed=5`:

| Need | Where | Checked against |
|---|---|---|
| argon2id | `std.crypto` | OpenSSL `kdf ARGON2ID`, same 32 bytes |
| Web Push payload (P-256 ECDH, HKDF, AES-128-GCM) | `src/push.blood` | RFC 8291 section 5, byte for byte |
| VAPID ES256 | `tls.ecdsa_p256_sign` plus DER → raw | `python3 -I run/verify_jwt.py run` → OpenSSL `Verified OK` |
| Passkey ES256 | `tls.ecdsa_verify` | signature by OpenSSL accepted, changed data refused |
| TOTP | `std.crypto.hmac_sha1` | RFC 6238, 4 codes |
| random tokens, constant-time compare | `std.sys.Random`, `std.crypto.ct_eq` | used in the slice |

Not run: decoding a passkey's registration (CBOR/COSE). `pkg/cbor` exists (read).

### Mail and outgoing HTTPS
- `./gs mail localhost 23511 run/tls/ca.pem` against `run/smtp.py`: EHLO, STARTTLS, `TLSv1.3 TLS_AES_256_GCM_SHA384`, EHLO, AUTH PLAIN, message with dot-stuffing, `sent`.
  An unknown issuer, a TLS-1.2-only server and data injected before TLS are all refused.
- `./gs fetch URL...` (`http.Client.Reactor`): example.com, github.com, youtube.com, wikipedia.org, tenor.com 200, api.giphy.com 401 (no key), 200 to 460 ms.
  Refused before connecting: `http://`, 127.0.0.1, 169.254.169.254, 192.168.1.1, `[::1]`, `localhost` (resolved, then refused), `2130706433`, `0x7f.1`.

## 3. What does not work

| Gap | Shown by | Way out |
|---|---|---|
| Replacing Caddy on the internet: no ACME client in `pkg/`, TLS 1.3 only, unaudited. The 0.0.20 notes say: "For production TLS, terminate TLS in front of Blood" | read; `grep -ri acme pkg` finds only names in tests | Caddy (or the operator's proxy) in front, plain HTTP to us. TLS in the process stays useful for LAN and tests |
| `BoundServer.run_tls` answers a WebSocket upgrade with 501 | read, `pkg/http/server/server.blood:838` | own loop on `http.Duplex` (`src/edge.blood`), WSS proven above |
| `pkg/http` server buffers request bodies (spooling not implemented), no static files, ETag or Range | read, `exchange.blood:20` | own loop; helpers `range_of`, `assets.blood` |
| Outgoing connections use IPv4 only | read, `pkg/http/README.md`; `localtest.me` gave `no address found` here, but that is this network's DNS | none in Blood; a server needs IPv4 |
| TLS 1.2 servers unreachable | `tls-v1-2.badssl.com:1012` → `Alert 40`. Of 9 mail providers on port 587 only smtp.postmarkapp.com refused 1.3 (`openssl s_client -starttls smtp -tls1_3`) | say so in the operator docs; link previews of such sites fail |
| FTS5 `MATCH`: `OR`, `NOT`, brackets, `column :` filters → `Unsupported`; `snippet()`, `ORDER BY rank` missing | `./gs probe run/db/scope2.db 31 "SELECT rowid FROM f1 WHERE f1 MATCH '\"hallo\" OR \"wort7\"'"` | only words (all must match), phrases, prefixes. Highlight in the client |
| Search limited to channels the user may see: a filter on the joined table reads all of `messages` (49 ms at 1 M) | probe on `copy20.db` | take the newest 1,000 hits and filter in code: 7.3 ms; go on with `rowid < last` |
| SQL not supported: expression indexes, `json_each`, `json_group_array`, `WITH RECURSIVE`, `VACUUM INTO`, `DROP COLUMN`, `RENAME COLUMN` (0.0.19) | `Error.Unsupported` | normalised columns instead of expressions; build a new table to drop a column |
| Planner (0.0.19, 1 M rows): `ORDER BY id` with a partial index 25 ms, empty channel 155 ms, `id IN (…)` always scans, `max(pos) WHERE …` 47 ms | probe | the rules in section 4 |
| No client address from `pkg/http`; `std.os.peer_addr` is IPv4 and needs `Libc` | read | take `X-Forwarded-For` from the trusted proxy |

## 4. How to do it

**Manifest**: `package.blood` here, copy it. Not obvious: `sql.sqlite` and `bsqlite` need `.Stdio`; `pkg/http` needs
`Grant { via: ["http", "schedule"], caps: [.Clock] }`; `ffi: Ffi {}` keeps the build free of C.

**Shape.** One loop thread owns sockets, HTTP, WebSockets and the database. Slow work leaves as plain data and comes back the same way:
```blood
pub service Jobs {
    fn submit(ticket: u64, move job: Job)
    fn finished() -> Option<(u64, Done)>
}
```
`jobs.Threads(todo, done)` sends to `fork`ed workers over two channels, which wake the loop with `std.sys.Waker`;
`jobs.Inline()` runs the job in the loop, so tests have one fixed order. The ticket holds slot and generation, so
an answer for a connection that is gone is thrown away. `app.blood` turns a request into a `Reply` plus events in an `Outbox` and never sees a socket.

**Broadcast** (`Edge.publish`): encode the frame once, append it to every socket's buffer, write each buffer once per turn.
**Slow readers**: more than 1 MiB waiting → drop the connection; the client reconnects and pages. **Idle**: ping after 25 s, drop after 60 s.
**Shutdown** (`Edge.stop(ms)`): close the listener, send close frame 1001, finish running requests, end after the limit.

**Queries that stay fast on bsqlite:**
1. Page by an ordinary column (`pos`), not the rowid, with an index that covers the whole `WHERE`: `messages(channel_id, gone, pos)`.
2. Limit in a subselect, join outside.
3. Search in a CTE with its own `LIMIT`; no filter on the joined table; take deleted messages out of the FTS table in the same transaction.
4. No `IN (list)`: one lookup per id costs about 3 µs.
```sql
SELECT ... FROM (SELECT ... FROM messages WHERE channel_id = $c AND gone = 0 AND pos < $before ORDER BY pos DESC LIMIT $n) m
JOIN users u ON u.id = m.author_id ORDER BY m.pos DESC
```

**Opening the file:**
```blood
provide { sql.sqlite.Open(path, trusted: true) } {
    sql.sqlite.Sqlite.pragma_exec("synchronous = FULL")?
```
`trusted: true` opens 1 M messages in about 1 ms instead of 210 to 260 ms (0.0.19; it skips the full walk). `sql.Db` cannot cross a `fork`:
each thread opens its own, one after the other.

**Backup** (`src/backup.blood`): `wal_autocheckpoint = 0`, `wal_checkpoint(TRUNCATE)`, copy the main file in 1 MiB pieces between turns, sync, switch checkpoints on again.

**Whole-server test:**
```blood
test "a message reaches the other client's WebSocket" (seed: u64) {
    provide { std.sim.SimTapeStore, std.sim.SimClockStore, std.sim.SimNetStore, std.sim.SimDisk } {
        bad_network(seed)   // Env.seed, short_io, eagain_one_in: 5, 1 to 4 ms delay
        provide { std.sim.SimNet, std.sim.SimPoll, std.sim.SimClock, std.sim.SimRandom, std.sys.SimFs, sql.sqlite.Memory, gs.jobs.Inline } {
            let _ = gs.store.migrate()?
            let e = Edge.open(small_app(), Options {})?
            defer e.close()
            let till = sign_up(mut e, "till")?
            defer till.close()
            let rafi = sign_up(mut e, "rafi")?
            defer rafi.close()
            listen(mut e, mut rafi)?
            let sent = ask(mut e, mut till, "POST", "/api/channels/1/messages", "", "{\"body\":\"Hallo Käse\"}")?
            assert sent.status == 201
            assert hear(mut e, mut rafi)? == "{\"type\":\"message\",\"message\":${sent.body}}"
```
`ask` and `hear` step client and server by turns in one thread. A failing seed is replayed with `--seed N`.

**STARTTLS**: read the plain answers from the raw `Fd` (a `http.Socket` does not give it back), refuse bytes after the 220,
then `tls.io.Handshake.client(...)` and `http.Socket.handshake` (`src/mail.blood`). It blocks, so run it as a job.
**Outgoing**: `provide { http.DnsLookup } { provide { http.Client.Reactor(http.ClientReactorConfig.default()) } { … } }`; the defaults refuse private addresses. It blocks too and needs `std.tasks.PoolTasks`.

## 5. Costs

| What | Result | How |
|---|---|---|
| Release build, new directory | 38 s wall, 110 s CPU | `time blood build --release -o gs`, `BLOOD_JOBS=4`, load about 25 |
| Same at load 35 to 45 | 171 s wall, 122 s CPU | same, before `mail`, `outgoing` and `push` were added |
| Release build after an edit | 11 to 28 s | same |
| `blood check`, warm / cold | 1.5 s / 24 s | `time blood check` |
| `blood test`, cold, 15 tests | 17 s | clean directory |
| Binary | 8.8 MB, no other file needed | `ls -l gs`; it includes pg driver, benchmarks and load client |
| Source | 2,308 lines, 375 of them tests; loop 691 | `wc -l src/*.blood` |
| Memory | 32 MB after start and 90 MB transfer; 66 to 108 MB with 1,000 sockets (one run showed 26 MB, not explained) | `ps -o rss` |
| Seeding 1 M messages with FTS | 72 s (0.0.19) | 2,000 per transaction |

## 6. Traps

- `x.y()` on the clock: `std.sys.Clock.now()` is nanoseconds; there is no `now_ns`.
- `match try f() { … }` reads the brace as a closure. Bind with `let` first.
- A catch-all `e` over several error types cannot be used as a value. Name the other types first (`std.sys.IoError { kind, .. } =>`).
- Linear values need a `defer` or `errdefer` right after they are made, or every failure path is refused.
- `provide { std.sys.Host }` asks for all capabilities, `.Tty` too. Put `needs { … }` on `main` instead.
- The poller refuses `modify` with an empty interest. Deregister, register again later.
- `sql.sqlite.Open` from several threads at once fails with `Busy` immediately; `busy_ms` does not cover opening.
- `SimNet` has endless socket buffers. To test slow readers, wrap it in a forwarding layer (`FullPipe` in `edge_tests.blood`).
- A layer for a `shareable` service may need only `shareable` services; `..` forwards exactly one service.
- `pkg/tls` refuses a CA certificate as server certificate, which is what `openssl req -x509` makes. See `run/make-cert.sh`.
- ECDSA signatures are DER; JWT wants 64 raw bytes (`raw_signature`).
- `$` in strings is `$$`; base64 variants are `.Standard`, `.UrlNoPad`.
- `dbg(x)` returns `x`: write `let _ = dbg(x)` as a statement.
- `blood test … | head` hides the exit status.
- From 0.0.19 to 0.0.20 only the two store tests changed: they now provide a clock (`std.sys.Clock.Fixed`, `std.sim.SimClock`).

`run/` holds 2.5 GB of my test data (`run/big` alone 2.0 GB, the 1 M message files); nothing in `src/` needs it.
