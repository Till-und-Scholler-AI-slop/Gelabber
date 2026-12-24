# Packages of the desktop program

Every package holds the program, `libwgpu_native` and `THIRD-PARTY-NOTICES.txt`. A computer needs an x64 processor with
AVX2 (Intel from 2013, AMD from 2015), as every Blood program does. Only the Linux archive also exists for arm64.
None of these packages is published yet.

| Package | Made by | Played through by |
|---|---|---|
| Linux archive | `linux/tarball.sh` in the image of `linux/Dockerfile` | `linux/test.sh`, from Debian 13 |
| Arch Linux | `arch/repo.sh build` from the x64 archive | `arch/test.sh` |
| Flatpak | `flatpak/repo.sh build` from the archive | `flatpak/test.sh` |
| Windows setup | `windows/build.sh` in the image of `../tools/linux/Dockerfile.desk` | `windows/test/test.sh`, in Wine |

The first lines of each script say how to call it. The tests install, start, update and remove a package in a container
of their own and need nothing but Docker.

## Arch Linux by hand

`install.sh` does the following and checks the fingerprint before it trusts the key:

```sh
curl -fsSLO https://till-und-scholler-ai-slop.github.io/Gelabber/blood/gelabber-blood.asc
gpg --show-keys gelabber-blood.asc    # 5992A8FD7578E86E36D45A4001C81EE2C2C0BBC5
sudo pacman-key --add gelabber-blood.asc
sudo pacman-key --lsign-key 5992A8FD7578E86E36D45A4001C81EE2C2C0BBC5
```

Then append this to `/etc/pacman.conf` and run `sudo pacman -Syu gelabber-blood`:

```ini
[gelabber-blood]
SigLevel = Required DatabaseRequired
Server = https://till-und-scholler-ai-slop.github.io/Gelabber/blood/$arch
```

## Before publishing

- `ARCH_REPO_GPG_KEY` holds the private key. Without it the scripts sign with a key that lasts one day.
- The app id of the Flatpak is permanent once somebody has installed it: settings and permissions hang on it.
- The setup is not signed with a certificate, so Windows warns at its first start.
- `latest-blood.json` has to lie next to the setup in the release. The program asks for it:
  `{"version": "v0.35.0", "platforms": {"windows-x86_64": {"url": "https://…-setup.exe", "signature": "…"}}}`.
  The signature is what `@tauri-apps/cli signer sign --app-version 0.35.0 SETUP` writes with the release key.
- `python3 packaging/notices.py` writes the licences anew after a library changed; `--check` says whether that is due.

## On a real Windows computer

Wine draws no window and keeps no app id on a shortcut, and there is no Windows computer among our machines. So nobody has
seen the program run on Windows yet. Somebody with one should go through this list:

1. The setup asks nothing about an administrator, and the window opens and draws, also with "Draw without the graphics card".
2. The title bar turns dark and light with the theme.
3. The taskbar has one button for the program, also when it was started from the start menu, with the number of unread
   messages on it. The number is back after Explorer restarts.
4. The tray icon opens the window, and a second start brings it forward.
5. "Attach a file" and "Save" open the dialogs of Windows, and a picture can be pasted.
6. A `gelabber://` link in the browser opens in the program.
7. With a signed setup of a newer version in a release: the notice loads it, the program restarts, and a call that was
   running goes on. A setup with a wrong signature is refused, and the notice says so.
8. The uninstaller asks about settings and sign-in. After Yes, `%APPDATA%\gelabber-blood` is gone.

## Calls and Live on real devices

No test opens a real microphone, loudspeaker, camera or screen. They run the logic against stand-ins, and on Linux
against the sound server and test pictures of a container: `tools/linux/call.py` lets two windows call each other. So on
each system a person has to try:

1. A call over loudspeakers, both sides talking at once: nobody hears their own voice back.
2. Changing the microphone and the loudspeaker during a call, and pulling the plug of the one in use.
3. Music in another program stays as loud as before while a call runs on Windows.
4. Sharing a screen with its sound: the others hear the computer and not themselves, and see the pointer.
5. Sharing one window or, on Windows and macOS, the sound of one program only.
6. Each camera the program lists, and a camera that another program holds.
7. A Live with 60 pictures a second for some minutes: the log says that the graphics card codes them, and somebody who
   joins later sees a picture within a second or two.
8. On Linux the same on GNOME, KDE Plasma and Hyprland, whose portals differ. The window must also find its launcher entry
   under Wayland, where the tests only saw X11.
