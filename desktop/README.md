# Gelabber Desktop

Native desktop client for Linux x64 (Omarchy/Hyprland/Wayland first) and
Windows x64: an egui app in Rust (`gelabber/`, `ui/`, `call/`, `client/`)
with a native media core instead of a browser's WebRTC, and no web view.

Status: the native app replaces the Tauri app from 0.9 on. The Tauri app
(a Tauri 2 window around the web client, released from v0.5.0 to 0.8.x) was
removed in 0.9 without a fallback. On Arch the package `gelabber-desktop` is
the native app from 0.9 on. On Windows the Tauri app's updater installed the
native app up to 0.13; from 0.14.0 on no `latest.json` is uploaded, so it finds
no update and the native app is installed by hand. Up to 0.14.0 the native app took over the Tauri
app's settings on its first start; 0.14.1 dropped that import, and the web
client dropped its Tauri code.

## Layout

| Path | What |
|---|---|
| `native/` | C++ media core: libmediasoupclient + libwebrtc behind a C ABI (`include/gelabber_media.h`), built as one shared library |
| `native/libwebrtc.env` | Pins: libwebrtc M140 commit, libmediasoupclient commit, libsdptransform tag |
| `native/scripts/` | Reproducible libwebrtc builds (Linux, Windows), the check whether the `libwebrtc-packages` release holds a package (`libwebrtc-stored.sh`) and the fetch of a stored package against its listed SHA-256 (`libwebrtc-fetch.sh` for Linux, `libwebrtc-fetch.ps1` for Windows, used by `desktop-native.yml` and `e2e-extended.yml`); a test desktop session with a ScreenCast portal |
| `native/patches/` | Patches applied to libwebrtc; `libmediasoupclient/` to libmediasoupclient |
| `native/tests/app_audio_mix_test.cc` | The source-audio mix against simulated sound cards whose clocks are off; plain C++, built and run by `core/tests/voice.rs` with the host's compiler |
| `native/tests/window_program_test.cc` | Which program a window picked for a Live belongs to (`native/src/window_program.h`, GEL-230), on made-up titles and processes: named only without doubt; plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/pipewire_chunk_test.cc` | Application sound on Linux stays inside PipeWire's buffer whatever offset and size a chunk carries; plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/playout_limiter_test.cc` | The playout limiter for volumes above 100 % on generated mixes; plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/signal_level_test.cc` | The capture's level in dB of full scale (`native/src/signal_level.h`, `inputDb` of `gm_audio_levels`), which the app holds against -80 dBFS for the notice of a microphone that sends no sound (GEL-169): a signal at -69 dBFS stays above it, zeros, a constant offset and a converter's last bit below; plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/strong_filter_test.cc` | The "strong" microphone filter's slot (`native/src/strong_filter.h`) against a fake filter: built off the audio thread, warm-up, restart per stream, fallback to RNNoise when it cannot be built, fails or is too slow; plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/background_filter_test.cc` | The camera's background slot (`native/src/background_filter.h`, GEL-184) against a fake effect: without an effect pictures pass unchanged, with one only finished pictures come out, and none once it failed or took more than 40 ms per picture over five seconds; plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/system_echo_test.cc` | Which sound the echo canceller knows (`native/src/system_echo.h`, GEL-263), against a fake system sound: the output's while it can be read and echo cancellation runs, after a change of the output the new one's, after a change of the system's default the one the playout is on, otherwise the app's own, and the blocks it is cut into (`native/src/loopback_timeline.h`); plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/audio_device_switch_test.cc` | Switching the microphone or speakers against a fake device module that refuses devices: restart, and rollback to the previous device; plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/raw_fallback_test.cc` | A microphone in raw mode that is unplugged during a call (`native/src/raw_fallback.h`, GEL-741): the one that takes its place is opened without raw mode when it has none; plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/audio_device_list_test.cc` | The audio device list (`native/src/audio_device_list.h`) from a fake module that cuts names as libwebrtc's PulseAudio module does: every name and id is valid UTF-8, a character the cut splits is dropped, and each id finds its device (GEL-492); plain C++, built and run by `core/tests/voice.rs` like the mix test |
| `native/tests/decoder_restart_test.cc` | A GStreamer decoder in front of a software one whose pipeline fails while it runs (`native/src/decoder_restart.h`): after frames it starts afresh once, before its first frame or a second time the software decoder takes over (GEL-520); plain C++, built and run by `core/tests/mediasoup_loopback.rs` |
| `native/tests/h264_encoder_choice_test.cc` | Which H264 encoder "Video nur in Software kodieren" leaves a video with (`native/src/h264_encoder_choice.h`): the software one, or without one the hardware's, so that a running picture does not stop (GEL-190); plain C++, built and run by `core/tests/mediasoup_loopback.rs` |
| `background/` | Rust crate `gelabber-background`, without dependencies: finds the person in a picture with MediaPipe's selfie segmentation model (`model/PROVENANCE.json`) and replaces the background; the web client's WASM is built from it too (`web/scripts/video/build-segmentation.sh`) |
| `core/` | Rust crate `gelabber-media-core`: safe API over the C ABI |
| `core/tests/mediasoup_loopback.rs` | Loopback call against mediasoup 0.36 with the server's router codecs (VP8 and H264 in three layers, VP9 as SVC, AV1 as one stream); on Windows also application sound through process loopback |
| `core/tests/source_preview.rs` | Video sinks for views in the app: a local source without a producer, scaling and rate limits, sinks going away mid-frame |
| `core/tests/screen_capture.rs` | Screen capture through the portal, H264, mediasoup, native decode, and the screen as the web client shares it: VP8 in two simulcast layers (`GELABBER_TEST_SCREEN=1`); on Windows the primary monitor through Windows.Graphics.Capture as VP8 in two layers (`GELABBER_TEST_SCREEN_MONITOR=1`) |
| `core/tests/voice.rs` | Microphone modes, RNNoise, DeepFilterNet3, device selection, Opus through mediasoup, playout, the microphone's sound as a voice message's recorder gets it (`GELABBER_TEST_AUDIO=1`) |
| `core/tests/opus.rs` | The Opus encoder and decoder of voice messages; needs no device |
| `core/tests/video_decoder.rs` | A video file's VP8, VP9, AV1 and H264 with B-frames decoded outside any call: a picture per unit in display order, the units' timestamps, the sink's limits, a broken unit, a dropped decoder; on the fixtures `core/tests/fixtures/video/make.sh` writes (H264 where the system decodes it, a must with `GELABBER_EXPECT_H264=1`) |
| `i18n/` | Rust crate `gelabber-i18n`: the interface text in German and English, one catalog per namespace, and the check that no text is left outside them |
| `testing/` | Rust crate `gelabber-testing`, for tests only: `missing` skips a test whose tool or service the machine lacks, and fails it in CI (GEL-375); `private_bus` starts a session bus (Linux), `People` the Chromium people of `call.mjs` |
| `client/`, `call/`, `ui/`, `gelabber/` | The app (egui, no web view): REST and gateway, calls, the interface with `ui/src/platform/` (docs/native/platform.md), the binary; see "Native app" below |
| `parity/` | Renders the native scenes headless and scores them against the web client's screenshots; `parity/reference/` keeps the setup page (in the sign-in pages' frame), the Tauri app's update notice, its "Server wechseln …" (now "Adresse wechseln …") in the user menu and the install offers it left out, the references of the scenes `setup*`, `update-*` and those with `desktop` |
| `packaging/native/` | The packages: `tarball.sh`, `check-core.sh`, `check-glibc.sh` and `sysroot-cc.sh` (Linux), `windows/installer.nsi` (NSIS) and the scripts `desktop-native.yml` runs on Windows (`windows/*.ps1`: `updater-key.ps1`, `stage-installer.ps1`, `authenticode.ps1`, `build-installer.ps1`, `checksum-installer.ps1`, `sign-update.ps1`, `install-test.ps1`, `check-binaries.ps1`, `loopback-address.ps1`, `smoke.ps1`), `version.sh` (the app's version for them and `release.yml`), `smoke.sh`, `install.sh` (the tarball's launcher entry), desktop entry, READMEs, `THIRD-PARTY-NOTICES.txt` (generated) |
| `packaging/lint.sh` | shellcheck and PSScriptAnalyzer over the packaging scripts, as CI runs them (`--install <dir>` fetches the pinned versions) |
| `packaging/arch/` | The pacman package `gelabber-desktop` (`arch/native/PKGBUILD`) and repository; see its README |
| `packaging/flatpak/` | The Flatpak `io.github.till_und_scholler_ai_slop.Gelabber` (the tarball repackaged) and its repository, not published yet; see its README |
| `packaging/icons/` | The app icon (`icon.png`, `icon.ico`) for the packages and the installer |
| `packaging/updater.pub` | The public key updates are checked with (see "Updates") |
| `packaging/third-party-notices.py` | Writes `packaging/native/THIRD-PARTY-NOTICES.txt`; its tests are in `packaging/tests/` |

## Native app

`desktop/gelabber` is the egui app (plan: `docs/v0.9-plan.md`). It links the
media core, so it needs `GELABBER_LIBWEBRTC_DIR` (the core is built) or
`GELABBER_MEDIA_LIB_DIR` (a built `libgelabber_media.so`, e.g. from a
release tarball), see "Building".

```sh
cargo run --manifest-path desktop/Cargo.toml -p gelabber -- --server https://gelabber.example.org
cargo test --manifest-path desktop/Cargo.toml -p gelabber-i18n -p gelabber-client -p gelabber-call -p gelabber-ui -p gelabber
cargo clippy --manifest-path desktop/Cargo.toml -p gelabber-i18n -p gelabber-ui -p gelabber --all-targets -- -D warnings
# Starts it for 10 s with no server and empty settings (Xvfb when there is no display):
desktop/packaging/native/smoke.sh desktop/target/debug/gelabber 10
```

Server and settings: in the Tauri app's config directory
(`~/.config/io.github.till-und-scholler-ai-slop.gelabber`, Windows:
`%APPDATA%\io.github.till-und-scholler-ai-slop.gelabber`), with its
`desktop.json` (docs/native/platform.md). Server choice, first match wins:
`--server <url>`, `GELABBER_SERVER`, `server` in `desktop.json`, else the
first start. It offers "Konto anlegen" and "Anmelden" on gelabber.com
(`Hosted::GELABBER` in `ui/src/setup.rs`), which the app contacts only after
one of the two was clicked. "Eigener Server" leads to the address field: it
takes an address or an invite link, whose server it connects to and whose
invite then opens. Only an address where Gelabber answered is stored. Tests
and the parity tool pass a `Hosted` of their own. "Adresse wechseln …" in
the user menu, or Ctrl+Shift+S, opens the address field with the way back.
`GELABBER_SMOKE=<seconds>` makes the app end after that long, with 0 once it painted its setup or login screen; CI's
smoke tests use it. `--software-render` draws this start without the
graphics card; `--autostart` is the start the system makes at sign-in
(docs/native/platform.md).

Language: German or English. Before any window the app
takes the language this device showed last (`locale` in `settings.json`),
else the system's (Linux: `LC_ALL`, then `LC_MESSAGES`, then `LANG`;
Windows: the user's locale), else English. Signed in, it follows the
account's language (`user.locale`): on sign-in, on the gateway frame `lc`
and after a change under Einstellungen → App & Hilfe → Sprache, and keeps
it in `settings.json` for the next start. The text lives in the
`gelabber-i18n` crate (`i18n/`); tests and the parity tool start in German.

Parity with the web client, against a seeded local stack (in `web/`:
`node scripts/parity/seed.mjs`, then `node scripts/parity/shots.mjs <web-dir>`):

```sh
cargo run --manifest-path desktop/Cargo.toml -p gelabber-parity -- render <native-dir>
cargo run --manifest-path desktop/Cargo.toml -p gelabber-parity -- compare <web-dir> <native-dir> <report-dir>
```

A scene with `"locale": "en"` in `web/scripts/parity/scenes.json` is shot in
English. Signed in, the tool sets the scene user's language with
`PUT /api/me/locale` before the page loads and sets `de` again afterwards,
also when the scene fails; signed out, it starts the app in English
(`gelabber_i18n::set`), as `shots.mjs` uses an English browser.

The parity stack's API runs with this environment (each package adds its
keys to this one block):

```sh
# lena is an operator, for the "Betrieb" scenes; registration stays open.
API_OPERATOR_EMAILS=lena@example.test
# Sign-in with Google is on, so the auth pages show its button; Google is
# never contacted (say.mjs oidc-* writes the results into the database).
OIDC_GOOGLE_CLIENT_ID=parity.apps.googleusercontent.com
OIDC_GOOGLE_CLIENT_SECRET=parity
APP_PUBLIC_URL=http://127.0.0.1:5180
# The directory is on, for the "Entdecken" scenes; seed.mjs stops without it.
API_DIRECTORY=true
```

The parity stack's web dev server (Vite, in `web/`) runs with
`GELABBER_DEV_PUBLIC_PAGES=scripts/parity/public-pages.json`. It publishes
all three legal pages, so every scene in the auth frame shows the link row
under the card, in both clients; the native app reads the same
`/public-pages.json` from the instance.

Packages, built by `desktop-native.yml` after merge and for releases:

```sh
# Linux, with GELABBER_LIBWEBRTC_DIR set (see "Building (Linux)"): builds the
# release binary, checks both files, writes gelabber-native-linux-x64.tar.gz
desktop/packaging/native/tarball.sh <dir>/libgelabber_media.so [<out-dir>]
# The notices it ships (after a change to desktop/Cargo.lock):
python3 desktop/packaging/third-party-notices.py
```

- Arch: `gelabber-desktop` (`packaging/arch/native/PKGBUILD`), the Tauri
  package's name, so `pacman -Syu` upgrades a Tauri install into it;
  `replaces=gelabber-desktop-native` (the beta package before 0.9).
  `/usr/bin/gelabber` and `/usr/bin/gelabber-desktop` (the Tauri package's
  command), files in `/opt/gelabber`. No `webkit2gtk-4.1`, `libsoup3` or
  `gtk3`.
- Windows: `gelabber-native-windows-x64-setup.exe` from
  `packaging/native/windows/installer.nsi` (`makensis /DVERSION=…
  /DFILEVERSION=… /DSOURCE=<dir> /DOUTFILE=… installer.nsi`, the staged
  files as in the job `core-windows`). It installs into the Tauri app's
  folder (`%LOCALAPPDATA%\Gelabber`) with the same uninstall entry,
  shortcuts and AppUserModelId, ends and replaces `gelabber-desktop.exe`,
  and accepts the Tauri updater's `/P /UPDATE /R /ARGS` as well as `/S`.
- Updates: see "Updates".

## Why a shared library with a C ABI

libwebrtc is built with Chromium's clang, sysroot and libc++ (`std::__Cr`).
The app's process also loads system libraries built against the system's
libstdc++ (GPU drivers, GStreamer plugins). The core links Chromium's libc++
statically, hides every symbol except `gm_*`
(version script + `--exclude-libs,ALL`) and exchanges only C types and JSON.
So neither C++ runtime leaks into the other, and the Rust side needs no C++
toolchain. On Windows the same holds with the MSVC STL and a DLL.

## Building (Linux)

The libwebrtc build needs network access to `*.googlesource.com`, ~30 GB
disk and takes hours on 4 cores; CI caches the result (`.github/workflows/desktop-native.yml`)
and keeps each package as an asset of the `libwebrtc-packages` release, named by the cache
key, so an evicted cache costs a download and not a build. A job of its own
(`.github/workflows/libwebrtc-store.yml`) stores it after a push or release, so the
build, which runs fetched code, never holds a write token.

```sh
desktop/native/scripts/build-libwebrtc-linux.sh /mnt/webrtc /mnt/libwebrtc-package
export GELABBER_LIBWEBRTC_DIR=/mnt/libwebrtc-package
cargo test --manifest-path desktop/Cargo.toml -- --nocapture
```

The package carries its own clang, lld, sysroot (Debian bullseye, glibc 2.31)
and libc++ headers, so the core builds the same on Ubuntu and Arch and runs on
any glibc ≥ 2.31 system. The release binary is built with the same clang and
sysroot (`packaging/native/sysroot-cc.sh`), and `tarball.sh` refuses a package
that needs a newer glibc. PipeWire is loaded at runtime (`dlopen`), X11 is off.

`GELABBER_MEDIA_LIB_DIR` points the Rust crate at an already built
`libgelabber_media.so` instead of building it.

## Building (Windows)

CI builds, installs and tests the Windows app in the job `core-windows` of
`.github/workflows/desktop-native.yml`, and runs the app's platform tests
beside it in `app-tests-windows`; what follows is `core-windows` by hand.
Needed: Visual Studio 2022 with the C++ workload and a Windows SDK, and on
`PATH` `clang-cl` (LLVM), CMake, Ninja, Python, Node and the Rust toolchain
of `rust-toolchain.toml`. CI's Visual Studio 2026 builds with the toolset of
2022 (v143), which `desktop/native/scripts/msvc-v143.ps1` makes its default.

```powershell
git config --global core.longpaths true
pwsh desktop\native\scripts\build-libwebrtc-windows.ps1 -Work C:\webrtc -Package C:\libwebrtc-package
$env:GELABBER_LIBWEBRTC_DIR = 'C:\libwebrtc-package'
# MSVC's tools stop at 260 characters; the CMake and Meson trees are deep.
$env:CARGO_TARGET_DIR = 'C:\t'
# The C runtime linked statically, as in the release (desktop/native/windows-build.env):
# without it the app needs the Visual C++ redistributable.
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --release --locked --manifest-path desktop\Cargo.toml -p gelabber-media-core
cargo build --release --locked --manifest-path desktop\Cargo.toml -p gelabber
```

The libwebrtc build takes hours, like the Linux one. The core is compiled
with `clang-cl`, which built the package, and linked with Visual Studio's
libraries; `GELABBER_MEDIA_COMPILER` names another compiler (`cl`, or a
path). The result is `gelabber_media.dll` with its import library, and the
app's build script (`gelabber/build.rs`) copies the DLL next to
`gelabber.exe` in `C:\t\release`: Windows has no rpath, the DLL must stay
next to the executable. `GELABBER_MEDIA_LIB_DIR` points at a prebuilt core
here too.

The installer, from what was just built, with NSIS (`makensis`): stage
`gelabber.exe`, `gelabber_media.dll`, `packaging\icons\icon.ico` and
`icon.png`, `packaging\native\THIRD-PARTY-NOTICES.txt` and
`packaging\native\README-windows.txt` (as `README.txt`) in one folder, then

```powershell
makensis /DVERSION=<version> /DFILEVERSION=<x.y.z.0> /DSOURCE=<folder> /DOUTFILE=gelabber-native-windows-x64-setup.exe desktop\packaging\native\windows\installer.nsi
```

In `desktop\packaging\native\windows`, `stage-installer.ps1` does the first
and `build-installer.ps1` the second, as CI does, with `CARGO_TARGET_DIR`,
`RUNNER_TEMP` (the staging folder's parent), `GITHUB_ENV` (a file that gets
the staging folder's path) and `DESKTOP_VERSION`
(`desktop/packaging/native/version.sh`) set; `checksum-installer.ps1` also
wants `GITHUB_STEP_SUMMARY` (a file for its table). Run both in one PowerShell, or
set `GELABBER_INSTALLER_STAGE` to the folder. `checksum-installer.ps1` writes
the `.sha256`. The other scripts there are CI's checks of what was built:
`check-binaries.ps1` (dumpbin, name and version), and `install-test.ps1`,
which installs into the account it runs in.

`<version>` is the one of `desktop/Cargo.toml`. CI builds a release only
when its tag is that version (`v<version>`). The smoke test starts
`gelabber.exe` with `GELABBER_SMOKE=10` and an empty `GELABBER_CONFIG_DIR`;
exit status 0 means it painted its setup screen.

The core's tests call a mediasoup worker that is built with Meson, against
the same static C runtime:

```powershell
# mediasoup-sys does not find its own copy of invoke when the cargo registry
# and the target directory are on different drives.
python -m pip install invoke==3.0.3
$env:PYTHON = 'python'
$env:MESON_ARGS = '--vsenv -Db_vscrt=mt'
cargo test --release --locked --manifest-path desktop\Cargo.toml -p gelabber-media-core -- --nocapture --test-threads=1
```

libwebrtc sends from the machine's own address. Where that address does not
reach `127.0.0.1`, as reported of Windows, `GELABBER_TEST_LISTEN_IP=<address>`
puts the tests' mediasoup on it; the CI job tries which one works.

## Tests

| What | How | Where |
|---|---|---|
| Core: loopback call, video sinks; with their switches screen capture and voice | `cargo test --manifest-path desktop/Cargo.toml`; `GELABBER_TEST_SCREEN=1`, `GELABBER_TEST_AUDIO=1` inside `native/scripts/fake-desktop-session.sh`; on Windows `GELABBER_TEST_SCREEN_MONITOR=1` | CI, Linux and Windows (voice: Linux) |
| App: starts, paints its setup screen and ends (`GELABBER_SMOKE`) | `packaging/native/smoke.sh <gelabber>`; on Windows the job starts `gelabber.exe` itself | CI, Linux (lavapipe under Xvfb, also the installed Arch package) and Windows |
| Packages: names, files and arguments against the app and the Tauri app's installs | `python3 -m unittest discover -s desktop/packaging/tests`, with the pinned PyYAML as [AGENTS.md](../AGENTS.md#checks) installs it (`PYTHONPATH`) | CI |
| Install, update and removal: Windows (the setup, then again as the updater runs it, then the uninstaller), Arch (`pacman -S`, a newer pkgrel with `-Syu`, `-Rns`, `install.sh`), Flatpak (from its `.flatpakref` with the repository's key, the app started, a newer build, uninstall) | job `core-windows` (after merge), `packaging/arch/repo.sh test`, `packaging/flatpak/repo.sh test` | CI |
| Against a seeded stack (API, media server, Vite and `web/scripts/parity/seed.mjs`): the client's sign-in, workspace, messages, typing, presence, kick, attachments, reconnect and account switch (`client/tests/live.rs`); signed in after a restart (`ui`, `platform::session`); the drawn app in a call: "Beitreten" to the call bar and "Verlassen", a person's volume and local mute as their voice's consumer plays it, and "Live gehen" without a screen picker (`ui`, `screens::voice::tests::live`, with the feature `media`); a native call with Chromium people from `web/scripts/parity/call.mjs` without devices (`GELABBER_FAKE_MEDIA=1`: dummy audio, test pattern camera and Live; speaking from the received bitrate), with mute, camera, reconnect, Live and watching (`call/tests/live.rs`) | `GELABBER_TEST_SERVER=http://127.0.0.1:5180 desktop/live-tests.sh`; with the stack started and seeded too: `desktop/live-stack.sh <logs> [<tag> <web>]` | On version pushes, `desktop/live-stack.sh <logs> --client-only` runs the client tests and fixture checks with this tree's API and Vite. Nightly, on release and hotfix pull requests and on full manual runs, `desktop-live` runs the entire suite against a server of this tree and against the previous minor's newest release (the release `.github/workflows/scripts/previous_release.sh` names: its published API and media images, and its web client, seed and `call.mjs` with its Playwright's Chromium; the desktop tests and the fixture file the seed writes are this tree's), as the app supports both |
| The client's models against the API's answers, recorded into `client/tests/fixtures/` from a freshly seeded parity stack whose API runs with the parity environment only (a GIF key, mail, TURN or other operators change the answers). `models.rs` fails on a fixture that differs from its hash in `recorded.json`, a guard against stray edits, not a lock. Ids and times are stable placeholders (times keep their order and carry microseconds, as the server's do), so recording again changes little more than what changed: invite codes, the CSRF token, the media ticket, the presigned link and the order of a reaction's users still change every time; `recorded.json` names the recorder's tree and the commit the API was built from (`GELABBER_API_BUILD=<commit>` when recording; the recorder checks it is a commit). `--check` compares keys and value types, not values: it fails when the API no longer sends a key or type a fixture holds, and warns when it sends a new one. Gateway frames are compared per kind: `op` and `t`, an `e` on a channel or on the server, a `p` snapshot or update; the elements of other lists are pooled, so a key that only some of them carry (a message's reply) is checked only as a whole. Shapes every recording leaves empty are never compared (message attachments, `ice_servers`, `customThemes`) | `cargo test -p gelabber-client --test models`; record with `node desktop/client/tests/record-fixtures.mjs http://127.0.0.1:5180`, compare with `--check` | CI on pull requests; `--check` in the quick and full runs of `e2e-extended.yml` |
| Third-party notices | `python3 -m unittest discover -s desktop/packaging/tests` (with the pinned PyYAML, as above), `packaging/third-party-notices.py --check` | CI |

Before a push, the pre-push hook (`.githooks/pre-push`) runs `checks.sh lint`; `test` and `build` are left to CI (`ciOnly` in `.agents/toolkit.json`) and can be run by hand. On Linux and Windows these run the full set: rustfmt, clippy, every test (the core's and the call crate's engine tests in nextest profile `ci-media`), the doc tests and `cargo build -p gelabber`. macOS has no media core, so there it runs rustfmt, clippy on every crate against an empty `GELABBER_MEDIA_LIB_DIR` (`desktop/target/no-core`), and the tests and doc tests of every crate except `gelabber-media-core`, `gelabber` and `gelabber-parity`, which link the core. It does not build the app. Each step names what it left out in one line; CI runs it.

On macOS, `checks.sh lint` also runs clippy with `-D warnings` for `x86_64-pc-windows-gnu` and `x86_64-unknown-linux-gnu`, on the crates CI lints on Windows without the core (`gelabber`, `gelabber-ui`, `gelabber-call`, `gelabber-client`, `gelabber-i18n`). Code behind `#[cfg(windows)]` or `#[cfg(target_os = "linux")]` is linted only for its own target, so its dead code otherwise shows first in CI. `windows-gnu` and CI's `windows-msvc` share `cfg(windows)`. The runs go through `cargo-zigbuild`, because plain `cargo clippy --target` stops in `aws-lc-sys`'s build script without the target's C headers. Install the tools once; without them the lint fails with the command for what is missing:

```sh
brew install zig
cargo install --locked cargo-zigbuild
rustup target add x86_64-pc-windows-gnu x86_64-unknown-linux-gnu   # from the repository root, for its toolchain
```

A UI test whose harness draws (`render`, snapshots) takes its device from the test kit: `.renderer(testkit::gpu_renderer())`, or `testkit::gpu()`. Kittest's default renderer makes a device of its own, and two threads making one at once crash NVIDIA's Vulkan driver under plain `cargo test` (GEL-426).

## Third-party notices

Every package ships `packaging/native/THIRD-PARTY-NOTICES.txt`. It is
generated; `packaging/third-party-notices.py` writes it (Linux x86-64 only,
with the toolchain of `rust-toolchain.toml`). Run without arguments it lists
the Rust crates afresh from `desktop/Cargo.lock`, adds the fonts and data the
interface embeds, and keeps the two parts on the native core. Run it after
every change to `desktop/Cargo.lock` and commit the file: the CI job
"Third-party notices" fails when the committed file is not what the script
would write (`--check`), and the uploads to a release wait for that job.
When a pin of the native core or the build configuration the file describes
has changed, the script stops and says what it needs (`--webrtc-src`,
`--core-build`; its header has the details).

## Running the app

See "Native app" for the server choice and the first start, and
docs/native/platform.md for what the app does around its window: the
files in the config directory, notifications, tray and close-to-tray, one
instance per user, `gelabber://` links, global push-to-talk and the update
check.

`gelabber://<host>/<path>` links (GEL-312) open in the app. The Arch package
and the Windows setup register the scheme; the tarball's `install.sh` does
it for the user who runs it (`packaging/native/README.txt`). By hand: `gelabber gelabber://<host>/invite/<code>`
opens the invite in the running app, or starts it.

## Updates

The Windows app updates itself (`ui/src/platform/update.rs`,
docs/native/platform.md). About 15 s after the start and then every 6 hours
(unless switched off in Settings › App & help; `update.json` next to
`desktop.json`) it reads
`https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases/latest/download/latest-native.json`.
`release-asset-windows` in `desktop-release.yml` attaches it to every
release. "Latest" is the release GitHub marks as latest. `image_set.py`
creates every release with `--latest=false`, and the job `mark-latest` in
`desktop-release.yml` gives it the mark once the Linux and Windows apps are
attached, so neither the apps nor the web's download links see a release
without them. Pre-releases never get the mark, and neither does a release
older than the one that has it (a hotfix of an older line, a repeated
build), so the apps of the newer line keep theirs (they never go back:
only a higher version is offered). It also installs during a call: the
restarted app joins the call again (see "Call intent" in
docs/native/platform.md).
`GELABBER_UPDATE_ENDPOINT` points the check at another manifest (HTTPS
only), e.g. one of a test release; its installer needs the same signature.

The signature is the Tauri updater's (minisign), separate from Authenticode.
The app checks it against the public key it was built with and accepts it
only when its trusted comment names the version the manifest announces
(`requireSignedVersion` of the Tauri apps), so an old, validly signed
installer cannot be passed off as a new version.

Linux has no in-app updater: pacman updates the package from the
`[gelabber]` repository, the software centre the Flatpak, and the tarball is
replaced by hand. Nothing in the app
writes to its own files.

### The updater key

- Public key: `packaging/updater.pub`, one line as `tauri signer generate`
  writes it, compiled into the app (`ui/src/platform/update.rs`; CI test
  builds take `GELABBER_UPDATER_PUBKEY`). The installed Tauri apps carry the
  same key. Without it a release stops in `release.yml` and in
  `desktop-native.yml` (called by `desktop-release.yml`).
- Private key and its password: the repository secret
  `TAURI_SIGNING_PRIVATE_KEY` (the content of the key file) is required.
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` is optional: the Tauri CLI (v2.12+)
  treats a missing or empty password as a passwordless key, so keys
  generated without a password work without the secret. Only the step
  "Sign the native update" of a release run from the release's tag sees
  these secrets; a run on any other ref stops before signing, so there is
  one signed installer per version. Putting these secrets into an
  environment with required reviewers instead would gate that step on an
  approval as well (not set up). Keep an offline copy: a lost key means no
  installed app can be updated any more, every user has to install the next
  version by hand.
- Making it, once (any machine with Node):

  ```sh
  npx --yes @tauri-apps/cli@2.12.3 signer generate -w ~/.tauri/gelabber-updater.key
  cp ~/.tauri/gelabber-updater.key.pub desktop/packaging/updater.pub   # commit this
  gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/gelabber-updater.key
  # Only if the key has a password:
  gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD
  ```

- Every other CI run (pushes) makes a key of its own, builds the app with
  it, signs the installer with it and checks that signature with the app's
  own test (`the_installer_built_here` in `gelabber/src/main.rs`). Those
  test installers therefore never update to a release, and a release is
  never signed with a test key.
- Rotation: the app knows one key. Release N+1 is still signed with the old
  key but carries the new `updater.pub`; switch the secrets after N+1 is out.
  Apps older than N+1 then reach N+1 and from there the releases signed with
  the new key. A key that leaked: rotate the same way at once, and tell
  users of versions before N+1 to install by hand.
- Signing uses `@tauri-apps/cli` 2.12.3 (`signer sign --app-version`), the
  format the 0.8 Tauri apps check.

### Authenticode

Windows checks this signature, not the app's updater. Releases do not have it
yet: SignPath Foundation is to sign them (GEL-208), and until then the install
texts (`packaging/native/README-windows.txt`) keep their note on the warning.

CI runs that package after a push or by hand sign with a certificate they
make themselves (`authenticode.ps1`), trusted on that runner only. Their artifacts are for
tests: elsewhere Windows does not accept the signature. A release and its
candidate never get one of these. The steps:

1. `stage-installer.ps1` puts the files to pack in one folder, with the
   uninstaller, which makensis hands out for it (`UNINSTFINALIZE` in
   `installer.nsi`).
2. `gelabber.exe` and `uninstall.exe` are signed there, `build-installer.ps1`
   packs them, and the setup is signed. `gelabber_media.dll` stays unsigned.
3. The `.sha256` and the updater's signature are made over the signed setup.

`install-test.ps1` then checks the signatures of the setup, the installed app
and the installed uninstaller (`authenticode.ps1 verify`).

## Design rules

- Signaling is Gelabber's own: `desktop/call` in the app,
  `web/src/voice/mediasoupConnection.ts` in the browser. The core only turns
  `transport`/`connect`/`produce`/`consumer` data into native media
  (`TransportEvent::Connect`/`Produce` are answered by the caller after the
  server replied).
- Video codecs: the client names the codec of every producer
  (`chooseVideoCodec` in `web/src/voice/videoCodec.ts`, `choose_video_codec`
  in `call/src/logic.rs`) among those every
  receiver in the room decodes, which the media server announces. It takes
  AV1 where the device encodes it in hardware, then H264 where the device
  encodes that in hardware, else VP8 in three layers; AV1 on the CPU never
  comes before VP8 (issue #318). VP9 in three spatial layers (`L3T3_KEY`;
  where the browser is Chromium or the app reports `vp9-svc`) is for a room
  that has no VP8 or H264: libwebrtc caps each VP9 spatial layer at about
  1.6 x pixels + 50 kbit/s, far below what VP8 layers may use. The core
  produces what it is asked for, and a caller that names no codec gets H264
  before VP8. `gm_video_codecs` reports which codecs the system has and
  whether they run on the GPU (VP9 is libvpx in software on Linux and
  Windows alike). mediasoup forwards AV1 (like
  VP9) as one stream or SVC, never in simulcast layers, so AV1 goes out as
  one stream and the server refuses AV1 or VP9 producers with more than one
  encoding. Every receiver then decodes the whole picture, so a device that
  does not decode AV1 at 4K smoothly (`av1-hardware-decode`; in a browser
  `decodingInfo`'s `smooth` at 3840x2160) leaves AV1 out of the codecs it
  tells the server it receives: one such receiver keeps the room on H264 or
  VP8 with layers.
  - Neither libwebrtc build carries H264 (`rtc_use_h264=false`, no OpenH264
    or FFmpeg) and the core is compiled without `WEBRTC_USE_H264`: H264 is
    the system's alone, so the packages ship no H264 codec. A system
    without one has no H264 in its RTP capabilities, and the room falls
    back to VP8 through the negotiation above.
  - AV1 is libaom's (encoding) and dav1d's (decoding) inside libwebrtc,
    on the CPU, on every system. Where the system has an AV1 codec on the
    GPU, it runs in front of them (`HardwareFirstEncoder`,
    `HardwareFirstDecoder` in `native/src/codec_fallback.h`), which hand a
    codec that does not start or fails while it runs over to libaom or
    dav1d for good. A GStreamer decoder that fails after it has put out
    frames first starts afresh once (`native/src/decoder_restart.h`). A key
    frame without a sequence header gets the last one in front
    (`native/src/av1_obu.h`).
  - Linux encode: through the system's GStreamer. H264: a hardware element
    (`nvh264enc`, `vah264enc`, `vah264lpenc`, `vaapih264enc`; with
    `h264parse` from gst-plugins-bad) else a software one (`openh264enc`,
    `x264enc`), each simulcast layer on its own encoder behind
    `SimulcastEncoderAdapter`, which hands a failing hardware encoder over
    to the software element. `GELABBER_H264_ENCODER=<element>|none`
    overrides the choice; an element named this way that encodes on the CPU
    (`x264enc`) does not count as hardware. AV1: a hardware element only
    (`nvav1enc` from GStreamer 1.24, `vaav1enc`, `vaav1lpenc`; with
    `av1parse` from gst-plugins-bad), `GELABBER_AV1_ENCODER=<element>|none`
    (`av1enc` in CI). VP8/VP9 are libvpx's.
  - "Video nur in Software kodieren" (Settings › Sound & video › Troubleshooting)
    calls `gm_set_software_video_encoding`. Encoders created after it skip
    the hardware, also one named in a variable above: H264 runs on the
    software element or Microsoft's software encoder, AV1 on libaom. Without
    a software H264 encoder (`softwareEncoder` in `gm_video_codecs`) the app
    starts no H264 video then, and one that already runs stays on the
    hardware. Other running videos follow as soon as another video starts or
    ends, as libwebrtc then creates their encoders anew. The decoders stay as
    they are.
  - Linux decode: through GStreamer. H264: a hardware decoder
    (`nvh264dec`, `vah264dec`, `vaapih264dec`) behind libwebrtc's software
    fallback to a software element (`avdec_h264`, `openh264dec`), else the
    software element alone; `GELABBER_H264_DECODER=<element>|none`
    overrides it (`avdec_h264` in CI). AV1: a hardware decoder (`nvav1dec`,
    `vaav1dec`, `vaapiav1dec`) in front of dav1d,
    `GELABBER_AV1_DECODER=<element>|none` (`av1dec` in CI). VP8/VP9 are
    libvpx's.
  - On Arch (Omarchy) these elements are optional packages: `gst-plugins-bad`
    (h264parse, av1parse, NVIDIA's nvcodec), `gst-plugin-va` (Intel and
    AMD) and `gst-libav` (H264 decoding on the CPU). Without them calls use
    VP8, and AV1 runs on the CPU when the room sends it.
  - Windows: H264 and AV1 through Media Foundation
    (`native/src/mf_video.cc`), which ships with Windows and the GPU
    drivers. H264: the GPU's encoder MFT (NVENC, AMF, Quick Sync) where
    there is one, else Microsoft's software encoder, and Microsoft's
    decoder, on the GPU through DXVA where it gets a Direct3D 11 device. An
    encoder MFT covers one picture, so the core runs one per simulcast
    layer itself. A hardware MFT that fails is replaced by the next one.
    AV1: the GPU's encoder MFT and Microsoft's AV1 decoder (AV1 Video
    Extension) where it decodes through DXVA, in front of libaom and dav1d.
    VP8 and VP9 are in software.
- Simulcast: libvpx encodes a producer's layers in one encoder, and only
  when every layer has exactly the top layer's aspect. A layer is the
  picture divided by its `scaleResolutionDownBy`, so a 1366x768 screen
  in the web client's ladder of 4, 2 and 1 would be 342x192 for the layer
  at 4 (the quarter) below 1366x768: refused, and nothing is sent. Local
  video sources therefore crop to multiples of 4
  (1364x768), and the software encoders tell libwebrtc that their alignment
  holds for every layer, which makes it ask the source for what other
  factors need. libwebrtc's own answer, `SimulcastEncoderAdapter` with an
  encoder per layer, is not in the Windows package.
- Screen capture (Linux): xdg-desktop-portal ScreenCast picks the source,
  PipeWire delivers frames (libwebrtc's `BaseCapturerPipeWire`). The portal's
  GLib callbacks run on the capture thread, so no host main loop is needed.
  `native/scripts/fake-desktop-session.sh` runs a command in a throwaway
  session with the real portal frontend and a test backend whose "monitor"
  is a shared-memory PipeWire stream (`fake_screen.c`); CI uses it. The
  compositor side (xdg-desktop-portal-hyprland, DMA-BUF frames) needs a real
  desktop.
- Screen capture (Windows): the system's `GraphicsCapturePicker` picks the
  screen or window, Windows.Graphics.Capture delivers it
  (`native/src/screen_source_win.cc`, C++/WinRT from the Windows SDK; not
  libwebrtc's DesktopCapturer, which lists sources for the caller to choose
  from). The page cannot name a screen or a window, and nothing is captured
  before the user picked one. The picker needs an owner window: the core
  takes the app's own visible top-level window (the foreground one if it is
  the app's), so no window handle crosses the C ABI or comes from the page;
  without one the source fails. One thread per source, a single-threaded
  apartment that pumps its messages while it waits, shows the picker and
  then polls a free-threaded frame pool at the requested rate: a Direct3D 11
  copy to a staging texture, BGRA to I420 with libyuv, the newest frame
  again when the picture did not change (Windows sends frames only on a
  change). Closing the picker is `cancelled`, a captured window that closes
  or a monitor that goes away is `ended`. Windows draws its yellow capture
  border (`IsBorderRequired` is left alone); `cursor` maps to
  `IsCursorCaptureEnabled` from Windows 10 2004 on. Needs Windows 10 1903
  (`GraphicsCaptureSession::IsSupported`). `GELABBER_TEST_SCREEN_MONITOR=1`
  in the process's environment captures the primary monitor without the
  picker (`IGraphicsCaptureItemInterop::CreateForMonitor`), for CI, where
  nobody could pick; a page cannot set it. The picker itself (owner
  window, cancel, a window closed while shared) is only tested by hand.
  It gives a title and no window handle, so the core compares the title
  with the visible windows and names the program in the source's state
  (`app`) only when all windows of that title belong to one
  (`native/src/window_program.h`); the other titles stay in the core.
- Camera: libwebrtc's video capture module (V4L2 on Linux, DirectShow on
  Windows) at the closest format to the requested profile. CI runners have
  no camera, so only the "no camera" path is tested there.
- Video display: the core hands decoded I420 frames to a sink per consumer
  or source (`gm_consumer_set_video_sink`, `gm_source_set_video_sink`), and
  the app draws them with a wgpu shader in its tiles
  (`ui/src/screens/voice/video.rs`). Before frames cross into Rust the core
  scales them down to the largest view (libyuv; never up, so a 4K screen
  costs a small tile little) and drops those above the views' rate limit.
  Remote video and a self view at any size are BT.601, because that is what
  the core converts a captured screen with and what Chromium takes received
  video as when the stream does not say. A stream that does carry its
  colour description (H.264 with VUI, VP9, AV1) is not looked at yet.
- Self view: a view of a local source shows the picture as it goes to the
  encoders, not the capture. While an encoder has the source step down (a
  weak uplink, the first seconds of a producer) the view shows that smaller
  picture or lower rate, unlike a browser's local `<video>`. A view from
  before that adaptation would need a second output in every source
  (camera, screen, test pattern): they adapt before they hand a frame on.
- Own window: a video in a window of its own, for a second monitor or a
  tiling compositor (`ui/src/screens/voice/window.rs`).
- Floating view: off the call's page the watched Live, or the own one as
  a preview, stays in a corner of the main window
  (`ui/src/screens/voice/floating.rs`). It draws the call's one decoded
  picture of that video, as the stage's tile does, and asks for it at the
  view's size.
- Camera backgrounds (GEL-184): `core/src/background.rs` hands the effects
  of `background/` to the core as three C functions
  (`gm_set_background_filter`), and the camera source runs the chosen one
  before any encoder or view gets a picture (`native/src/background_filter.h`,
  on a thread of its own, the newest picture only). The model is 256x256 and
  runs on the CPU, on a small runtime of our own (`background/src/network.rs`).
  Nothing is sent before the effect's first finished picture; an effect that
  fails or takes more than 40 ms per picture over five seconds ends the
  pictures (`"background"` of `gm_source_state`), and the app turns the
  camera off and offers it without an effect. The test pattern has none.
- Voice: libwebrtc's audio device module (Linux: PulseAudio API, served by
  pipewire-pulse) with its APM for echo cancellation, noise suppression and
  AGC. The web client's modes carry over: `enhanced` runs RNNoise (same
  source commit and model as `web/public/audio`) after the APM, `browser`
  uses the APM's noise suppression/AGC, `original` captures stereo without
  either. `strong` ("Enhanced voice: Strong", GEL-28) runs DeepFilterNet3
  in place of RNNoise's output: libDF with tract in Rust
  (`core/src/strong_filter.rs`, the full model of the commit
  `docs/v0.13-deepfilternet-measurement.md` measured, embedded into the
  binary, thresholds -15/35/35 dB, no attenuation limit, no post filter),
  handed to the core as four C functions (`gm_set_strong_filter`) and held
  by `native/src/strong_filter.h`. It runs on the APM's mono block (the APM
  always runs mono) and adds 10 ms. RNNoise keeps running beside it: its
  speech probability, one block earlier to match the delay, still drives
  the gate, and its output is sent while the model is built (about half a
  second, on a thread of its own when the mode is chosen) and after
  DeepFilterNet3 could not be built, failed on a block or took more than
  half the real time over a second; choosing the mode again tries again.
  `gm_audio_levels` reports which filter ran (`filter`, `strongFilter`), and
  the diagnostics say so. Input gain, the input sensitivity gate (`native/src/input_gate.h`,
  the same steps and numbers as the web worklet's `InputGate`: automatic
  from the noise floor and RNNoise's speech probability, or a threshold;
  off, without delay, for `original` and push-to-talk; 20 ms look-ahead
  while on) and meters (0..100, the web formula) run in the same
  post-processor; per-consumer playback volume replaces the web's audio
  elements. Above 100 % no receive stream is scaled above 1 (libwebrtc
  saturates each one on its own, which clips a loud speaker): the largest
  volume becomes a master gain on the playout after the mix, every stream
  plays at its volume over it, and a look-ahead limiter
  (`native/src/playout_limiter.h`, 1.5 ms, ceiling -0.3 dBFS) keeps the sum
  below full scale. The output is 1.5 ms behind the mix at every volume; at
  100 % and below the samples pass unchanged. The echo canceller's
  reference is the mix before the master gain, which it sees as a louder
  echo path. The APM runs with `WebRTC-MutedStateKillSwitch`: otherwise
  closing one audio producer marks the shared APM's output unused and stops
  RNNoise, gain and meters for the remaining microphone stream. The
  microphone test (`gm_audio_monitor`) keeps the device module recording
  without a call through a pass-through module that only holds back the
  voice pipeline's stop while the test runs. Choosing another microphone or
  output (`gm_audio_configure`) restarts the side that a stream or the test
  wants running, also after a restart that failed before; a device that
  cannot be selected or started gives the previous one back, running, or
  the system default once that one is unplugged
  (`native/src/audio_device_switch.h`). CI switches devices on
  pipewire-pulse only, not on Windows. The test
  session also provides null-sink "speakers" and a
  noise-playing "microphone" for `core/tests/voice.rs`. The noise lasts
  ten minutes from the session's start; the test says so when it is started
  too late in it, so build it before the session
  (`cargo test --no-run`).
- The app's own sounds in a call (GEL-494): the call sounds, the message
  sound and the microphone test's clips play in the call's output
  (`gm_sound_play`), each as one more source of libwebrtc's audio mixer
  (`native/src/output_sound.h`). The mix is the echo canceller's reference,
  so others do not hear them back; `core/tests/voice.rs` measures it with a
  microphone that hears only the speakers. The output runs while somebody
  is received, and until a sound that plays then is over. Where it does not
  run (alone in the channel, after leaving, without a call) or stops, the
  system's player has the sound or the rest of it (`paplay`, `pw-play` or
  `aplay`; `waveOut` on Windows; `call/src/sounds.rs`). Voice messages and
  audio files always take that way: they are too long to hand over at once.
- "Räumlicher Klang" (GEL-194): each voice plays from its person's place on
  the stage, between 0.6 to the left and to the right
  (`gm_consumer_set_pan`). `native/src/voice_mixer.h` wraps libwebrtc's
  mixer and gives each received stream a gain per side before the mix, so
  the echo canceller's reference has the voices as the speakers play them;
  while the switch is on it compares both channels. The nearer side keeps
  the voice's level, the other goes down by up to 9.8 dB, over 200 ms
  (`native/src/voice_pan.h`, the web's `panGains`). A Live's sound and the
  app's own sounds have no place. With the switch off, or an output with
  one channel, the mixer passes every voice on unchanged.
  `core/tests/voice.rs` measures both sides of the speakers.
- "Live-Ton absenken, wenn jemand spricht" (GEL-215): while a voice this
  person hears is speaking, the Lives go down by 6, 12 or 18 dB, 95 % of the
  way in 50 ms, and come back in 600 ms (`duck_step` in `call/src/logic.rs`,
  the web's `duckStep`). The call looks every 250 ms who speaks. The fade
  goes through `gm_consumer_set_fade` (`native/src/voice_fade.h`, in the
  mixer before the mix) and not through the volume: a volume above 100 %
  plays through a gain that all streams share, and each step would be heard
  in the voices.
- "Andere Programme leiser stellen, wenn jemand spricht" (GEL-263, Windows
  and Linux): while such a voice speaks, other programs' streams go down by
  6, 12 or 18 dB in steps of 3 dB every 10 ms. Half a second after it they
  come back by 1 dB every 50 ms; when the call ends they are back at once.
  `call/src/program_volumes.rs` decides, on one thread for the whole app;
  the core only lists the streams and sets their volumes (`gm_programs_*`:
  audio sessions on Windows, PipeWire nodes on Linux, `native/src/app_audio_*`).
  Before the first change the originals go into `program-volumes.json`,
  which is deleted once they are back; a start that finds the file restores
  them first. Windows and WirePlumber keep a closed program's last volume, so
  one that closed while it was down stays in the file until it plays again. A
  volume that is not one of the app's own steps was set by someone else and
  stays. The program whose sound the own Live sends is left alone, and all
  of them when the Live sends every program's sound.
- "Echo-Unterdrückung für den ganzen Systemton" (GEL-263, Windows): the echo
  canceller's reference is then what the call's output device plays, read
  with WASAPI loopback (`native/src/sound_capture_win.cc`), instead of the
  app's own mix. `EchoReferenceProcessing` (`native/src/echo_reference.h`)
  sits in front of the APM and swaps the two; `system_echo.h` decides which
  one runs, and which endpoint is read: libwebrtc picks the default device's
  endpoint when the playout opens and stays on it, so the loopback reads that
  one until the playout closes, and follows the system's default otherwise.
  Without the system's sound the app's own mix stays the reference
  and `gm_audio_levels` says `"echoReference": "unavailable"`, which the
  settings show. `gm_echo_measure` runs generated signals through this
  processing, and `core/tests/voice.rs` holds the result: what it measures is
  an echo of one short made-up room, not a real one.
- "System-Tonverarbeitung umgehen" (GEL-263, Windows): the microphone runs
  through an own WASAPI stream with `AUDCLNT_STREAMOPTIONS_RAW` in place of
  libwebrtc's recording (`MonitoringAudioDevice::SetRaw` in
  `native/src/audio_pipeline.h`). `gm_audio_devices` lists the inputs that
  can (`rawInputs`). When such a stream does not open, the microphone opens
  as without the switch, and the settings say so.
- Voice messages and audio files (GEL-309, `call/src/voice_message.rs`): a
  recording is the microphone test with a sink
  (`gm_audio_monitor`), so it has the devices and the voice processing of
  calls. The core only hands out the sound and wraps libwebrtc's Opus
  encoder and decoder; the Ogg file, the waveform, the limits and the
  player are Rust. Opus plays through the core; MP3, AAC, FLAC, WAV and Ogg
  Vorbis are decoded by [symphonia](https://crates.io/crates/symphonia),
  pinned to one version, also in a build without the `media` feature. Such
  a build records nothing, and voice messages are files to download there.
- Microphone routing: libwebrtc's device module hands its capture to every
  audio send stream, which would mix the microphone into source audio. The
  device module's callback is therefore our `CaptureTransport`: it runs the
  APM itself and feeds only the microphone sources; playout (and with it the
  echo canceller's reference) passes straight through to the engine. The APM
  always runs mono: switching its capture channel count mid-stream aborts in
  its post filter (libc++ bounds check). Original mode without echo
  cancellation gets the device's stereo past the APM, with only the gain
  applied. Other audio sources must report empty `AudioOptions`, because the
  voice engine applies a source's options to the shared APM.
- Source audio (Linux): PipeWire, dlopened like libwebrtc does. One passive
  capture stream per playback node of the chosen application ("" = every
  application), mixed to 48 kHz stereo and produced as the `sa` Opus
  stereo track. Streams the application opens later are picked up. Whose a
  playback node is comes from its client object: the registry lists the node
  with `application.name` and `client.id` only, the client's info has
  `application.process.id` and `application.process.binary`. The binary is
  the application's id; its name, the id up to 0.5.2, still selects it.
  Applications that run the same binary (a system Electron, Wine, an
  interpreter) are that binary's one entry, which selects them all. While
  they play under different names of their own, each name is listed as a
  further entry with the name as its id; a name a sound library gives
  (`WEBRTC VoiceEngine`, `PipeWire ALSA [...]`) does not count. The other
  way round, programs on different binaries may call themselves the same
  (each with an Electron of its own, all "Chromium"): their entries are
  shown as `name (binary)`, and the name is an entry as well, which selects
  them all as it did when it was the id. No two entries share a name.
  Gelabber's own process and the ones it started are never captured,
  whatever is selected: the stream would carry the call. A helper in a pid
  namespace of its own is only recognized as a native PipeWire client
  (`pipewire.sec.pid`); pipewire-pulse passes on the pid the client reports.
  The playback stream of a virtual device is no application's either: an
  echo canceller, an equaliser or virtual surround (filter chain), a combined
  or remapped sink and a loopback play on what was played into them, which
  is Gelabber's playout where such a device is its output, and every other
  application a second time. PipeWire builds them all from its loopback,
  filter-chain, echo-cancel and combine-stream modules (pipewire-pulse's
  `module-loopback`, `-echo-cancel`, `-combine-sink`, `-remap-sink` and
  `-virtual-sink` included), which mark both of their streams `node.virtual`
  and give them a `node.link-group`. Neither is in the registry's listing,
  so the watcher binds each playback node and a stream waits for the node's
  own info as well; a node with either property is left out of capture and
  list. That also drops a loopback of a line input or a microphone monitor
  from "every application". What it cannot tell is a program that records
  other programs and plays the result as an ordinary stream of its own:
  that stream is its application's, with whatever it carries.
  A capture stream takes its playback stream or nothing (`node.dont-fallback`,
  and `node.linger` to wait for it): WirePlumber 0.5 otherwise links the
  default source, the microphone, to a capture whose target it has not
  prepared yet. When the application changes to an output with another
  channel layout, its ports and the links from them are replaced and the
  session manager leaves the capture unlinked, so the core replaces a capture
  stream that lost its links.
  A buffer's samples are read from its chunk's offset for the chunk's size
  in whole frames, both kept inside the buffer's mapped memory as pw-cat
  keeps them (`native/src/pipewire_chunk.h`), whatever the chunk says.
  The mix goes at the pace of the sound card. Samples arrive a graph
  quantum at a time at the card's rate, and a mix on the system clock ran a
  stream's buffer dry every few seconds when the card was a little slower
  (every 13 s at 50 ppm and a quantum of 1024), each time with a block that
  was part silence. Each stream keeps 20 ms below its bursts, and the time
  to the next block shifts by up to 0.3 % with what the stream that has
  least to spare is off that cushion (`native/src/app_audio_mix.h`); the
  samples are left alone. With applications on two cards the mix keeps to
  the slower one and cuts the other back when it is too far ahead.
  `gm_source_state` counts both (`underruns`, `overruns`). A test session's
  null sinks run on the system clock, so
  `native/tests/app_audio_mix_test.cc` runs the mix against simulated cards.
  The voice test covers the list and "" while the test process plays a
  consumer out and a player it started plays too, the same with the consumer
  played out through a null sink that a loopback plays on to the speakers, a
  player of its own that is chosen by name and changes outputs, two players
  on one binary under different names, and two on different binaries under
  the same name.
- Source audio (Windows): WASAPI process loopback
  (`ActivateAudioInterfaceAsync` on `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`,
  `native/src/app_audio_win.cc`), mixed by the same code as on Linux
  (`native/src/app_audio_mix.h`) to the same `sa` track. "" (every
  application) is one loopback client that excludes Gelabber's own process
  tree, so the call's playout stays out. An
  application is chosen by its binary (`firefox.exe`, lowercased): one
  client per process tree of that binary, each including its tree, looked
  for again every second so processes that start playing later are picked
  up, and dropped when the process ends. A binary with no process playing
  yet is a live source with no streams, as on Linux. The list comes from
  the audio sessions of the active playback devices
  (`IAudioSessionManager2`), without Gelabber's tree and the system sounds,
  and without a process that started Gelabber (Explorer, a browser that
  opened a link): its tree has the call's playout in it;
  programs on one binary are one entry, named by the session's display name
  or else the binary's file description. Windows has no virtual devices
  that play applications on, so nothing like PipeWire's loopback streams
  has to be left out. Process loopback needs Windows 10 2004; an older
  Windows fails the source with that reason, and the share goes on with
  video only. Building needs a Windows SDK of 10.0.20348 or later (the
  activation parameters), checked at compile time. Threads: one capture
  thread per source in the multithreaded apartment owns and reads the
  clients, the mixer thread paces the blocks; the list is made on a thread
  of its own in the multithreaded apartment. The loopback test checks the
  list's shape, a binary that is not running (live, no streams, blocks
  flowing) and "" (live with one stream, or a clear failure where the
  runner's Windows has no process loopback or no audio device).
