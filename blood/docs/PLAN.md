# Plan

**Goal.** All of Gelabber, server, media service and clients, runs in Blood on the branch
`experimental/blood-rewrite`, and can be compared with the Rust and TypeScript version, above all in
how it can be tested. Ticket: GEL-759. Base: `v0.33` at 855878af4.

**Done** means: `tools/progress` reports no open function, `sim` passes 1,000 seeds, and a person can
start one program, open the web client and the desktop client, and use every function.

## Where it stands

All 1,644 functions of `functions/` are built, server, web client and desktop client. Agents that had not
written them used most of them by hand and repaired what they found; `tools/progress` says which have a test.
What is written down about it:

- [the old version's defects, judged against this one](comparison/old-defects.md)
- [the server on Linux: size, start and memory](comparison/server-on-linux.md)
- [the security review](SECURITY.md)

## Open

**Prove it**

- [ ] 1,000 seeds of the town with the final code, and an hour of a call
- [ ] Defects planted on purpose (`tools/plant.py`) and how many each suite finds
- [ ] Load: 100 members, 25 people in a call, 1 million messages
- [ ] Windows on a real PC, the image on a real x64 machine, echo with loudspeakers

**The comparison**

- [ ] One report, Rust and TypeScript against Blood: lines of code and of tests, time of the full test
      run, what a test needs to run, flaky tests, planted defects, build time, size, memory, start, delay of
      a message and of a voice, and what was unpleasant. Same machine, same load, with the commands
- [ ] What comes from the language and what from replacing Postgres, Redis, MinIO and mediasoup, told
      apart: `store` measured on `bsqlite` and on Postgres, both on the same Linux host
- [ ] Report to Rafael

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
