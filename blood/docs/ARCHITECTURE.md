# Architecture

Gelabber, rebuilt in Blood. Nothing here has to stay compatible with the Rust and TypeScript
version: not the protocol, not the database, not the look. What has to survive is the list of
functions in `functions/*.tsv`.

Each decision names the prototype that carries it. The reports are in `prototypes/`.

## The whole on one page

```
 browser                                desktop (macOS, Linux, Windows)
 ┌───────────────────────────┐          ┌───────────────────────────┐
 │ site/*.js  DOM, media     │          │ desk       pkg/ui, media  │   thin hosts
 ├───────────────────────────┤          ├───────────────────────────┤
 │ app        state, update, views, texts, protocol client         │   one Blood code base
 │ call       jitter buffer, bandwidth, mixer, noise filter        │
 └─────────────┬─────────────┘          └─────────────┬─────────────┘
               │ commands, replies, events            │ media packets
 ┌─────────────┴──────────────────────────────────────┴─────────────┐
 │ gelabber   one process                                           │
 │   edge     sockets, HTTP, WebSocket, files                       │
 │   srv.*    one package per subject: accounts, messages, …        │
 │   sfu      forwards voice, cameras and Go Live                   │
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

A client holds one WebSocket. It sends `{id, do: Command}` and gets `{re: id, ok: Reply}` or
`{re: id, no: Refusal}`; the server also sends `{seq, on: Event}`. Every action of the app is a
command, so there is no second REST API for the same things. HTTP stays where it is the right tool:
signing in (it sets the cookie), files, the bot API, webhooks and public pages. The bot API and
webhooks translate into the same commands, so they get the same checks.

After an interruption a client says the last `seq` it saw. The server sends what is missing from a
buffer per session, or says that the client has to load afresh.

A command that creates something carries a key made by the client. Sent twice, it answers twice with
the same result and acts once.

### Ids

64 bits, growing with time, made by the server. Each kind has its own type (`UserId`, `ChannelId`),
so they cannot be mixed up. In the bot API they are strings.

## Server

One loop thread owns sockets, HTTP, WebSockets and the database (prototype `server`: 1,000 clients
in one channel, 100 messages per second, p99 15 ms). Slow work leaves the loop as plain data through
the service `Jobs` and comes back as an answer: password hashes, mail, link previews, pictures,
outgoing push. In tests `Jobs.Inline` runs it on the spot.

`srv.<subject>` has one entry:

```blood
pub fn handle(mut w: World, who: Actor, move cmd: model.messages.Command) -> Answer
    needs { sql.Db, std.sys.Clock, std.sys.Random } fails { sql.Error }
```

`Answer` is a reply, a refusal or a job to wait for. `World` holds what lives in memory only: open
sessions, presence, typing, seats in calls, resolved rights. Events go into an outbox with an
audience (`.User`, `.Channel`, `.Server`, `.Session`); `srv.live` finds the sessions and checks that
each may see the event. No subject writes to a socket.

**Database.** `pkg/bsqlite`, WAL, `synchronous = FULL`. Each subject numbers its own migrations, so
two changes in different subjects never collide. Queries follow the rules for fast shapes in the
prototype's report; `store` has a test that runs every query against a large file and refuses a full
scan. All SQL goes through `sql.Db`, so Postgres stays possible.

**Files** are stored under their id in the data folder and served by the process itself, with Range
and ETag. **Backup** is a command that copies the running database, and a schedule for it.

**Settings** an operator changes at run time live in the database and have a page in the operator
area. The environment holds only addresses, folders and secrets.

## Client

`view` is a small vocabulary: a node says what it *is* (`Article`, `Button`, `Feed`, `Dialog`), never
how it is laid out. The same view function draws in the browser and on the desktop (prototypes
`ui-web` and `ui-native`).

- In the **browser** a small script turns patches into real DOM elements, styled with CSS. Selecting
  text, find in page, phone keyboards, autofill and screen readers work because they are the
  browser's own. `pkg/ui`'s own web output was tried and rejected: no text selection, no touch
  scrolling.
- On the **desktop** `desk` maps the nodes to `pkg/ui`, with rich text, selection, lists of any
  length and video. We carry a copy of `pkg/ui` with three small patches.

`app` is state, one `update` function and views:

```blood
pub fn update(mut s: State, move m: Msg, mut fx: Effects)
pub fn draw(s: State, mut b: view.Build<Msg>)
```

It performs nothing itself. Sending a command, copying text or showing a notification is a value in
`Effects`, which the host carries out. A test compares the values.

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
- **The sender finds its bitrate** from reports of frames that arrived whole. There is one estimator,
  in Blood, for all clients.
- **Codecs:** Opus through the C library, linked in and compiled to Wasm for the browser, whose own
  decoder cannot conceal losses. H.264 first, VP8 where the encoder fails. A stream names its codec, so people with
  different codecs share a room.
- **Certificate:** the server makes its own 13-day certificate, renews it, and hands out its hash with
  the ticket to join. The operator configures nothing. The ticket is signed and names person, channel
  and rights, so a change of rights changes the running seat instead of ending the call.

`sfu` and `call` are state machines: packets and the time go in, packets and the next deadline come
out. The prototype plays 23 seconds of a call on a bad network in 1.3 seconds and repeats it exactly
under its seed.

`call` is the same Blood code in the browser and on the desktop: jitter buffer, lip sync, loss
handling, mixing, levels, the input gate and noise filters. A host only moves samples and pictures:

```blood
pub service Devices {
    fn list() -> Vec<Device>
    fn open(what: Capture) -> Opened
    fn close(move o: Opened)
}
```

**Sound devices are handled with care.** All calls into the system's sound run on one device thread
with a deadline, so a hanging sound service costs the call and not the app (prototype
`media-device`, sections 7 and 8). A host closes what it opened on every path, including a crash of
the call: first silence the callback, wait until it has left, then free and dispose. The browser host never asks for `echoCancellation: "all"`: it makes the browser
record the system's sound, and on 2026-12-23 the unanswered permission prompt stopped all sound on a
Mac. A test checks the constraints we pass. Automatic tests use the fake host and never open a real
device.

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
