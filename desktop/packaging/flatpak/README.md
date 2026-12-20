# Gelabber as a Flatpak (Ubuntu, Fedora, Steam Deck)

People on Ubuntu, Fedora and the Steam Deck install and update the desktop
app from their software centre (GNOME Software, KDE Discover) as a Flatpak.
It is the release's `gelabber-native-linux-x64.tar.gz`, repackaged as it is:
nothing is compiled, neither the app nor libwebrtc. Gelabber ships it from
its own signed repository on the GitHub Pages site that holds the pacman
repository, under `flatpak/`.

Status: **not published**. Every build after merge and every release builds
and tests it; it goes out only once the repository variable
`FLATPAK_PUBLISH` is `true` (see "Turn publishing on"). Until then a release
has no `.flatpakref` asset and the website does not mention the Flatpak.

## For users (once published)

Open
`https://till-und-scholler-ai-slop.github.io/Gelabber/flatpak/gelabber.flatpakref`
(also attached to every release) in the software centre, or:

```sh
flatpak install --user https://till-und-scholler-ai-slop.github.io/Gelabber/flatpak/gelabber.flatpakref
```

This adds the remote `gelabber` with the repository's key, and Flathub for
the runtime. Updates then come from the software centre or with
`flatpak update`. `flatpak uninstall --delete-data
io.github.till_und_scholler_ai_slop.Gelabber` removes the app and its
settings.

## What is in it

- App id `io.github.till_und_scholler_ai_slop.Gelabber`, branch `stable`.
  **The id is permanent once published**: installs, settings
  (`~/.var/app/<id>`), portal permissions and shortcuts hang on it. The app
  takes the same id in its sandbox (`FLATPAK_APP_ID` in
  `desktop/ui/src/platform/mod.rs`) for its window, tray, notifications and
  portals; outside a Flatpak it stays `gelabber`.
- Runtime `org.freedesktop.Platform`, pinned in the manifest to the newest
  stable branch Flathub serves (26.08). It and the SDK come from Flathub.
  H264 comes from the runtime's extension `codecs-extra`; the Flatpak
  bundles no codec. A freedesktop branch is supported for about two years:
  move `runtime-version` to the newest branch once a year.
- Settings: the Flatpak's own, in `~/.var/app/<id>/config`. Nothing is
  taken over from a tarball or Arch install.
- Permissions: the manifest
  ([`io.github.till_und_scholler_ai_slop.Gelabber.yml`](io.github.till_und_scholler_ai_slop.Gelabber.yml))
  gives the reason for each one. No home or host folder: files go through
  the FileChooser portal. The portals (ScreenCast, GlobalShortcuts,
  FileChooser, OpenURI, Inhibit, Settings, and Background for "Mit dem
  System starten") need no permission.

## How it works

- `repo.sh build <version> <tarball> <out> [base-url]`: builds the Flatpak
  with `flatpak-builder` from the tarball and the metainfo with the
  release's version and date, into the OSTree repository `<out>/repo`
  (commits and summary signed, appstream data for the software centres,
  static deltas). Writes `gelabber.flatpakref` and `gelabber.flatpakrepo`
  with the public key, and `files.sha256`, the list of every file.
- `repo.sh test <out> <tarball>`: serves `<out>` on `127.0.0.1` and installs
  from its `.flatpakref` as a user would, with GPG verification, after a ref
  with another key has failed. It checks the exported desktop entry and
  icon, the permissions and the libraries, starts the app under Xvfb on
  lavapipe from the runtime's `GL.default`
  (`../native/smoke.sh --flatpak`), updates to a newer build, uninstalls and
  checks that nothing is left.
- `repo.sh carry-over <url> <out>`: copies the published `flatpak/` folder,
  every file in its `files.sha256`, and checks each one.
- `.github/workflows/desktop-flatpak.yml`: builds and signs once, runs the
  test on a copy, checks that the uploaded artifact `flatpak-repo` is what
  was built. Runs in a privileged Ubuntu container (`bwrap` needs
  namespaces). `desktop-native.yml` runs it after merge with a throwaway
  key, never for pull requests; `desktop-release.yml` runs it for a release
  with the key `ARCH_REPO_GPG_KEY`, the pacman repository's.
- Publication (`desktop-release.yml`): with `FLATPAK_PUBLISH` off, nothing
  else waits for the Flatpak job, and `arch-repo-pages` and
  `arch-repo-publish` publish the pacman repository as before. With it on,
  `flatpak-pages` puts the pacman repository at the site's root (it checks
  that every file there is the `arch-repo` artifact's) and the Flatpak's
  under `flatpak/`; if the Flatpak was not built, it carries the published
  one over from the live site, so a failed build neither takes it down nor
  holds the pacman repository back. `flatpak-publish` deploys the site, and
  `flatpak-release-asset` attaches `gelabber.flatpakref` to the release
  when a new Flatpak went out.

## Before publishing: checks by hand

CI starts the app but cannot use devices. Before `FLATPAK_PUBLISH` goes on,
install a release build from the `flatpak-repo` artifact in GNOME Software
and in KDE Discover on Ubuntu 24.04, on Fedora 41 and on the Steam Deck
(desktop mode), and check:

- microphone and speakers in a call
- camera
- screen share (ScreenCast portal) and watching a share
- push-to-talk (GlobalShortcuts portal)
- application sound in a share
- tray icon and close to tray
- "Mit dem System starten" (Background portal) and a start in the background
- notifications
- file dialog for attachments (FileChooser portal)
- an update from the software centre to a newer build

## Turn publishing on

1. Pacman publishing is on (`ARCH_REPO_PUBLISH` = `true`, see
   [`../arch/README.md`](../arch/README.md)): both repositories share the
   GitHub Pages site and the signing key `ARCH_REPO_GPG_KEY`.
2. The checks above passed.
3. Settings → Secrets and variables → Actions → Variables:
   `FLATPAK_PUBLISH` = `true`. The next release publishes the Flatpak and
   attaches its `.flatpakref`.
4. Then the website and download page may name it.
