# AGENTS.md

Only what the checks cannot catch. CI (`ci-ok`, including `pr-rules`), the
tests in `deploy/compose/tests`, the lints and the Stop hook
`.claude/hooks/fast_checks.py` enforce the rest, and their messages say how
to fix a failure.

## Work

- `origin` is GitHub (`Till-und-Scholler-AI-slop/Gelabber`); use `gh`.
- Every change has a Linear issue in the project Gelabber (team `GEL`,
  label Bug, Feature or Improvement, an open milestone), assigned to whoever
  asked for the work. Without Linear access, open a GitHub issue and ask a
  maintainer for its `GEL-<n>`.
- Branch from the development line
  (`git branch -r --list 'origin/v[0-9]*' --sort=-version:refname | head -1`)
  as `<type>/gel-<n>-<short-description>` (feature, fix, docs, ci, refactor,
  chore); the pull request targets it and says `Fixes GEL-<n>`. One pull
  request per fix.
- Merge only when the maintainer who owns the pull request says so, once
  `ci-ok` is green. The rafistack queue (`.agents/toolkit.json`) merges its
  own pull requests into the development line once `ci-ok` is green and its
  review gate approved them.

## Checks

Run the tests of what you changed, as the commands below do. CI runs the full
suites on every pull request; a full run here is for a change that CI cannot
test or a failure that only the whole suite shows.

- Web (`web/`): `npm run lint`, `npm test -- src/<folder or file>` (Chromium
  for `*.browser.test.tsx`: `npx playwright install chromium-headless-shell`).
  Full: `npm test`, `npm run test:checks`, `npm run build`.
- Backend (`backend/`): `cargo fmt --all -- --check`,
  `CARGO_PROFILE_DEV_DEBUG=0 DOCS_RS=1 cargo clippy --locked --workspace --all-targets -- -D warnings`
  (the push hook's settings; others compile every dependency again). Tests
  need Postgres, Redis and MinIO, and a Postgres and a Redis server per
  concurrent run, which `.claude/skills/test-services/own-postgres.sh` starts:
  `.claude/skills/test-services/own-postgres.sh sh -c 'cd backend && cargo nextest run --locked --workspace -E "test(<name>)"'`.
  Full: the same without `-E`.
- Deploy and CI scripts: `python3 -m unittest <test_module>` in
  `deploy/compose/tests`, with the PyYAML that its `requirements.txt` pins.
  Full: `python3 deploy/compose/tests/run_parallel.py`, on all cores, as CI does.
- Desktop: `desktop/README.md`.
- Git hooks (`git config core.hooksPath .githooks`): the fast checks on
  commit, and on push the lint and type checks `.agents/toolkit.json` lists
  for each package the pushed commits change; CI runs the full suites and
  builds (`ciOnly`).

## Judgment

- A test states behaviour someone relies on and fails when it breaks. A fix
  comes with a test that fails without it. A failing test is fixed in the
  code, never deleted, skipped or loosened. Tests wait for events, not time.
- Use the smallest test that reproduces the failure. Reserve Quick E2E for
  critical journeys across real components. Explain new coverage and measure
  the impact on the ten-minute goal (see [test strategy](CONTRIBUTING.md#choosing-a-test)).
- The server serves web and desktop clients of the current and the previous
  minor version; desktop app and server may be one minor version apart
  either way. Code kept for an older version says `remove in vX.Y`. Data
  changes only through migrations.
- Signaling, media and audio processing stay self-hosted. Keep the locked
  versions; a change updates only the dependency it needs.
- Performance claims state only what was measured; a recorded result is
  never edited.
