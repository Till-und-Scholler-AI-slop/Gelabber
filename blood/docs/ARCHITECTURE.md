# Architecture

Gelabber, rebuilt in Blood. Nothing here has to stay compatible with the Rust and TypeScript
version: not the protocol, not the database, not the look. What has to survive is the list of
functions in `functions/*.tsv`.

Each decision names the prototype that carries it. The reports are in `prototypes/`.

## The whole on one page

```
 browser                                desktop (macOS, Linux, Windows)
 ┌───────────────────────────┐          ┌───────────────────────────┐
 │ host/web   DOM, media     │          │ host/window pkg/ui, media │   thin hosts
 ├───────────────────────────┤          ├───────────────────────────┤
 │ app        state, update, views, texts, protocol client         │   one Blood code base
 │ call       jitter buffer, bandwidth, mixer, noise filter        │
 └─────────────┬─────────────┘          └─────────────┬─────────────┘
               │ commands, replies, events            │ media packets
 ┌─────────────┴──────────────────────────────────────┴─────────────┐
 │ gelabber   one process                                           │
 │   edge     sockets, HTTP, WebSocket, files                       │
 │   srv.*    one package per subject: accounts, messages, …        │
 │   sfu      forwards voice, cameras and Go Live, in its own thread│
 │   store    SQLite file through pkg/bsqlite, uploads as files     │
 └──────────────────────────────────────────────────────────────────┘
```

An operator runs one program with one data folder. Postgres, Redis, MinIO and coturn are gone. A
proxy such as Caddy stays in front for TLS, because Blood's own TLS is unaudited and there is no
ACME client.

## Five rules everything follows

1. **Logic never touches the outside.** Every package below the hosts is a state machine: input and
   time go in, output comes out as plain data. Sockets, clocks, randomness, disks, sound devices and
   the DOM are Blood services, provided once at the edge.
2. **Therefore the whole system runs in one test.** `sim` starts the real server, several real
   clients and the real call engine in one process on a simulated network, clock and disk. A seed
   decides everything that can vary. A failure is replayed with its seed.
3. **One definition of everything both sides know.** Commands, replies, events, limits, permissions,
   Markdown and texts are shared packages. There is no second copy to keep in step.
4. **A function has a number.** A test title starts with the ids it covers (`MSG-014 …`).
   `tools/progress` compares titles with the list. `functions/decisions.tsv` records why a function
   needs no test of its own.
5. **A subject owns its folder.** Messages, voice or the operator area each have a server package, a
   client package, their own tables and their own tests. Two people, or two agents, on two subjects
   do not edit the same file.

## Shared packages

| Package | Holds |
|---|---|
| `model` | ids, records, commands, replies, events, refusals and limits, one file per subject |
| `rights` | who may do what: roles, channel access, ranks, timeouts. Pure functions |
| `mark` | Markdown, mentions, emoji, links: text to a tree, used for display, notifications and search |
| `lang` | every text in German and English, as typed keys; a missing translation does not compile |

### Protocol

A client holds one WebSocket. It sends `Ask { id, command }` and gets `Yes { id, reply }` or
`No { id, refusal }`; the server also sends `Event { seq, event }` (`model/wire.blood`). Every action
of the app is a command, so there is no second REST API for the same things. HTTP stays where it is the right tool:
signing in (it sets the cookie), files, the bot API, webhooks and public pages. The bot API and
webhooks translate into the same commands, so they get the same checks.

After an interruption a client says the last `seq` it saw. The server sends what is missing from a
buffer per session, or says that the client has to load afresh. A client that does not read is cut
off, not waited for: it comes back the same way and gets what it missed. The buffers live in memory, so
after a restart of the server every client loads afresh.

A command that creates something carries a key made by the client. Sent twice, it answers twice with
the same result and acts once, also after a restart: keys are rows, kept for a while.

### Ids

64 bits, growing with time, made by the server. Each kind has its own type (`Id<User>`, `Id<Room>`),
so they cannot be mixed up. In the bot API they are strings.

## Server

One loop thread owns sockets, HTTP, WebSockets and the database (prototype `server`: 1,000 clients
in one channel, 100 messages per second, p99 15 ms). Slow work leaves the loop as plain data through
the service `Jobs` and comes back as an answer: password hashes, mail, link previews, pictures,
outgoing push. In tests `Jobs.Inline` runs it on the spot.

`srv.<subject>` has one entry:

```blood
pub fn handle(mut w: srv.live.World, who: srv.live.Actor, move cmd: model.Message.Command) -> srv.live.Answer
    needs { sql.Db, std.sys.Clock } fails { sql.Error, model.Refusal }
```

`Answer` is a reply or a job to wait for; a refusal is a failure. `World.act` runs a command as one: the
rows, the memory and the events of a refused command are taken back, and events go out only after the
commit. After a job the same command runs again from its first line, so it decides on the world as it is
then. `World` holds the open sessions and a copy of the people, servers, rooms and members, so that a
right costs no query. Events go into an outbox with an audience (`.User`, `.Near`, `.Room`, `.Server`, `.Holders`);
`srv.live` finds the sessions and asks `pkg rights` for each. Servers, rooms, roles and members send no events of their own: after
each command `srv.live` compares what a client was told with what its person may see now, and sends the difference. No subject writes to a socket.

`srv.app` is the server without a socket: one line per subject in `srv/app/subjects.blood`. `edge` gives
it texts and requests and carries out what comes back. Section 8 of the handbook says how to add a
subject.

**Database.** `pkg/bsqlite`, WAL, `synchronous = FULL`. Each subject numbers its own migrations, so
two changes in different subjects never collide. Queries follow the rules for fast shapes in the
prototype's report; `srv/app/scan_tests.blood` runs the commands on a large file, counts the pages each
statement reads and refuses a full scan. All SQL goes through `sql.Db`, so Postgres stays possible.

**Files** are stored under their id in the data folder and served by the process itself, with Range
and ETag. **Backup** happens once a day into the folder of `GELABBER_BACKUPS`, and when `gelabber backup
FOLDER` asks the running server: it copies the database and the uploads bit by bit between its other
work. Each backup adds a `gelabber-DATE.db` and the uploads that the folder does not have yet. An upload
that somebody deleted leaves the folder with the last backup that knew it (`store/shelf.blood`). To
restore, give a server a data folder with that file as `gelabber.db` and the `files` next to it.

**Public pages** (`srv.pages`: help, legal texts, the first page for visitors, the form for feedback) are
HTML that the server writes itself, with its own small style sheet in the client's colours. They need
neither the client nor a session. `deploy/` has the image and the Compose file, `docs/HOSTING.md` the guide.

**Settings** an operator changes at run time live in the database and have a page in the operator
area. The environment holds only addresses, folders and secrets. `model/setting.blood` names each one with
its kind and its bounds; `w.is_on(.X)`, `w.number(.X)` and `w.line(.X)` read it from memory.

## Client

`view` is a small vocabulary: a node says what it *is* (`Article`, `Button`, `Feed`, `Dialog`), never
how it is laid out. The same view function draws in the browser and on the desktop (prototypes
`ui-web` and `ui-native`).

- In the **browser** a small script turns patches into real DOM elements, styled with CSS. Selecting
  text, find in page, phone keyboards, autofill and screen readers work because they are the
  browser's own. `pkg/ui`'s own web output was tried and rejected: no text selection, no touch
  scrolling.
- On the **desktop** `host.desk` maps the nodes to `pkg/ui`, with rich text, selection, lists of any
  length and video. We carry a copy of `pkg/ui` with [changes of our own](../third/README.md).

`app` is state, one `update` function and views:

```blood
pub fn update(mut s: State, move m: Msg, mut c: app.base.Core)
pub fn draw(s: State, c: app.base.Core, mut b: view.Build<Msg>)
```

It performs nothing itself. Sending a command, copying text or showing a notification is a value in
`Core.fx`, which the host carries out. A test compares the values.

Each subject has a package `app.<subject>` with its own `State`, `Msg`, `update` and views. `app.base`
holds what they share: the connection, and the cache of people, servers, channels and messages.
`kit` holds the building blocks of the look: buttons, menus, dialogs, lists, avatars, and the tokens
of the themes.

A `Feed` is given as a count, a key, a stamp and a draw function per row, so that a channel with a
million messages costs what is on the screen.

## Calls

Voice, cameras and Go Live travel over QUIC, not WebRTC (prototype `media-transport`). Browsers use
WebTransport and encode with WebCodecs, our desktop client uses plain QUIC, and where UDP is blocked
the same packets go through a WebSocket. There is no ICE, no SDP, no DTLS and no TURN server. An
operator opens one UDP port.

- **One header for everyone.** `kind, flags, track, sequence, capture time`. The server checks the
  track number and forwards the bytes unchanged.
- **Voice** is one QUIC datagram per 20 ms on a connection of its own, so that a picture can never
  hold up a word. Each packet can carry the previous one again; that switches on when loss shows. A
  pause starts with a repeated "voice ends" mark, so that nobody invents sound to fill it.
- **Pictures** are one QUIC stream per frame. A frame that is too old is dropped instead of sent. A
  viewer who falls behind waits for the next key frame and slows nobody else.
- **Two sizes.** Cameras and Go Live are sent in a large and a small version whenever somebody needs
  the small one. Each viewer asks for the size of the tile they really show.
- **A sharp Live gets fewer pictures before it gets smaller.** Its encoder marks every second picture as one that nothing
  builds on. `sfu` leaves those out for a viewer whose connection does not carry all, and sends the small size only when half of
  what the Live needs does not fit either. An encoder without such pictures (H.264 in WebKit; on Linux all but NVIDIA's for H.264
  and HEVC; AV1 in the desktop client) makes that viewer wait for the next key frame.
- **The sender finds its bitrate** from reports of frames that arrived whole. There is one estimator,
  in Blood, for all clients.
- **Voices** are Opus, through the C library, linked in and compiled to Wasm for the browser, whose own decoder cannot conceal
  losses.
- **Codecs of pictures.** Every device says what it can show, and each sender picks one that everybody in the call shows
  (`call/codec.blood`): the codec the person prefers, then AV1 and H.264 from the graphics card, VP8, H.264, VP9 and AV1 from the
  processor, HEVC. It chooses anew when somebody comes or goes and when an encoder fails, which is then left alone for the rest of
  the call. If nothing suits everybody, it is what most can show. A stream names its codec, so people who send different ones
  share a room.

  | | sends | shows |
  |---|---|---|
  | Browser | what its WebCodecs offer of H.264, VP8, VP9 and AV1 | the same four and HEVC; AV1 only if it says that 4K runs smoothly |
  | macOS | H.264 and HEVC (VideoToolbox), VP8 (libvpx) | the same, VP9 and AV1 where the Mac has them in hardware |
  | Linux | H.264 (card, x264 or OpenH264), HEVC (card), AV1 (card: `nvav1enc`, `vaav1enc`, `vaav1lpenc`), VP8 (`vp8enc`) | H.264, HEVC, VP8, VP9; AV1 from the card |
  | Windows | H.264 (card or Microsoft's), HEVC and AV1 (card), VP8 (libvpx) | H.264, VP8; HEVC, VP9 and AV1 where Windows has a decoder, AV1 only with a card |

  Linux takes all of them from GStreamer, so what is there depends on its plugins. No Mac codes AV1 so far: VideoToolbox lists no
  encoder for it. The desktop client never codes AV1 on the processor, which would be too slow for a Live, and does not send VP9:
  libvpx would grow by another 1.1 MB for a codec that is only chosen where neither H.264 nor VP8 is possible.
- **Certificate:** the server makes its own 13-day certificate, renews it, and hands out its hash with
  the ticket to join. The operator configures nothing. The ticket is signed and names person, channel
  and rights, so a change of rights changes the running seat instead of ending the call.

- **Who does what:** `media.edge` runs in a thread of its own inside `gelabber`, on the port of the
  website over UDP or on the one `GELABBER_CALLS` names. `srv.calls` decides who may sit where, signs
  tickets and tells everybody who sits in which channel; the thread only knows seats and rights. In the client
  `app.calls` asks for a ticket and gives it to its host as a `CallOrder`, and the host answers with
  `CallTold` (`app/base/call_fx.blood`). `host/web/site/call.js` and `host.call` are the two hosts.

`sfu` and `call` are state machines: packets and the time go in, packets and the next deadline come
out. The prototype plays 23 seconds of a call on a bad network in 1.3 seconds and repeats it exactly
under its seed.

`call` is the same Blood code in the browser and on the desktop: jitter buffer, lip sync, loss
handling, mixing, levels, the input gate and noise filters. A host only moves samples and pictures, on the
desktop behind the service `media.host.Devices`. Tests give it a pretend one.

**Sound devices are handled with care.** All calls into the system's sound run on one device thread
with a deadline, so a hanging sound service costs the call and not the app (prototype
`media-device`, sections 7 and 8). A host closes what it opened on every path, including a crash of
the call: first silence the callback, wait until it has left, then free and dispose. The browser host never asks for `echoCancellation: "all"`: it makes the browser
record the system's sound, and on 2026-12-23 the unanswered permission prompt stopped all sound on a
Mac. A test checks the constraints we pass. Automatic tests use the fake host and never open a real
device.

**A client that breaks in a call.** In a browser the engine, its worker, camera and Live belong to the page and not to the
client, so a trap in the client ends none of them. The page notes what the engine tells (`standing` in `call.js`), also
while no client listens. The next client is told `Begin.in_call`, finds its seat in what the one before it kept
(`KeptCall`), and asks for the notes with `CallOrder.Resume`. The server and the others in the call notice nothing. If the
server has given the seat away meanwhile, the client joins anew; if nobody returns to the call, it is hung up. The desktop
program is one process: a trap ends it with its call, and the next start joins the call again.

**Films and music on the desktop.** The browser plays them itself. On the desktop the system's own readers do: AVFoundation,
GStreamer, Media Foundation, behind the service `media.host.Films` (`gab_film_*.c`). They bring H.264, HEVC, AAC and MP3 along,
so we ship no decoder for them. Which formats play therefore depends on the system, and a file that it refuses says so in its
place. The client loads the whole file first and gives the reader a local one, so it needs no network of its own. `host.player.Reel` plays it: what the loudspeaker has
played is the clock, and pictures follow it. Another speed keeps the pitch (`host/player/pace.blood`).

**Loaded pictures on the desktop have a budget.** 192 MB on the graphics card and 128 MB of loaded files; the ones that nobody saw for the longest time go first and are loaded again
when they come into sight.

**Call keys.** What somebody assigned works everywhere during a call: `app.calls` hands the keys to `host.system.Outside`, which
answers for each whether the desktop holds it. Linux has the GlobalShortcuts portal, Windows a hook for keyboard and mouse, macOS
hot keys and a monitor for the side buttons. What the desktop does not hold, the window watches by its place on the keyboard.
macOS gives a key alone that people also type with only to a program that may read all typing, and Gelabber does not ask for that.

**Open:** echo cancellation. The browser cancels the echo of sound it plays itself; whether it does
so for sound that our engine mixes and plays through Web Audio has to be heard by a person with
loudspeakers. If it fails, voice alone moves to a WebRTC connection of our own in the browser; the
prototype completed DTLS and SRTP with Chromium.

## Tests

| Layer | What runs | How long |
|---|---|---|
| Unit | one package, pure functions | milliseconds |
| Subject | server package on an in-memory database; views as an outline that is clicked and typed into | milliseconds |
| `sim` | server, several clients and calls on a simulated bad network, many seeds | seconds |
| Host | the DOM script in Chromium, Firefox and WebKit; the desktop window as a picture | a minute |

There is no test that needs Docker, a database server, a free port, a sound device or a pause.
