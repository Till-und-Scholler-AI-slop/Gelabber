# Security

What protects a Gelabber server, what it depends on, and how it was checked. To report a hole, see
[SECURITY.md](../../SECURITY.md) of the repository.

## What to know before you run a server

- **The operator can read everything.** Messages, files and calls are encrypted on the way and not from end to end.
  Whoever controls the server, its disk or a backup reads messages and files, and can listen to calls. `veil` in the
  code is the blurred background of a camera; it encrypts nothing.
- **Keep a proxy in front.** The server speaks plain HTTP. In our Compose file Caddy ends TLS, and the server's port is
  reachable only from Caddy's network.
- **The first registration with an operator's address becomes operator** when no mail is set up, because nobody can
  confirm the address then. Register your own account before you tell others the address, or set up mail first.
- **Set a limit for memory** (`GELABBER_MEMORY`) if other things run on the machine. A picture of 23 KB can take 530 MB while it
  is open, and ten threads open pictures, also those that other websites send for link previews. `jobs/memory.blood` counts
  what they take together: the limit without 224 MB for the rest of the server, or half of the machine's memory.
- **Keep the file `secret` of the data folder apart from the backups.** It opens the second factors that are in the
  database, so no backup holds it. [HOSTING.md](HOSTING.md#backups) says how to copy it.

## Where we depend on Blood's own cryptography

`std.crypto` was never audited, and neither did this review look at the ciphers. TLS is no longer Blood's own: since
Blood 0.0.28 connections that we open go through AWS-LC (`tls.awslc`), and only the thin wrapper around it is unaudited.
These are the places that use them, what follows if one breaks, and what helps.

| Place | Uses | If it breaks | What helps |
|---|---|---|---|
| Passwords, `jobs/password.blood` | argon2id, 19 MiB, 2 passes | Whoever has the database finds passwords faster | Encrypt backups and disk; sign-in through a provider or a passkey |
| Sessions, bot and webhook secrets, links in mails | 32 random bytes, SHA-256 | Whoever has the database takes over sessions; with bad random numbers anybody does | The random numbers come from the system, not from Blood |
| Secrets of second factors, `srv/accounts/second.blood` | ChaCha20-Poly1305, key from the file `secret` | Whoever has the database has the second factors, not the passwords | Encrypt backups and disk |
| Codes of second factors | HMAC-SHA1 | The second factor falls, the password stays | Passkeys |
| Passkeys, `srv/passkeys` | P-256, RSA and Ed25519 signatures | **Sign-in to any account that has a passkey, without a password** | Nothing in front helps. Remove passkeys until there is a repair |
| OpenID providers, `srv/accounts/providers.blood` | TLS as a client (AWS-LC), PKCE | **Sign-in to any account of that provider** for whoever sits between the server and the provider. We do not check the signature of the ID token, because it comes straight over this TLS | Leave providers out, or send the server's traffic through a proxy of your own that ends TLS |
| Mail, `outside/post.blood` | TLS as a client (AWS-LC) | Whoever sits between reads the links for confirming and resetting, and takes over accounts without a second factor | A mail relay on the same machine or in your own network |
| Tickets of calls, `media/wire/ticket.blood` | HMAC-SHA256, new key with each start | Joining calls uninvited | Close the UDP port; the way through the website needs a ticket too, so this is not enough: turn calls off |
| Push, `push/wire.blood` | P-256, HKDF, AES-128-GCM | The push service reads the notices | Leave `GELABBER_PUSH_KEY` out |
| Previews of links and GIFs | TLS as a client (AWS-LC) | Wrong pictures and texts in previews | Turn previews off on the configuration page |
| Desktop app, `host/net` | TLS as a client (AWS-LC) | **Whoever sits between the app and the server takes over the session** | Use the browser |
| Updates of the desktop app, `host/system/update.blood` | Ed25519, BLAKE2b | **Foreign programs on the computers of everybody who updates** | Install by hand from a source you trust |

The calls themselves use QUIC with OpenSSL and ngtcp2 (`third/quic`), not this TLS. The certificate lasts 13 days
and is known to clients by its hash, which they get over the website. So calls are as safe as the website's TLS.

## What is limited

An attacker without an account is limited by network: an IPv4 address, or a /64 of IPv6. One with an account is limited
by account. The operator changes most numbers on the configuration page.

| What | Limit |
|---|---|
| Attempts at the door (sign-in, registration, reset) | `SignInsPerMinute` for each network |
| Mails to one address | 5 of each kind in an hour |
| Changes | `ChangesPerMinute` for each person |
| Live connections | 32 for each person; the oldest goes first |
| Bytes waiting for a client that does not read | 1 MiB, then the connection ends. Answers to pings count |
| Uploads | Size, number in an hour, bytes in a day. One has to be complete within an hour |
| Pictures and films | 100,000 pieces, 64 notes, and never more work than the file has bytes |
| Changes of state in a call | 3 in 100 ms for each person; the rest is told together |

## What was checked

The review of December 2026 read the code from the outside in and wrote a test for each hole it found. A test that
belongs to a hole fails without the repair.

- **Rights:** `srv/app/reach_tests.blood` takes every command there is from the type `model.Command`, so a new one is in
  it by itself. It names hidden servers, channels, messages, files, links, bots and requests as somebody who may not
  see them, and compares the answer with the one for a number that does not exist. A second test lists what a stranger,
  a plain member and somebody with a time-out can do at all, and fails when the list changes. A shut account is
  signed out.
- **What reaches people without a command:** scheduled messages, notices, the inbox, search and old messages of groups,
  in `srv/app/guard_tests.blood`.
- **The edge:** broken and slow requests, pings without reading, uploads that never end, parts of files, other origins,
  headers of proxies, in `edge/http_tests.blood`. Sixty rounds of changed requests end with a server that still answers.
- **Files:** changed pictures and films against every reader, `upload/upload_tests.blood`.
- **Calls:** tickets, places for each network, clients that do not read, floods of changes, `media/edge/edge_tests.blood`.
- **Read, without a finding:** sign-in and its timing, confirmation and reset, recovery codes, state, nonce and the
  binding to the browser at providers, codes for devices, cookies, CSRF, addresses behind proxies, the way out to other servers (private
  addresses, redirects, changing DNS answers), types of files, previews, the texts in mails and pushes, secrets in the
  log, the Compose file, Caddy's configuration and the backup script.

## What was not checked

- A running server. The review ended before the attempts from outside at a server with the repairs; what it found is
  repaired and tested in the simulation and with real sockets in the tests.
- The ciphers of Blood, AWS-LC, OpenSSL, ngtcp2, the codecs and SQLite.
- The readers of films and music that the systems bring along. The desktop app gives them files of other people once somebody presses play.
- The desktop app beyond the links it opens, its updates and its sound programs.
- Most of the browser's own code in `host/web/site`. The page allows no scripts from texts: it never writes HTML, and
  its Content-Security-Policy forbids scripts in the page.
- A server under a real attack from many addresses. Our limits work for one address and one account; against many the
  network in front has to help.

## Known and left

- Blocking somebody, opening a talk and reporting somebody tell whether an account with that number exists. The number leads to no name.
- A film with an unusual structure is kept as it came, with the place where it was taken if the camera noted it.
- Password checks and uploads share two threads. Many large uploads at the same time make signing in slow.
- Whoever forges the sender of UDP packets can fill the 1,024 places for new calls for 10 seconds at a time, because
  our QUIC binding does not ask an address to prove itself first. New calls then take the way through the website.
- A provider that does not say when somebody signed in (`auth_time`) may let a browser that is still signed in there
  renew a sign-in here without a password.
- The page may load pictures from any `https` address, as the previews of links and GIFs need it.
