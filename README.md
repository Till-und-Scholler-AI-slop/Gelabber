# Gelabber

**Chat, voice and live screen sharing for a community, on your own server.**

[![CI](https://github.com/Till-und-Scholler-AI-slop/Gelabber/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Till-und-Scholler-AI-slop/Gelabber/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Till-und-Scholler-AI-slop/Gelabber)](https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Gelabber gives a group text channels, voice channels and Go Live: whoever
goes live shows everyone in the voice channel a screen or a window, and
several people can be live at once. It runs from one `docker compose up`,
in the browser and as a native desktop app for Linux and Windows.

*Selbst hosten, frei reden.*

![Gelabber overview](docs/assets/readme-hero.png)

<p align="center">
  <img src="docs/assets/readme-chat.png" width="48%" alt="A text channel" />
  <img src="docs/assets/readme-voice.png" width="48%" alt="A voice room" />
</p>

## Features

- **Voice rooms** with camera and Go Live, several streams at the same time,
  three stage views (grid, focus, cinema) and a call bar that stays with
  you while you read chat.
- **Text chat:** servers with channels and categories, direct messages,
  replies, reactions, search, link previews, GIFs, file attachments.
- **Clients:** a web app that installs as a PWA, and a native desktop app
  for Linux and Windows with global push-to-talk, a tray icon and its own
  updater.
- **Noise suppression in the client** (RNNoise, or DeepFilterNet3 as the
  stronger level; self-hosted assets) and an
  input sensitivity gate (automatic or a threshold) that sends silence
  between your words. No audio leaves your server for processing.
- **Themes:** 14 presets and a theme editor, checked for contrast.
- **Notifications:** Web Push and desktop notifications, per channel and
  per server.
- **Self-hosted media:** your own mediasoup SFU and coturn. Signaling is
  Gelabber's own WebSocket protocol; no third-party call service is
  involved.
- **Operations:** Prometheus metrics, a Grafana dashboard, backup and
  restore scripts, a release gate that promotes exactly the images CI
  tested.

## Status

Gelabber is built and run by two people and used daily by one group of
friends. What that means for you:

- Releases are frequent; see the
  [release notes](https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases).
  Each one says what was checked and what was not.
- Both clients, web and desktop, speak German and English; each account
  chooses its language.
- Calls with more than a handful of people and communities beyond the
  authors' own have not been measured.
- The Windows installer is not code-signed, so SmartScreen warns on the
  first install.

## Quick start

You need Docker with Compose.

```bash
git clone https://github.com/Till-und-Scholler-AI-slop/Gelabber.git
cd Gelabber
cp deploy/compose/.env.example deploy/compose/.env
cd deploy/compose
docker compose up -d
```

Then open [http://localhost](http://localhost) and create an account.

- Compose pulls the published images
  (`ghcr.io/till-und-scholler-ai-slop/gelabber/{api,web,media}`).
  `docker compose up --build` builds them from source instead; on arm64
  that is required, because the published images are `linux/amd64`.
- Postgres, Redis and the MinIO console listen on loopback only.
- Voice needs UDP that does not pass through the reverse proxy: coturn on
  3478 plus its relay range, and the SFU on 10000 plus one port per further
  media worker.

For a real deployment (TLS, an existing reverse proxy, TURN, backups,
metrics, upgrades and rollbacks) read the
[operator guide](deploy/README.md). Before you expose an instance, read its
"Security" section.

## Desktop app

| Platform | Install |
|---|---|
| Windows | `gelabber-native-windows-x64-setup.exe` from the [latest release](https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases/latest). It updates itself afterwards. |
| Arch Linux | `curl -fsSL https://till-und-scholler-ai-slop.github.io/Gelabber/install.sh \| sudo sh` adds the signed pacman repository and installs `gelabber-desktop`. Details and the key fingerprint: [desktop/packaging/arch/README.md](desktop/packaging/arch/README.md). |
| Other Linux | `gelabber-native-linux-x64.tar.gz` from the latest release. |

On its first start the app asks for your server's address. The app
follows the newest release and works with a server at most one
minor version apart (app v0.14 with a server v0.13, v0.14 or v0.15), so a
server should stay at most one minor version behind the newest release; see
[Supported upgrades](deploy/README.md#supported-upgrades). Phones use the
web app: [installing Gelabber as a PWA](docs/v0.6-pwa.md).

## Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

### What is signed

The Windows release workflow signs these binaries, all built from this
repository:

- `gelabber.exe` — the main application
- `uninstall.exe` — the uninstaller
- `gelabber-native-windows-x64-setup.exe` — the installer

`gelabber_media.dll` is not signed: it contains libwebrtc, which is not
this project's own code. Signed installers may include unsigned third-party
libraries.

### Team roles

| Role | Members |
|---|---|
| Committers and reviewers | [Members of Till-und-Scholler-AI-slop](https://github.com/orgs/Till-und-Scholler-AI-slop/people) |
| Approvers | [@SilasSch](https://github.com/SilasSch), [@rafiistcool](https://github.com/rafiistcool) |

All team members with signing authority use multi-factor authentication on
their GitHub and SignPath accounts.

### Build and signing process

1. Every signed release is built by the GitHub Actions workflow
   `.github/workflows/desktop-release.yml` on GitHub-hosted runners,
   triggered by a version tag.
2. The workflow submits the build artifacts to SignPath for signing.
3. **Every signing request requires manual approval** by an approver in the
   SignPath dashboard before the certificate is applied.
4. The signed installer is published to the GitHub release only after
   signing succeeds.

Local builds, manually uploaded binaries and artifacts from forks are not
signed.

### Privacy

The desktop app connects to the Gelabber server you configure. Beyond that
server:

- **Update checks:** by default the app checks
  `https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases/latest/download/latest-native.json`
  at startup and every six hours for a newer version. You can turn this off
  in Settings › App. The check is a plain HTTPS GET; no account data or
  device identifier is sent.
- **No telemetry:** the app collects no analytics and sends no crash
  reports.

The server you connect to handles your messages, calls and account. If the
operator of that server publishes a privacy policy, it applies to data the
server holds. This policy covers only what the desktop app itself does
outside your chosen server.

## Documentation

| Topic | Where |
|---|---|
| Running an instance | [deploy/README.md](deploy/README.md) |
| The desktop app: building, tests, updates | [desktop/README.md](desktop/README.md) |
| Protocols and UI reference for the native client | [docs/native/](docs/native/) |
| The SFU: build, checks, rollback | [docs/v0.4-mediasoup-migration.md](docs/v0.4-mediasoup-migration.md) |
| Rules for changes and for CI | [AGENTS.md](AGENTS.md), [CONTRIBUTING.md](CONTRIBUTING.md) |

## Repository layout

| Path | What it is |
|---|---|
| `backend/api/` | REST API and WebSocket gateway: Rust, axum, sqlx on Postgres, Redis, S3 storage |
| `backend/media/` | The SFU service: mediasoup through its official Rust binding |
| `backend/shared/` | What API and SFU must agree on (media tickets, ICE URLs, emoji data) |
| `web/` | The web client: React, Vite, mediasoup-client, a service worker with Web Push |
| `desktop/` | The native app: egui, with a C++ media core on libwebrtc and libmediasoupclient; its own Cargo workspace |
| `deploy/` | Docker Compose with Caddy, Postgres, Redis, MinIO, coturn, Prometheus and Grafana |

Dependency versions are pinned exactly; the manifests and
`deploy/compose/compose.yaml` hold them.

## Development

Without Compose, with Postgres, Redis and MinIO running locally:

```bash
cd backend
set -a; . api/.env.example; set +a; cargo run -p gelabber-api
set -a; . media/.env.example; set +a; cargo run -p gelabber-media
cd ../web && npm run dev
```

`npm run dev` proxies `/api` and `/ws` to `:8080` and `/media` to `:8081`.
The media service builds mediasoup's native worker; set up the
[pinned native build tools](docs/v0.4-mediasoup-migration.md#gepinnter-nativer-build)
first.

Checks, as CI runs them:

| Area | Commands |
|---|---|
| Backend (`backend/`) | `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, tests through `backend/build/run-native-ci.sh` (see [AGENTS.md](AGENTS.md)) |
| Web (`web/`) | `npx playwright install chromium-headless-shell` once, then `npm run lint`, `npm test`, `npm run test:checks`, `npm run build` |
| Desktop (`desktop/`) | see [desktop/README.md](desktop/README.md); it needs a prebuilt libwebrtc package |
| Deployment | `python3 -m pip install --require-hashes --target ~/.cache/gelabber-pyyaml -r deploy/compose/tests/requirements.txt` once (the pinned PyYAML; Debian's Python needs `python3-pip`), then `PYTHONPATH=~/.cache/gelabber-pyyaml python3 -m unittest discover -s deploy/compose/tests`; `python3 deploy/compose/tests/run_parallel.py` with the same `PYTHONPATH` runs them on all cores |

Call sounds are synthesized in the client
(`web/src/voice/callSoundSynth.ts`), there are no audio files;
`npm run test:call-sounds-smoke` in `web/` checks them in a browser without
a running API.

## Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md)
says how branches, reviews and releases work here.

## Security

Please report a vulnerability privately, not in a public issue:
[SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE). Third-party components keep their own licenses:
[desktop/packaging/native/THIRD-PARTY-NOTICES.txt](desktop/packaging/native/THIRD-PARTY-NOTICES.txt)
for the desktop app, and the license files next to the bundled fonts, emoji,
RNNoise and DeepFilterNet3 assets.
