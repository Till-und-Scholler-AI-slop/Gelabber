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
- Only a real Windows computer shows whether the window draws, and whether the program updates itself during a call.
  `windows/test/README.md` says what to try there.
- `python3 packaging/notices.py` writes the licences anew after a library changed; `--check` says whether that is due.
