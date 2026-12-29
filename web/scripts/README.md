# Scripts

Every check here runs in a workflow; every tool is started by hand for a use
the document named in the table describes. Run all of them from `web/`.

## Checks

The pre-push hook runs ESLint and the TypeScript check; the tests and the
bundle are left to CI. For a standalone build, use `npm run build` to include
type checking.

On macOS, start Docker before running `npm run test:checks`. The teardown tests use Linux process IDs and executable paths
from `/proc`. They run in the Node build image from `web/Dockerfile`, with
the web folder mounted read-only and the network disabled.

| What                                                                                                                                                                                                                                       | Where it runs                                                                                    | Needs                                                                      |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------- |
| `npm run test:checks` (`checks.mjs`): the E2E harness checks, the RNNoise benchmark (`audio/benchmark-rnnoise.mjs`) and the smokes `smoke-chat-scroll`, `smoke-phone-layout`, `smoke-lazy-parts`, `smoke-member-list`, `smoke-boot-splash` | every pull request and push that touches `web/` (`ci.yml`, job `web-checks`)                     | Chromium (`npx playwright install chromium-headless-shell`)                |
| `npm run test:field-gallery` (`field-gallery.mjs`)                                                                                                                                                                                         | the same job                                                                                     | Chromium                                                                   |
| `generate-emoji-data.py --check`                                                                                                                                                                                                           | the same pull requests and pushes, job `web-lint-build`                                          | Python                                                                     |
| The E2E scenarios (`e2e/fault-run.mjs` with the profiles in `e2e/profiles.mjs`)                                                                                                                                                            | `e2e-extended.yml`, quick on version pushes, full on schedule, manually and for releases         | built API and SFU, Postgres, Redis, MinIO; see the header of `e2e/run.mjs` |
| `npm run test:e2e-server` (`e2e/server-checks.mjs`): `e2e/chat-workflows`, `e2e/search-context`, `e2e/webapp-accessibility`, `smoke-reactions`, `smoke-call-sounds`, `smoke-audio-processing`, `smoke-source-audio`                        | the same workflow                                                                                | API, SFU and a Vite dev server at `GELABBER_SMOKE_URL`                     |
| `npm run test:pwa-smoke` (`smoke-pwa.mjs`)                                                                                                                                                                                                 | the same workflow                                                                                | the built `dist` behind the production nginx; see `docs/v0.6-pwa.md`       |
| `mutation/`: Stryker's own `package.json`, lock, `.npmrc` and config, for mutation testing of `web/src` (GEL-388)                                                                                                                          | `mutation-web.yml`: weekly on the development line, by hand, and on pull requests that change it | its own `npm ci` in that folder; nothing in it is run by hand              |

A check that is known to fail stays in its script's list of expected failures
(`e2e/expected-failures.mjs`), with the issue that ends it and the failure
message it expects. The run fails when such a check passes, so its entry goes
with the fix, when it fails with another message, when it did not run although
the run included it (renamed or no longer reached; a filter such as
`GELABBER_A11Y_ONLY` leaves checks out), and when no check passed.

## Started by hand

| What                                                                              | For                                                                                                    | Described in                                 |
| --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | -------------------------------------------- |
| `npm run test:browser-smoke` (`smoke-two-browsers.mjs`, with `smoke-netem.mjs`)   | two accounts through a running Compose stack with TURN, before a deployment change                     | `deploy/README.md`                           |
| `npm run test:whiteboard-smoke` (`smoke-whiteboard.mjs`)                          | two accounts on one server's whiteboard (GEL-284), against any local stack                             | the script's header                          |
| `npm run measure:screen-sharpness` (`smoke-screen-sharpness.mjs`)                 | what a Live loses under a tight network (GEL-26): it measures and asserts nothing; needs root for `tc` | the script's header                          |
| `npm run test:e2e-app` (`e2e/run.mjs`)                                            | one profile against a running stack while working on a scenario                                        | the script's header                          |
| `npm run test:e2e-held-renderer-control` (`e2e/held-renderer-native-control.mjs`) | the negative control of the held renderer                                                              | the script's header                          |
| `load/` (`npm run test:load-chat`, `-connections`, `-call`, `-search`)            | load measurements against a stack                                                                      | `load/README.md`                             |
| `audio/build-*.sh`, `audio/deepfilternet*`                                        | reproducible builds of the noise filters' WASM                                                         | the header of `audio/build-deepfilternet.sh` |
| `video/build-segmentation.sh`                                                     | build of the camera backgrounds' WASM from `desktop/background`                                        | `desktop/background`                         |
| `parity/`                                                                         | the web reference pictures for the desktop app's parity comparison                                     | `.claude/skills/native-parity/SKILL.md`      |
| `generate-icon-variants.py`                                                       | the one-colour variants of the app icon (GEL-214), after `icon-192.png` changed                        | `src/pwa/ICONS.md`                           |
| `landing/seed.mjs`, `landing/shot.mjs`, `landing/lan-map.py`                      | screenshots for the landing page's link preview and the README                                         | `docs/design/v0.10/README.md`                |
| `landing/serve.mjs`                                                               | the landing page as the web container serves it, on this machine                                       | the script's header                          |
| `landing/preview.mjs`                                                             | pictures of the landing page's parts, and checks of it in Chromium, Firefox and WebKit                 | the script's header                          |
| `landing/posters.mjs`                                                             | the still pictures of the landing page's Lives                                                         | the script's header                          |
| `public-pages/prerender.mjs`                                                      | part of `npm run build`                                                                                | `package.json`                               |
| `compress-assets.mjs`                                                             | part of `npm run build`                                                                                | `package.json`                               |
