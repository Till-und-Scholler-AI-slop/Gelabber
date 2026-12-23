# Plan

**Goal.** All of Gelabber, server, media service and clients, runs in Blood on the branch
`experimental/blood-rewrite`, and can be compared with the Rust and TypeScript version, above all in
how it can be tested. Ticket: GEL-759. Base: `v0.33` at 855878af4.

**Done** means: `tools/progress` reports no open function, `sim` passes 1,000 seeds, and a person can
start one program, open the web client and the desktop client, and use every function.

"The app runs" comes earlier: two people sign up on a freshly started server, one in the browser and
one on the desktop, chat, send a picture, talk to each other and share a screen.

## Steps

Each step ends with something that runs. A step starts when the one before is on the branch, except
where it says "at the same time".

### 0. Know what to build. Done

- [x] 1,644 functions of today's app, each with an id, rules and source (`functions/`)
- [x] Six prototypes for the open questions (`prototypes/`)
- [x] `tools/progress`: which functions have a test
- [x] Architecture

### 1. One thin thread through everything. Done but for `sim`, which goes on in step 2

Few hands, because every later package copies what is built here.

- [x] Workspace, pinned toolchain, vendored `ui`, `quic` and `http.h3` with our patches, one command
      that checks a package before it goes on the branch
- [x] `model`, `rights`, `mark`, `lang` with what this step needs
- [x] Server: `edge`, `store`, `jobs`, `srv.live`; register, sign in, one server, one channel, send and
      receive a message, upload a picture
- [x] Client: `view`, `kit`, `app.base`; the same screens in the browser and on the desktop
- [ ] `sim`: server and two clients in one test on a bad network
- [x] `tools/shot`: pictures of any screen, web and desktop, light and dark, wide and phone
- [x] Calls without a screen: `sfu`, `call`, `dsp`, `opus` on the fake host, moved in from the prototypes

**Shown by:** a recorded run of two clients chatting, and the seeded test that does the same.

### 2. All subjects at the same time

One owner per slice of `functions/SLICES.md`, from table to screen. Each works in a git worktree of
its own and brings small finished pieces to the branch: code, tests with ids, pictures of new
screens. Order inside a slice: what people use daily first.

- [ ] `accounts`, `people`, `servers`, `rights`, `messages`, `files`, `conversations`, `notify`
- [ ] `shell`, `settings`, `whiteboard`, `bots`, `operator`
- [ ] `sfu`, `engine`, `calls`
- [ ] `hosts`: browser and macOS first, then Linux, then Windows
- [ ] `desktop`

**Shown by:** `tools/progress` per slice, and a second person's look at each screen.

### 3. The app runs

- [ ] Fresh start on an empty folder, everything in the definition above by hand, on this Mac
- [ ] Report to Rafael

### 4. Prove it

- [ ] Every slice is read by an agent that did not write it, against the list and the old source:
      missing rules, holes in rights, lost messages
- [ ] A security review of sign-in, rights, files, outgoing requests, tickets and the packet parser
- [ ] Long seeded runs, fuzzing of every parser, power cuts on the simulated disk
- [ ] The look: every screen compared side by side in both clients, both themes, phone and desktop
- [ ] Load: 100 members, 25 people in a call, 1 million messages

### 5. The comparison

- [ ] One report, Rust and TypeScript against Blood: lines of code and of tests, time of the full test
      run, what a test needs to run, flaky tests, defects planted on purpose and how many each suite
      finds, build time, size, memory, start, delay of a message and of a voice, and what was
      unpleasant. Same machine, same load, with the commands
- [ ] What comes from the language and what from replacing Postgres, Redis, MinIO and mediasoup, told
      apart: `store` measured on `bsqlite` and on Postgres, both on the same Linux host

## What could stop us

| Risk | What we do |
|---|---|
| Echo cancellation in the browser fails with our own mixing | A person tests it with loudspeakers as soon as step 1 has a call. Way out: WebRTC for browser voice only |
| The desktop window does not draw on Windows | Needs a real Windows PC. Until then the Windows program is built, not claimed to work |
| Blood is an early pre-alpha and changes almost daily | Pinned version; one person upgrades, in one commit, when a release fixes something we need |
| Its cryptography and TLS are unaudited | TLS ends in a proxy; QUIC uses OpenSSL. No real community moves to this version |
| `bsqlite` loses data or is slow for a query | Postgres works behind the same interface; crash tests run with every change to `store` |
| Many agents drift apart | One handbook, one gate, one owner per folder |

## Not decided by us

- Moving a real community to this version, or merging it into a release line: never without Rafael.
- Reports to the Blood project about bugs we find: collected in `docs/upstream.md`, sent only when
  Rafael says so.
