# Gelabber in Blood and in Rust, compared

State of 26 December 2026. The Blood version is this branch; the Rust version is v0.34 at commit `2086e0c1a` (Rust server and desktop app, TypeScript web client). Blood 0.0.22.

## The answer

The rewrite does what the old version does: all 1,644 functions of the [table](../functions) are built or were left out by a decision written there. It has about a quarter of the code, runs as one program instead of eight, needs about half the memory with people connected, and delivers a message to many readers much faster.

**Little of that comes from the language.** One process with the state in its memory, one ordered connection and one client for web and desktop would bring most of it in Rust too. What Blood itself adds is a whole server and client under a fake clock and network inside an ordinary test. What it costs is slow and memory-hungry builds of tests, a young compiler, and crypto that nobody has audited.

**It is not ready to replace the old version.** See [What speaks against it](#what-speaks-against-it).

## How it is built

| | Rust version | Blood version |
|---|---|---|
| Server | API, media server, nginx, Postgres, Redis, MinIO, coturn, Caddy | one program, and Caddy for HTTPS |
| Data | Postgres, Redis, files in MinIO | an embedded database and files in one folder; rights and unread counts in memory |
| Calls | mediasoup, libwebrtc on the desktop | an own relay inside the server, an own call engine for web and desktop |
| Clients | React on the web, a separate native desktop app (egui) | one app in Blood: WebAssembly in the browser, the same code in the desktop window |
| Several servers for one community | possible | no: one process on one computer |

## Size

| | Rust version | Blood version |
|---|---|---|
| Own code | about 536,000 lines | 129,057 Blood, 4,827 JavaScript, 8,698 C |
| Own tests | about 355,000 lines, about 12,000 tests | 55,159 lines Blood and 4,696 JavaScript; 2,687 tests in Blood, more in browsers |
| Packages from others | 516 (server), 724 (desktop), about 296 (web); several of them shared | Blood libraries for UI, QUIC and HTTP/3 (about 80,000 lines), Opus and libvpx in C; the systems' own codecs |

The counts are not of the same kind. The old version keeps code for the version before it and for updates between versions. The new one has no users and no old data. Rust lines are counted without empty lines, the Blood ones with them.

## Speed and memory

[load.md](load.md) has the conditions, the limits and the commands. Both servers in Linux containers under the same load, medians of three runs:

| | Blood | Rust |
|---|---|---|
| Memory, 6 / 100 / 1,000 people idle | 136 / 176 / 323 MB | 277 / 362 / 594 MB, without MinIO, media server and web server |
| Processor, 1,000 people idle | 1.4 % of a core | 58 % of a core |
| 50 messages a second to 500 readers: the last one has it after | 8 ms | 523 ms |
| The same: confirmed to the writer after | 5.3 ms | 5.4 ms |
| Search with more than 1,000 hits | 17 to 21 ms | 13 to 16 ms |
| First load of the web client, packed | about 4.3 MB | about 0.5 MB |

The Rust server asks Postgres again for each reader before each delivery. That is a decision of its design, and most of the difference. One thread does all the work in the Blood server: a large search holds everybody up for about 20 ms. The first load in the browser is worse by a factor of eight.

A call of 50 people, five of them talking, had a voice delay of 71 to 76 ms with the new relay. There is no such measurement of the old one.

## Working on it

Measured on a Mac with an M5 Pro while other work ran on it, one clean sample each:

| | Rust server | Blood |
|---|---|---|
| Build for release from nothing | 287 s, the server only | 364 s, server, web client and desktop |
| Check after a small change | 5.8 s | about 1 s |
| One test after a small change | 16.7 s, 2 GB | 51 s, 13 GB |
| Development program after a small change | 8.1 s, 2 GB | 30 s, 4.5 GB |
| All tests | not measured here | 11 to 16 minutes on this Mac, without Firefox and WebKit |

The desktop app in Rust was not measured; it builds libwebrtc, so its numbers would be larger. **The check is faster in Blood, everything that has to run is slower.** One test process needed 4 to 17 GB, once 35 GB. That decided how many agents could work at the same time.

## Can it be tested better?

**Easier: yes. Proven to find more: no**, because nobody planted the same defects in the Rust version.

What is easier: a test starts the whole app with a pretend server, or the whole server with a clock that the test moves, without a database, a browser or a container. A test that waits a minute or a day takes milliseconds. A failing simulated town replays from its number.

How much the tests notice, measured:

| Planted defects | All | Ordinary tests | Simulated towns | Nobody |
|---|---|---|---|---|
| App | 123 | 59 | 15 | 62 |
| Server | 99 | 72 | 12 | 26 |
| Rights | 38 | 34 | 6 | 4 |
| Storage | 18 | 16 | 5 | 2 |
| **Together** | **278** | **181 (65 %)** | **38 (14 %)** | **94 (34 %)** |

Defects that tests and towns both noticed count in both columns. The tests are those before the new ones that this produced; the towns are eight short ones. 35 of the 94 have a test now, 3 lay in code that did nothing and is gone, 56 are open. Of these, 27 are behaviour of the app that still has no test.

- **The simulation found few planted defects that the tests did not: 3.** It was more useful against faults nobody had thought of: rights that leaked, counts that went stale, a closed account that stayed connected. Of 1,000 towns it had never seen, 992 passed.
- **Using the app found over 300 faults that all tests had missed.** Agents tried it as people do. The most common reasons: the test asks whether words are there, not whether anybody can see them; it talks to the app instead of the real page; the pretend server is kinder than the real one; the sample data is too tidy; nothing ran long enough. Calls broke after 44 minutes, and no test had lasted that long.
- **A hundred old defects, looked for again** ([old-defects.md](old-defects.md)): 32 were covered by a test, 30 cannot happen in this design, 19 were right by luck without a test, 12 were there again, 6 concern functions that do not exist here, 1 is unsure. The "impossible" ones come from three design decisions, not from Blood.

So the tools are good, and a green run still says less than it seems to.

## What speaks against it

- **Crypto and TLS of Blood are not audited.** No real community should move here before that.
- **Blood is before 1.0.** Versions break each other, and its faults have to be worked around ([upstream.md](../upstream.md)).
- **Nobody can take the old data along.** There is no migration.
- **Nobody has used it for real.** Not tried: a real microphone, camera, screen and loudspeaker, a real Windows computer, AV1 on a real graphics card, a real screen reader, sign-in with Google, push on a phone, and a real network.
- One server process cannot grow beyond one computer. The desktop program reaches servers only over IPv4.
- The server needs a processor with AVX2. A virtual machine in Proxmox has to be set to the type `host`.

Smaller things left out on purpose: two windows of one person keep separate lists of unsent messages; films in the desktop window play only when they are loaded; the colour of a role is missing on video tiles; on Windows Arabic and Hebrew inside a German line are not reordered. Two rare faults are known: the member list keeps invitation details after an operator closed the server, and the number of flags for moderators can be wrong after an account was deleted. A reload or a restart puts both right.

## What I would do with this

1. Keep the Rust version as the product.
2. Take the largest gain over to it: keep rights in memory instead of asking Postgres for each reader. That needs no new language.
3. Take the idea of the tests over as well: a clock and a network that the test controls.
4. Look at Blood again when its crypto is audited and tests build faster.
