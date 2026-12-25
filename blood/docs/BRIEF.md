# Brief for everybody who builds

**Goal.** Rafael wants all of Gelabber (a self-hosted Discord alternative: text, voice, Go Live) rebuilt in Blood on the
branch `experimental/blood-rewrite`, to compare it with today's Rust and TypeScript version, above all in how well it can be
tested. Every function of today's app must exist. Look, structure and protocol may be different and should be better. This is
the real product code: later agents copy your patterns.

**Read first, in this order** (in your worktree, under `blood/`): `docs/ARCHITECTURE.md`, `docs/HANDBOOK.md` (all of it;
sections 8 and 9 are the recipes, "Landing" is how work comes together), `docs/LOOK.md` (section 4 has every screen;
`docs/look/places.tsv` says where a function belongs), all of `model/`, then the packages you extend. Load the `blood` skill
with the Skill tool before you write Blood.

## Places

- Your worktree and branch are named in your task. Work only there, from `blood/`.
- The old app is in the same worktree next to `blood/` (`backend/`, `web/`, `desktop/`, `docs/native/*.md`). Read only.
- The function list is the specification: `docs/functions/*.tsv` (id, surface, function, rules, source), `slices.tsv`,
  `decisions.tsv`, `merge-notes.tsv`.
- Blood's source at v0.0.22, read only: `~/.local/share/gelabber-blood/blood-0.0.22`.
- Keep nothing you need tomorrow in `/private/tmp` or `$TMPDIR`: a restart empties both.

## Memory is what this computer runs out of

On 24 December at 18:29 the memory was full and macOS restarted. One `blood` command takes several GB, and other
projects run here too.

1. Source `. tools/env.sh` in every shell. `blood` then waits for one of two turns on the whole computer and for free memory,
   and says so. Give such commands a timeout of 10 minutes, or run them in the background. Never go around it.
2. One Blood command at a time per agent. Test the files you changed and not whole packages:
   `blood test app/play/bots_tests.blood`, not `blood test app/play`. The landing runs everything.
3. Server tests of more than one package: `python3 tools/as-one.py srv test --timeout 120 FILES...`.
4. Pictures: `export GELABBER_QUICK=1` before `tools/web.sh demo` and `tools/build.sh tools.shot.main`. All browser tests at once (`tools/web-test.sh`): `tools/web.sh demo` without it, or they run out of memory.
5. `tools/trim.sh .blood/store-main` when it is above 5 GB. Below 9 GB free on the disk wait ten minutes and look again.
6. Never `blood cache prune`, and never prune Docker: other projects need both.
7. Never `pkill` or `killall`: twice such a pattern matched every process of this user. Stop only a PID that you started and
   looked at. Stop a script before the programs it started, or it starts the next one.
8. Ports above 20000. No program and no browser may open a real microphone, camera, loudspeaker or screen.

## Rules

- Commit small finished pieces on your own branch, only files under `blood/`. Never push, open a pull request, change
  tickets, or touch another worktree or `/Users/rafi/Projects/Gelabber`. Messages: `feat(blood): … (GEL-759)` and a last line
  `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.
- Before each commit `tools/gate.sh YOUR_PACKAGES` passes. Programs are built with `tools/build.sh` only.
- **The whole app must keep running.** `tools/live.sh` plays it at the real server, in two browsers and in the desktop
  program, and is the last part of a landing. When you change something it uses (signing in and out, writing, editing, calls, a
  dialog in between), change `host/web/test/live.mjs` and `tools/ride/main.blood` in the same commit and run it before you land.
- **Land after every group of functions that works,** with `python3 tools/land.py` in the background. It is the only way onto
  the shared branch. It takes half an hour or more and tests everybody who waits together, so land a group and not each
  function. Do not edit in the worktree while it runs. Never run `tools/all.sh`. Take the shared branch before the next group.
- Lists that everybody extends (enums, `match` arms, arrays) have one entry per line, so that they merge.
- **A function is done** when it works from the screen (where it has one) to the disk, in both clients, in both languages, on
  a wide window and on a phone, with its rules, its empty and error states, and a test whose title starts with its id fails
  without it. A function that makes no sense any more: a line in `decisions.tsv` (`obsolete` with the reason, `merged` with
  the id). Use that rarely.
- `tools/build.sh progress.main && .out/progress SLICE` shows what no test names yet. Daily things first, rare settings last.
- The old app's behaviour is a source for the rules, not for the structure. Where the old one is broken or clumsy, make it better.
- **Another subject's folder:** small needed changes are fine. Never copy its logic.
- Look at the pictures of every screen you make (`tools/shot.sh`), wide and phone, dark and light, both hosts, and fix what is
  wrong.
- You may add to `model` what your subject needs (add, do not rename); say so in your report. Add your packages to
  `workspace.blood` and run `blood pkg lock` when you need a Blood package. A new `Dep` on `quic`, `h3` or a `media` package
  needs `.Fs` in its `caps`.
- A new command needs its name in `EVERYBODY`, `MEMBERS` or `HELD_BACK` of `srv/app/reach_tests.blood`.
- A test title starts with a function id (`test "MSG-014 …"`) only when the test shows that function with its rules. Never
  claim an id for half a function.
- Tests need no Docker, no free port, no sound device and no sleeping. Everything random hangs on a seed.
- No stubs that pretend: what is not there is refused openly and listed in your report.
- Comments say why, never what, and nothing about the history of the code.
- Your context is finite. When it gets long, finish the group you are at, land it, and end with a report: what works and how
  you checked it, what is open with its ids, what you did not check, what you added to `model`.
