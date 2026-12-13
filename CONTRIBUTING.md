# Contributing to Gelabber

Thanks for looking into Gelabber. Two people maintain it, so small, focused
changes are reviewed fastest.

## Reporting a bug

Open an [issue](https://github.com/Till-und-Scholler-AI-slop/Gelabber/issues)
with:

- the Gelabber version (the release or image tag you run),
- the client (browser and version, or desktop app on Linux or Windows),
- what you did, what you expected and what happened,
- for call problems: the diagnostics export from the call settings.

A security problem does not belong in a public issue: see
[SECURITY.md](SECURITY.md).

## Proposing a change

For anything larger than a fix, open an issue first and describe what you
want to change and why. A few decisions are settled, and a pull request
against them will not be merged:

- Signaling is Gelabber's own WebSocket protocol. No LiveKit, Daily, Agora,
  Twilio, Stream or Socket.IO.
- mediasoup is the only SFU, with no fallback or backend selector.
- Audio processing runs in the client with self-hosted RNNoise and
  DeepFilterNet3 assets.
- Dependency versions are pinned exactly. A change updates only the
  dependencies it needs.
- The two clients stay at parity: a feature of the web client gets its
  counterpart in the desktop app.

## Planning

Maintainers plan the work in Linear. Every Linear issue is mirrored as a
GitHub issue in this repository and kept in sync both ways, so you can read,
open and discuss issues here as usual. Each release is a milestone whose
description states its goal, and the assignee of an issue is the person
working on it right now.

## Setting up

[README.md](README.md) has the quick start and the development commands;
[desktop/README.md](desktop/README.md) covers the desktop app, which needs
a prebuilt libwebrtc package.

## Branches and pull requests

- The **development line** is the newest version branch (`v0.10`, `v0.11`,
  …). Branch off it and open your pull request against it. `main` holds
  what is released and only receives release and hotfix pull requests.
- One pull request per fix or feature.
- A maintainer reviews every pull request before it is merged. Changes
  reach `main` and the version branches only through pull requests.
- Commit messages say what changed, in the style of the history:
  `<area>: <what changed>`, then a few lines on why.

CI checks branch names, the issue link and the target branch (the job
"Branch rules"). [AGENTS.md](AGENTS.md) has the rest, written for coding
agents; it binds people the same way.

## Before you open a pull request

Run the checks of the area you touched:

| Area | Commands |
|---|---|
| Backend (`backend/`) | `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, the tests as [AGENTS.md](AGENTS.md#checks) runs them |
| Web (`web/`) | `npx playwright install chromium-headless-shell` once, then `npm run lint`, `npm test`, `npm run test:checks`, `npm run build` |
| Desktop (`desktop/`) | `cargo fmt`, `cargo clippy` and `cargo test` as in [desktop/README.md](desktop/README.md) |
| Deployment and workflows | `python3 -m pip install --require-hashes --target ~/.cache/gelabber-pyyaml -r deploy/compose/tests/requirements.txt` once (the pinned PyYAML; Debian's Python needs `python3-pip`), then `PYTHONPATH=~/.cache/gelabber-pyyaml python3 -m unittest discover -s deploy/compose/tests`; `python3 deploy/compose/tests/run_parallel.py` with the same `PYTHONPATH` runs them on all cores |

CI runs the areas a pull request touches; `ci-ok` is the one required
check.

A few habits of this repository:

- A fix comes with a test that fails without it, where the code can be
  tested. The other rules for tests are in [AGENTS.md](AGENTS.md#judgment).
- Both clients speak German and English: interface text goes into the
  catalogs in both languages (`web/src/i18n`, `desktop/i18n`). The German
  is informal ("du"); match the wording around it.
- Say only what was measured about performance.
- Shipped database migrations are never edited; add a new one.

## Choosing a test

Start with the smallest test that observes the failure. Use a unit test for
a rule, a browser component test for focus, layout or scrolling, and a
service integration test for database or API behaviour. Use end-to-end
(E2E) tests for user journeys that need real clients and services together.

- **Pull requests** run the affected checks. Merge once reviewed and
  `ci-ok` is green.
- **Quick E2E** runs on relevant pushes to a version branch. Keep it to
  critical Chromium and native client journeys. The goal is under ten
  minutes from push to result. For additions, explain the gap in existing
  coverage and report measured time before and after, including queue time.
- **Extended E2E** covers the broader browser, media and desktop matrix.
  It runs on release and hotfix pull requests and can run manually.
  Once the schedule is on the default branch, it also runs at 02:23 UTC
  against the latest development line. Verify the tested commit in the
  run summary before relying on a result for a release.

To check the full suite on demand, substitute the branch to test in
`gh workflow run e2e-extended.yml --ref v0.18 -f quick=false`.

When a run fails, link the run and tested commit in one issue per cause.
Check the first failure and its artifacts before investigating later
timeouts. Reproduce it in isolation, record how often it fails, and add
a regression test that fails before the fix. Wait for observable events.
A green retry alone does not resolve a failure.

## License

By contributing you agree that your contribution is licensed under the
[MIT License](LICENSE).
