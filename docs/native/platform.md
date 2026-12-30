# Native app: the desktop around the window

`desktop/ui/src/platform/` does for the egui app what the Tauri app (up to
0.8, removed in 0.9) did outside its page. The binary (`desktop/gelabber`)
owns one `Platform` and calls `logic` every pass (also while the window is
hidden in the tray) and `paint` after the page. Parity runs construct
`GelabberApp` without it, so nothing here changes a parity scene.

## Files in the config directory

The Tauri app's `app_config_dir()`, kept so that its installs keep their
settings:
`$XDG_CONFIG_HOME` or `~/.config`, `%APPDATA%`, or
`~/Library/Application Support`, plus
`io.github.till-und-scholler-ai-slop.gelabber/`. `GELABBER_CONFIG_DIR`
replaces the whole path. Every write goes to a partial file first and is
renamed, so a crash never leaves half a file.

| File | Content | Written by the Tauri app too |
|---|---|---|
| `desktop.json` | `server`, `close_to_tray`; `start_hidden`, `software_render` and, in a Flatpak, `portal_autostart` (GEL-253); unknown keys are kept | `server`, `close_to_tray` |
| `update.json` | `autoCheck` (read only) | yes |
| `settings.json` | device settings (`screens/settings/prefs.rs`) | no |
| `session.json` (0600) | `gelabber_session` cookie per server origin, only where the keyring did not take it (see Sign-in) | no |
| `native-state.json` (0600) | per account: last place, last channel per server, last DM, drafts (7 days); window size, position, maximized | no |
| `user-volumes.json` | per account: each person's playback volume and local mute (`screens/voice/volume.rs`) | no |
| `live-volumes.json` | per account: the volume and mute of each person's Live (`screens/voice/live_sound.rs`) | no |
| `program-volumes.json` (0600) | only while other programs are turned down for a voice, or one closed while it was: their original volumes, each with a fingerprint of the name the system keeps it under, for the next start after a crash (GEL-263, `desktop/call/src/program_volumes.rs`) | no |
| `emoji-usage.json` | per account: how often and how recently each emoji was inserted or given as a reaction (`screens/chat/emoji_usage.rs`) | no |
| `emoji-tone.json` | per account: the skin tone chosen in the emoji picker, 0 (default) to 5 (`screens/chat/emoji_tone.rs`) | no |

Up to 0.14.0 the app took over the Tauri app's settings on its first start
(`legacy-settings.json` or the WebView's storage) and moved the per-person
volumes that 0.9.0 to 0.9.2 kept in `native-state.json`; 0.14.1 dropped both.

Server choice, first match wins: `--server <url>` / `--server=<url>`,
`GELABBER_SERVER`, `desktop.json`, else the setup screen.

Sign-in (`session.rs`): the `gelabber_session` cookie per server origin goes
into the system keyring first. On Linux that is the Secret Service over the
app's own zbus (item "Gelabber-Anmeldung (<origin>)", attributes
`application` = `gelabber` and `origin`), on Windows the Credential Manager
(target `Gelabber/<origin>`). Without a keyring, or while it is locked, the
cookie goes into `session.json` (0600); the app never unlocks a keyring,
because that would prompt in the middle of a frame. A cookie the keyring
takes is removed from the file. Reading takes the file first, since an entry
there is only ever newer. The Tauri app's WebView cookie is not taken over,
so everyone signs in once after the switch.

## Notifications (`notify/`)

The rules are the web's (`messages/useMessageToasts.ts`, `notify.ts`,
`notifyLevel.ts`, `notificationSettings.ts`, `notificationPrivacy.ts`):
chat creates of others, level and mute from the unread row or the settings,
only while the window is not in front (unfocused, minimized or in the tray),
the device setting "desktopNotify", live messages only (30 s on the server
clock), one per conversation in 5 s, each message once. The title is
`Anna · #kanal · Server`; a mention's is the person only, `Anna hat dich
erwähnt`, with `#kanal · Server` as the text's first line; a direct
message's is `Anna` (GEL-514). While the account hides content (unknown
counts as hidden) it is only `Neue Nachricht von Anna`, with no text. Tags are
`gelabber:<user>:<channel>`: reading the conversation, signing out and
switching on "Inhalt verbergen" take them down. A click shows the window and
opens `/s/…/c/…` or `/d/…`. A direct message while the window is away asks
for attention (taskbar flash, urgent hint), unless `taskbarFlash` is off.

A notification that replaces an older one of its conversation ends with
`3 neue Nachrichten` (GEL-201, GEL-514), counting also the messages that came
within 5 s of the last one and got none of their own. A channel's is then
titled by place, `#kanal · Server` (they may come from several people), its
text `Anna: …` before the count; a direct message keeps `Anna`. With the
content hidden the title is `Neue Nachrichten von Anna` and the text stays
empty, without the count. The count starts again once the conversation
is read, the notification is clicked or dismissed (`Report::Closed`), or the
service dropped it: a service that keeps no expired notification (mako)
counts only what arrives while one still shows.

The sender's picture (`notify/picture.rs`), for a server message the one
they set there (GEL-94): an avatar this server stores
(`/api/avatars/…`, `/api/server-avatars/…`) is fetched through the session, scaled to 96 px and kept;
the notice waits up to 2 s for it and shows without one after that. A
picture still on its way then is not waited for again until its fetch
ends. Should the window come in front during the wait, the notice does not
show (in front there are none); the popup is up, and a direct message or
mention plays its cue with it. A
linked avatar on another host is never fetched for a notification. With the
content hidden the picture stays: it says no more than the name. Linux
sends the pixels as the `image-data` hint; a Windows toast takes a file, a
PNG in `%TEMP%\io.github.till-und-scholler-ai-slop.gelabber-notify`
(emptied at the start and the end of the app), as `appLogoOverride`.

The message sound goes through `Call::play_sound(Sound::Message)`, once per
burst, not while deafened, only with "messageSound". It plays with a shown
notification, and while the window is in front (GEL-201) with the popup of
a direct message or mention in another conversation ("messageToasts" on,
and no other client of the account shows that conversation). The
conversation being read is silent unless "openConversationSound" ("Ton für
die geöffnete Unterhaltung", off by default) is on; then any message there
plays it.

Linux uses `org.freedesktop.Notifications` through zbus, Windows toasts
through WinRT (from the Tauri app's code). Without a service the app runs
without notifications; the settings page then shows the browser texts.

## Tray, close-to-tray, one instance, window

- Tray: a StatusNotifierItem through ksni on Linux, tray-icon on Windows.
  "Gelabber öffnen" / "Beenden", a left click shows the window, a red dot
  for counted unread (mentions, DMs), a light dot for other unread, tooltip
  `Gelabber: 2 neue Nachrichten`.
- The device setting `appIcon` (`app_icon.rs`, GEL-214) picks the variant of
  the app icon for the tray and the window, at once and at the next start. On
  the light variant the dot for other unread is grey, as a light one would
  vanish. Windows: the window's big and small icon are set (`WM_SETICON`), as
  winit sets only the small one. Not everywhere: on Wayland the window's icon
  comes from the desktop entry, on macOS the Dock keeps the default.
- In a call (GEL-245) the menu has, between "Gelabber öffnen" and
  "Beenden", the channel as a heading, then mute, deafen and "Anruf
  verlassen" with the call bar's words and sounds. A control a moderator,
  the microphone test or the channel locks is greyed out and says why. The
  icon gets a green disc in its lower left during a call and a red disc
  crossed by a white bar while muted or deafened; the unread dot keeps the
  lower right. The tooltip starts with `Plauderecke · Im Anruf` (or
  `Stumm`, `Taub`). The actions go through `call_control.rs`, which needs
  no window. Some hosts show a changed menu only when it is opened again.
- Taskbar button on Windows (`taskbar.rs`): the same unread messages as an
  overlay, `1` to `9`, `9+`, or a light dot. After Explorer restarts it
  returns with the next change.
- The device setting `unreadDot` off hides the dot for uncounted messages on
  tray, taskbar and in the window's title; counts stay.
- Close-to-tray: with a visible tray and `close_to_tray`, closing hides the
  window; a call keeps running. The switch "Fenster schließen minimiert in
  den Infobereich" appears in Settings › App only with a tray. Not on
  Wayland: winit 0.30 can neither hide the window there nor raise it again,
  so closing ends the app (the tray still shows the dot and "Beenden").
  eframe 0.38 can open a window again after its loop returned
  (`run_and_return`, `run_native_ext` with the same `egui::Context`), but
  the new renderer gets only the textures that change after it starts: the
  font atlas, pictures and emoji would be missing. So Settings › App says on
  Wayland why closing to the tray and starting in the background are not
  offered (GEL-253).
- Starting with the system (`autostart.rs`, GEL-253): "Mit dem System
  starten" shows what the system has, read each time. Linux:
  `gelabber.desktop` in `$XDG_CONFIG_HOME/autostart` (or
  `~/.config/autostart`), `Exec=gelabber --autostart` for the Arch package's
  `/opt/gelabber/gelabber`, else the quoted full path; `Hidden=true` or
  `X-GNOME-Autostart-enabled=false` count as off. Desktops without XDG
  autostart (Hyprland) ignore the file; the app does not edit their
  configuration. In a Flatpak (`/.flatpak-info`, `platform::flatpak`, GEL-249) the
  Background portal writes the entry, and `portal_autostart` keeps what it
  granted. Windows: the value `Gelabber` in
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`; one Task Manager
  switched off (`Explorer\StartupApproved\Run`, odd first byte) stays off and
  the switch says where to change it. Each start points an existing entry at
  the running program. The uninstaller removes both values.
- Starting in the background: a start with `--autostart`, `start_hidden`
  and a server hides the window on its first pass (eframe shows it after the
  first frame, so it may flash once) and leaves only the tray icon. It shows
  the window for the sign-in page, the setup screen, a notification that
  opens a conversation, or when no tray turned up within 5 seconds. The page
  that tries an unreachable server again stays in the tray (the network may
  come up after the sign-in to the system). A start with `--autostart` while
  the app runs asks nothing of it.
- Drawing without the graphics card: `software_render` ("Ohne Grafikkarte
  zeichnen", from the next start) or `--software-render` (this start only,
  before the setting) pick wgpu's software adapter (device type CPU: WARP
  on Windows, lavapipe from `vulkan-swrast` on Arch). When the graphics card
  fails before the app is made, the start tries once more in software and
  writes that to the log; Settings › App says why the app draws without the
  graphics card. Without a software adapter the switch is off and says
  what to install. A black or flickering window is not detected.
- One instance: a Unix socket in `$XDG_RUNTIME_DIR` (0600), a loopback port
  with a secret on Windows. A second start shows the first window and ends;
  one started with a `gelabber://` link hands the link over first.
- Links (GEL-312): the packages register the scheme `gelabber`
  (`gelabber.desktop`: `MimeType=x-scheme-handler/gelabber`; the installer:
  `HKCU\Software\Classes\gelabber`, removed by the uninstaller), and the web's
  invite page links `gelabber://<host>/invite/<code>` on Windows and Linux.
  `gelabber://<host>[:port]/<path>` opens the path when the app knows it (the
  pages of `links::IN_APP` that `Route::parse` reads, as for links in
  messages): on the current instance at once; for another host the app
  asks "Zu <host> wechseln?" and then checks `https://<host>` like an address
  entered in the setup ("Adresse wechseln …"), with the way back. Other links
  change nothing and say "Diesen Link kann Gelabber nicht öffnen." A link
  only opens a page: an invite still waits for "Beitreten". A start by a link
  reads no `--server`, since the link is someone else's text.
- Window: title "Gelabber", app id `gelabber`, icon by `appIcon`, 1280×800,
  at least 480×360 (as the Tauri window), dark title bar through the window
  theme, size and position restored.

## Global shortcuts (`ptt/`)

While a call runs, the keys the user assigned in Settings › Tastenkürzel
(GEL-256), and push-to-talk's while the voice input is "ptt", are bound
globally through `platform::ptt::bind(&[Wanted], report)`. Their presses and
releases go to `call_control::run`, which the tray uses too, so they work
while the window is hidden. The default keys (Strg+Umschalt+M, D, L) stay
in the window. `platform::global_shortcuts(ctx)` says which actions are
bound (`Bound { triggers }`, with each key as the desktop names it) or why
not (`Failed { reason }`); while an action is bound globally the window
leaves its key alone, so one press does not count twice. Linux uses one
GlobalShortcuts portal session (KDE, GNOME 48+, Hyprland:
`bind = , F13, global, gelabber:push-to-talk`; the other ids are `mute`,
`deafen`, `camera`, `live`, `leave`, `voice-input`), Windows one low-level
hook thread.

## Screen kept on (`inhibit.rs`)

While a picture received from someone else plays (a camera or a watched
Live: on the stage, in the large view, on its card of the overview or in
a window of its own), the screen neither blanks nor locks, as the web
client's wake lock has it (`web/src/voice/wakeLock.ts`). Talk alone and
the own camera or Live keep nothing awake.

Each tile that paints such a picture says so
(`screens::voice::video::received`), and its window paints again within a
second, also while the picture stands still. One thread holds the system's
inhibition while the last paint is younger than 5 s and gives it back
after: when the picture or the call ends, and when the window is no longer
drawn (minimised, on another Wayland workspace).

A pass does not always mean its window is on screen, and a paint in such a
pass does not count (`inhibit::picture_shown`). The main window closed to
the tray keeps running its passes: eframe takes a window for hidden only
when it is minimised or covered, so the platform says each pass whether
the window is in the tray (`inhibit::in_tray`). A minimised or covered
main window also gets a pass while a video window of its own is on screen;
there the window's own state tells (`ViewportInfo::visible`). A video
window on screen counts by itself.

A system that refuses (a portal not up yet at login) is asked again after
a minute while the picture plays on, and at once for the next picture. An
inhibition that the system loses later, as when the portal restarts, is not
noticed.

| System | How |
|---|---|
| Linux | `org.freedesktop.portal.Inhibit` with the flag idle (8), as the app `gelabber`; where the portal does not take the call, `org.freedesktop.ScreenSaver.Inhibit`; else nothing |
| Windows | `SetThreadExecutionState(ES_DISPLAY_REQUIRED \| ES_CONTINUOUS)` on that thread |

On Linux each hold has a session bus connection of its own, so an
inhibition also ends with the app.

## Updates (`update.rs`)

15 s after the start and every 6 hours while `autoCheck` holds, the
`latest-native.json` of the latest GitHub release (`GELABBER_UPDATE_ENDPOINT`
replaces it) is read. A release becomes the latest only once
desktop-release.yml has attached the apps (desktop/README.md, "Updates").
A failed check says so at the end of the status line and claims no latest
version.
A newer version shows the notice of the Tauri app's `BANNER`
(`desktop/parity/reference/update-banner.js`: same texts, in the theme's
colours, top centre below the 52px header; while the update is at work its
buttons are dimmed and a thin bar shows the download); what it offers
depends on the install:

| Install | Detected by | Notice |
|---|---|---|
| Windows setup | `uninstall.exe` next to the binary, and a `windows-x86_64` entry | "Gelabber x.y.z ist da. Zum Installieren startet die App neu." with "Update installieren" and "Später" |
| pacman package | binary under `/opt/gelabber` (PKGBUILD) | "Gelabber x.y.z ist da. Updates kommen über pacman (Paket gelabber-desktop)." with "Später" |
| anything else (tarball) | | "Gelabber x.y.z ist da." with "Update herunterladen" (that version's release page) and "Später" |

"Update installieren" downloads the installer the manifest names (no time limit as
a whole, 30 s to connect, 60 s per read), shows "Update wird geladen … N %",
and keeps it only when `verify` passes: minisign by `desktop/packaging/updater.pub`
(or `GELABBER_UPDATER_PUBKEY` at build time), the trusted comment naming the
announced version (`requireSignedVersion`). A failure stands in the notice
as a sentence (refused, too large, signature, not stored), with the status
or error behind Details in Settings › App, and the buttons work again. Then the window closes and, after
`run_native` returned (state written, single instance released), `main.rs`
starts the setup with ShellExecuteW as the updater plugin does:
`/P /UPDATE /R /ARGS <the app's arguments> /D=<its folder>`, so it installs
passively into the same folder, keeps the shortcuts with their
AppUserModelID and starts the new version with the same arguments.

A call does not hold the update (GEL-290; the Tauri app's call lock is
gone): the restart keeps the call intent, and the new version joins the
call again. "Später" hides the notice for the version until the next start; the update stays in reach: a dot on the
avatar and "Update installieren (x.y.z)" or "Update herunterladen (x.y.z)"
in the user menu, above "Adresse wechseln …" (not for pacman's update).

Settings › App holds the switch for the automatic check, "Nach Updates
suchen" and the state ("Installiert: x. Verfügbar: y."), for every install,
with what the update found offers ("Update installieren" in the Windows
setup, "Update herunterladen", or pacman's line). The setup screen shows them
only where the app installs itself, and only once an update is ready or a
connection failed, which an old app may be the reason for; installing
from there needs no server (the download runs on a thread of its own).
There the card shows the install, so the notice does not.

## Call intent (GEL-290)

Being in a call outlives the process. While a call runs (connecting,
connected or reconnecting), `native-state.json` keeps its intent in the
account's entry, `call`: `server_id`, `channel_id`, `channel_name`, `muted`
(the microphone choice without deafen), `deafened`, `user_id` and `at`
(milliseconds since 1970). `Platform::follow_call` derives it from the call
twice a second and writes it again on a change and every 30 seconds, so a
crash leaves a recent one. Every other end of the call clears it, as the
call state then shows no running call: "Verlassen", a kick or ban, a seat
the server refuses (access taken away), signing out, switching the instance
(no app on the setup screen), and the connection lost for good. Quitting
the app leaves the call on purpose and clears it too; only the exit for an
update's installer (`update::restarting`) keeps it.

At the next start the account's intent, if at most five minutes old
(`gelabber_call::logic::resume`), waits for the gateway and is then joined
with its mute and deafen; a notice says "Anruf in … fortgesetzt." with
"Verlassen". An older intent, another account's, or a call joined meanwhile
drops it.

## AppUserModelID (`aumid.rs`)

On Windows `main.rs` sets the process's id to the bundle id
`io.github.till-und-scholler-ai-slop.gelabber` before the first window: the
same id installer.nsi writes into the shortcuts and toast.rs registers, so
the window groups with a pinned shortcut and the toasts belong to the app.

## Tested headless, and what needs a desktop

`cargo test -p gelabber-ui platform` covers the rules, the files, the
cookie round trip, the single instance (socket and loopback), the
notification service, the portal and the screen inhibition (portal, screen
saver, neither) against fakes on a private
`dbus-daemon` (skipped where it is missing), signatures (throwaway keys:
wrong key, wrong or missing version, tampered file), the manifest, the
update check and the installer download against a local
HTTP server, the setup's command line, the notice's texts and buttons,
and a pass of `Platform` without a desktop. The parity scenes
`update-notice` and `update-downloading` compare the notice with the
Tauri app's BANNER, kept in `desktop/parity/reference/` (shots.mjs answers
`update_state` from the scene). `GELABBER_TEST_SERVER=http://127.0.0.1:5180 cargo test -p
gelabber-ui signed_in_after_a_restart -- --ignored` signs in against the
seeded stack, restarts the client from the stored cookie and signs out.

Only a desktop session shows: the tray icon and its menu on a real
StatusNotifier host, the overlay on the Windows taskbar button, a
notification click raising the window (on Wayland the compositor may refuse
focus without the activation token, which egui cannot pass on),
close-to-tray and the window coming back, the portal's key dialog, the
window theme and the restored position (Wayland gives none), and the screen
staying on through a Live past its timeout and going dark with the window
closed to the tray. The
Windows paths (toasts, tray-icon, keyboard hook, the
AppUserModelID, starting the setup) come from the Tauri app's code, the
display request (`inhibit.rs`) is new; they are
linted for Windows in CI's `core-windows`, and the installer over a Tauri
install is tested there after merge. An update end to end from a running
app needs a signed release.
