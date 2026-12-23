# Spike `scale`: 10 to 15 agents in one Blood workspace of 150,000 lines

Paths are relative to the folder of the prototype, which is not in this repository.
"Measured" means run here with the command named. "Read" means from Blood's source, guides or issues. Machine: 18 cores,
64 GB, macOS 27.2 arm64, shared with other work (load 6 to 56, given where it matters).

## 1. Verdict

**Go with changes.** Fifteen agents, each in its own git worktree with a copied store and `BLOOD_JOBS=4`, worked in a
151,000-line workspace at the same time without one failed command: `blood check` 0.08 s, own tests 1.5 s (medians).
The changes: every program is built with `BLOOD_QUERY_V2_COLD=1`, because a normal rebuild on 0.0.20 can link old code
(issue 2519, reproduced), the whole suite runs in a fresh Linux container, and a small script refuses package cycles,
which Blood accepts.

## 2. What works

### Speed at size (generated workspace, `gen/gen.py`; `bench/size.sh WORKSPACE NAME`; empty object cache; `BLOOD_JOBS=4`)

Blood 0.0.19, load 18 to 35. Wall seconds, in brackets the largest process.

| Command | 12,676 lines, 344 tests | 53,375 lines, 1,484 tests | 151,411 lines, 4,220 tests |
|---|---|---|---|
| `check` cold | 0.9 (0.8 GB) | 3.1 (1.2 GB) | 9.9 (1.5 GB) |
| `check` after a one-line edit | 0.04 | 0.34 | 0.61 |
| `check`, new type in `proto` | 0.38 | 0.82 | 2.4 |
| `test` cold | 15 (0.9 GB) | 97 (1.6 GB) | 252 (2.9 GB) |
| `test`, nothing changed | 1.7 | 12 | 19 (926 tests run again) |
| `lint` cold | 0.2 | 1.3 | 2.5 |
| `build --dev` cold / after an edit | 1.0 / - | 2.1 / 0.3 | 2.5 / 0.4 |
| `build` release cold / after an edit | 1.2 / - | 3.5 / 1.8 | 3.6 / 2.0 |
| `.blood` | 186 MB | 377 MB | 768 MB |

The same script on **0.0.20** at 10,000 and 50,000 lines gave the same CPU times (`bench/c10.txt`, `c50.txt`; for example
`test` cold at 50,000 lines: 127 s against 123 s of CPU). The timings did not move.

Ways to name one module's tests at 150,000 lines (`bench/sel.sh`, `bench/sel2.sh`): the `_tests` file 0.3 to 0.5 s, `-k`
0.3 s, the source file 0.5 s, but 3 s and more after a `blood check`. Confirmed on 0.0.20: 3.1 s against 0.3 s.

**Real code:** Blood's own `std`, `pkg` and `apps` (2.2 million lines with tests, 0.0.20): `check` cold 61 s and 9.7 GB,
unchanged 0.04 s, after a new function 3.2 s; `test pkg/csv` (123 tests) 7.7 s cold, 1.6 s warm; `test pkg/http`
(1,183 tests) 51 s and 8.6 GB; `.blood` 2.1 GB. In that `pkg/http` run 1 test failed and 53 were refused; I did not
look into why.

### Many agents at once (`par/par.py`, `par/final.sh`, 0.0.20, 151,000 lines, `BLOOD_JOBS=4`)

```
n=15 mode=seed rounds=6 total 50.4s load 26
  clone store            median  10.06s  max  10.07s  failures 0
  first check            median   0.62s  max   0.64s  failures 0
  check                  median   0.08s  max   0.29s  failures 0      (90 runs)
  test _tests FILE, 1st  median   9.29s  max   9.81s  failures 0
  test _tests FILE       median   1.50s  max   2.24s  failures 0      (75 runs)
  gate: test package     median  10.89s  max  12.85s  failures 0
  gate: lint package     median   0.39s  max   0.81s  failures 0
  gate: build server     median   7.07s  max   9.55s  failures 0
```

- 15 worktrees with copied stores took 1.4 GB of free disk together (`df` before and after; other work ran too). `du`
  shows 1.0 GB for each, because APFS shares the blocks.
- 10 worktrees without a copied store: first check 23 s each, 2.9 GB of disk together.
- The shared caches in `~/.cache/blood` are safe with 15 writers in these runs, apart from issue 2519.
- `tools/gate.sh` for one package at 150,000 lines: 4.5 s, 0.6 GB, at load 9.

### Settings

| Setting | Measured effect |
|---|---|
| `BLOOD_JOBS` (10,000 lines, cold `test`) | 1: 76 s. 4: 16 s. 8: 12 s. Unset: 12 s, but `check` takes 3.6 GB instead of 0.8 GB |
| `BLOOD_JOBSERVER_SLOTS=12` | No gain: 8 cold suites at once took 69 s with and without it, 87 against 82 s in a second pair |
| `BLOOD_DAEMON=1` | Does not start with a pinned version (section 3). `check` takes 0.05 s without it |
| `--dev` / release build | 2.5 s / 3.6 s cold at 150,000 lines; 2.3 MB / 0.9 MB |
| `--engine vm` | 10,000 lines: 9 s, but 76 of 344 tests refused because they need native host effects |
| `BLOOD_TEST_COHORT=0` | 96 s instead of 15 s. Never set it |

`BLOOD_JOBS=4` also sets one pool of 4 slots for the whole machine, plus one free slot per process (read). `blood test`
runs most of its work in one process per command: 8 cold suites together used 4 cores.

### Linux container (`linux/run.sh`, now `skeleton/tools/full.sh`; colima, arm64, 0.0.20)

151,000 lines, nothing cached: `check` 13.5 s, 4,220 tests 43 s with 4 jobs, 23 s with 8 jobs. The Mac needed 252 s with
empty caches (0.0.19, load 34). 50,000 lines: 12 s against 86 s (0.0.20, load 20 and 30). The CPU time differs too, 39 s against
127 s, so load does not explain it. I did not find the cause.

### Test tools (`testkit/`, 11 tests pass on 0.0.20, on the Mac and on Linux arm64)

`--seeds 0:500` 1.1 s; `--fuzz 3s` 2,893 cases, 135 edges; a planted `>=` to `>` is found, shrinks from 15 to 5 steps and
replays by token; `--failed` reruns it; 50 UDP probes with 3 ms delay answer in exactly 6 ms on the fake clock; loss,
jitter and disk faults by seed; `@budget(max_heap_allocs: 0)`; `verify.property`, `compare`, `explore`, `conform`, `breaks`.
`--shrink-probes` accepted 0 and other values; I did not measure its effect on quality.

## 3. What does not work

Short reproductions for the Blood project. Nothing was sent anywhere. "Known" gives the open issue.

| Gap on 0.0.20 | Reproduction | Workaround |
|---|---|---|
| **A rebuild links old code** (known, 2519) | `sh issue2519/repro20.sh EMPTY_DIR`, `skeleton/tools/stale-objects.sh EMPTY_DIR` | `BLOOD_QUERY_V2_COLD=1` on every build |
| Changes lost without a message (known: 276, 1982, 1215, 917, 649, 2119, 1765, 594) | `cd canary && blood test`: 8 of 9 fail, each states the right result | Handbook, section 5 |
| Two packages in a cycle give one type two `priv impl`s (release note) | `bugspriv/`: `"a:5" != "b:5"` | No cycles: `tools/deps.py` |
| Undeclared dependencies and cycles are accepted (known, 1601) | `layout/`: `blood check` says ok | `tools/deps.py` |
| The daemon refuses to start under a version pin: `unknown BLOOD_* variable BLOOD_TOOLCHAIN_ACTIVE` | A project pinned to a version other than the default; `blood daemon start` | None needed |
| `BLOOD_JOBSERVER_SLOTS` or `BLOOD_DAEMON` with a new value runs all cached tests again | `blood test pkg/dom05`: 25 executed; with `BLOOD_JOBSERVER_SLOTS=11`: 114 | `tools/env.sh` |
| `blood` inside a member package opens a second store there and tests the whole workspace | `cd pkg/dom01 && blood test`: 344 tests, new `.blood` | Workspace root only |
| Two commands in one store cancel each other | `par/shared.py CHECKOUT 5 shared 3`: 6 to 9 of 15 checks fail with `source was superseded by a newer owner` | One worktree per agent, one command at a time |
| `BLOOD_VERIFY=1 blood test` is refused: `K2 cannot file or lift cross-route contradictions` | Any workspace | Fresh container |
| Bare `blood lint` lists downloaded packages (known, 2577) | `skeleton/`, `blood lint` | Name the package |
| No formatter | `blood --help-all`; none in the source | Lint and review |

**Issue 2519 in detail (measured).** After two calls or two constants change places: `build`, `build --dev` and
`test --release` give the old result on Mac and Linux. Plain `blood test` is right on the Mac but **wrong on Linux arm64**.
Deleting `.blood` does not help. A new checkout with the new code also gets the old object through the shared cache. A
cold build is right, but the next normal build is wrong again. An empty `BLOOD_OBJ_CACHE` in a new checkout is right. A
cold build costs 5 to 8 s at 150,000 lines.

**The three bugs of the release notes.** 276: reproduced. Double `priv impl`: reproduced. 61 (a write through a read-only
slice inside nested structs and arrays): the shape I tried is refused correctly, so I have no reproduction.

**0.0.20 closed none** of the 35 compiler issues I had on my list from 0.0.19 (checked with `gh`). Others that matter to us, read
only: 717 (a local `Vec` is freed after its last use while C still holds its address; I tried no workaround), 581 (eight `with_timeout` blocks in one function pass `check` and fail to build), 2557 (`sql.InTx` in an `@inline`
helper can deadlock), 2345 (tests with simulated services are never cached), 2418 (large `const` tables are slow in
tests), 1866 (a full disk shows as "an I/O fault"). All open titles: `issues-open.tsv` (391).

**Same checkout, separate `--db`:** no failure in 30 checks and 30 tests, 0.35 to 0.42 GB each. But one syntax error of one agent stopped all
five. That is why each agent gets a worktree.

## 4. How to do it

`HANDBOOK.md` is the short version for authors. `skeleton/` is the workspace to start from. From a clean copy:

```sh
tar -C skeleton --exclude .blood --exclude out --exclude sysroot -cf - . | tar -xf - -C NEW_DIR; cd NEW_DIR
. tools/env.sh; blood pkg fetch; blood check; blood test; tools/gate.sh core/room
tools/build.sh server.main && ./out/server out          # token of 32 characters, 1 event
docker build -t blood-linux:0.0.20 tools/linux && tools/full.sh
```

`tools/gate.sh` was checked both ways: exit 0 on good code, exit 1 with the planted bug.

**One workspace or several:** one. At 151,000 lines a one-line edit costs 0.1 to 0.6 s, a single store covers all callers, and
packages compile and test alone inside it. Several workspaces were not measured.

**Package size:** my packages have 4,000 lines and 114 tests: 0.7 s warm, 4 to 11 s cold. The limit in the handbook (5,000 lines, 150
tests) is a choice based on that and on `pkg/http`. I found no hard limit.

**Capabilities (measured in `layout/`):** `caps: []` still allows `needs`. It forbids opening a live layer. A live layer in
an ordinary function is refused everywhere; it belongs in `main` or a test. If a dependency declares a capability, the
`Dep` must grant it.

**First-party packages (`source: .Blood`).** `blood pkg lock` clones from GitHub at the tag of the pinned version (7 to 11 s)
and writes commit and hash. Afterwards `--offline` works. A patched copy, two ways:

1. A git fork (`deps/gitapp`, 0.0.20): the patch arrived in the program. Tested with a local repository and
   `BLOOD_PKG_ALLOW_LOCAL=1`. An `https://` fork is **open**, also whether a private one can log in. All packages that need the
   patched one must come from the fork, else `conflicting dependency sources`.
2. As workspace members (`deps/vendored`, 0.0.19): works for `ui`, `ui.app`, `http.h3`, `quic`, but needs the packages that depend
   on them too, the path `pkg/...`, and `ffi: Ffi {}` added to two manifests. 190,000 more lines, 10 s for a cold check. Not retried
   on 0.0.20, where `http.h3` also needs `http`.

I recommend the fork, and only once we have a patch.

**Cross-building from this Mac (`cross/`, tools in `skeleton/tools/cross`, 0.0.20).**

| Target | Without C | With C | Proof |
|---|---|---|---|
| Linux x86-64 and arm64, glibc | ok | ok | Ran in Debian containers |
| Linux x86-64 and arm64, musl, static | ok | ok | Ran in Alpine (arm64) and Debian (x86-64) |
| WebAssembly | ok, 3.7 KB | ok without libc headers | Called from Node |
| Windows x86-64 | links | links | **Never run**: no Windows here |

- Linux: `tools/cross/sysroot.sh tools/cross/sysroot`, then `BLOOD_CC=$PWD/tools/cross/linux-cc`, for musl also `BLOOD_MUSL_SYSROOT`.
  Without these the linker finds no libc.
- Windows: `BLOOD_CC=$PWD/tools/cross/windows-cc` compiles for the Microsoft ABI and links zig's MinGW libraries. An
  experiment. The official way needs the Microsoft SDK, whose license a person has to accept.
- WebAssembly: `BLOOD_WASM_LD=/opt/homebrew/opt/lld@22/bin/wasm-ld`, every exported name in `ffi.symbols`.
- **Old processors:** programs for x86-64 need AVX2 and crash with `SIGILL` without it. `BLOOD_CPU=generic` fixes that. Other
  values (`x86-64-v2`) had no useful effect in a cross build. Self-hosters with small servers need the generic build.
- The x86-64 compiler does not start under emulation here (`CPU ISA level is lower than required`). Tests on Linux run on arm64;
  x86-64 tests need a real x86-64 machine.

**Versions.** The pin is in `workspace.blood`. `skeleton/tools/upgrade.sh` was rehearsed from 0.0.19 to 0.0.20. After a change of the pin
the first check of a worktree took 10.2 s and its tests ran again. The 0.0.20 binary refuses a 0.0.19 pin, so a newer default can stop older worktrees.

## 5. Costs

| What | Cost | How measured |
|---|---|---|
| Memory per agent | 0.05 to 0.5 GB for `check` and own tests, 0.9 GB for a package cold | `bench/run.py`, largest process |
| Full suite on the Mac | 2 to 3 GB; 5 at once: 6 to 89 s warm, depending on other load | `par/full.py` |
| Full suite on the Mac with a warm object cache | 86 s (0.0.20) | `par/final.sh` |
| Shared object cache | 2.1 GB after this spike | `du -sh ~/.cache/blood/objs` |
| Generated file with 2,000 types that derive Json | 18,000 lines: 4.9 s cold, 1.3 s per change | `gencode/make.py` |
| Server at 150,000 lines for Linux / Windows | 17 s / 4 s, cold plan | `bench/run.py` |

The generated workspace repeats four real modules under different names. Real code will have larger functions and more
types across packages, so expect longer times than in the table; the sample of Blood's own code gives the direction.

**How many at once:** 15 is proven for the daily loop. More than 5 full suites at once on the Mac were not tried.

## 6. Traps

The language traps stand in the handbook. For whoever runs the project:

- Run `blood check` before `blood test`: a refusal is printed once per affected test.
- A pipe hides the exit status of a gate (`blood test | tail`). My first gate did that; it is fixed and tested.
- `blood cache prune --dry-run` shows the size of the shared cache; nothing was due at 2.2 GB.
- A clean checkout on a new machine needs `blood pkg fetch` before `blood check`.
- `/private/tmp` is not visible inside colima containers. Send files through `tar` or `docker cp`.
- Docker here has no BuildKit: `TARGETARCH` is empty.

## Open

- A Windows program from the Mac has never been started.
- An `https://` fork for patched packages, and one on a private Forgejo.
- Tests on real x86-64 Linux, where issue 2519 is also reported for plain `blood test`.
- `std.tasks` with a deterministic scheduler, and packages kept inside the repository through `BLOOD_PKG_CACHE`.
- Why 1 test of `pkg/http` failed and 53 were refused in my copy of the sources.

## Left behind

An early `rm -rf ws/*` was denied by the safety check, so I left the large test directories in place: `par/`, `ws/`, `ws20/`,
`jobs/`, `real/`, `gencode/`, `linux/dl/`, `bench/objs-*`, `cross/sysroot/` (about 49 GB by `du`, much of it shared blocks). They can go; keep
`skeleton/`, `testkit/`, `canary/`, `issue2519/`, `gen/`, `bench/*.sh|*.py|*.txt` and the two documents. My containers and images are
removed. Outside this directory only `~/.cache/blood` grew.
