#!/usr/bin/env bash
# The Flatpak and its signed repository. Runs as root on Linux with flatpak, flatpak-builder, ostree, gpg, appstream and
# python3; test.sh does that in a container. It is not published yet.
#   repo.sh build VERSION ARCHIVE OUT [URL] : makes the Flatpak of the archive of packaging/linux/tarball.sh and OUT, the
#       folder that goes online at URL: repo/ (commits and summary signed) and gelabber-blood.flatpakref with the public key.
#   repo.sh test OUT ARCHIVE : installs, starts, updates and removes it as a person would.
# ARCH_REPO_GPG_KEY is the private key without a passphrase, the same as pacman's. Without it a key made for this run signs.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
app=io.github.till_und_scholler_ai_slop.GelabberBlood
online=https://till-und-scholler-ai-slop.github.io/Gelabber/blood/flatpak
homepage=https://github.com/Till-und-Scholler-AI-slop/Gelabber
gnupg=$HOME/.gelabber-blood-gnupg
fail() { echo "repo.sh: $*" >&2; exit 1; }
sign() { gpg --homedir "$gnupg" --batch "$@"; }
secret_key() { sign --with-colons --list-secret-keys 2>/dev/null | awk -F: '/^fpr:/ { print $10; exit }'; }
public_key() { gpg --homedir "$1" --batch --export "$2" | base64 -w0; }

setup_key() {
  mkdir -p -m 700 "$gnupg"
  fpr=$(secret_key)
  if [ -z "$fpr" ]; then
    if [ -n "${ARCH_REPO_GPG_KEY:-}" ]; then printf '%s\n' "$ARCH_REPO_GPG_KEY" | sign --import
    else sign --passphrase '' --quick-gen-key "Gelabber test repository <test@invalid>" ed25519 sign 1d; fi
    fpr=$(secret_key)
  fi
  [ -n "$fpr" ] || fail "there is no key to sign with"
}

commit() {
  local version=${1#v} archive=$2 repo=$3 work kind=stable
  [[ $version =~ ^[0-9][0-9A-Za-z.+~-]*$ ]] || fail "$1 is no version"
  [[ $version != *-* ]] || kind=development
  work=$(mktemp -d)
  cp "$here/$app.yml" "$work/"; cp "$archive" "$work/gelabber-blood-linux.tar.gz"
  sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$(date -u +%F)/" -e "s/@TYPE@/$kind/" "$here/$app.metainfo.xml" > "$work/$app.metainfo.xml"
  appstreamcli validate --no-net --pedantic "$work/$app.metainfo.xml"
  flatpak remote-add --system --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
  # A container has no FUSE.
  flatpak-builder --disable-rofiles-fuse --force-clean --install-deps-from=flathub --state-dir="$work/state" --default-branch=stable \
    --repo="$repo" --gpg-sign="$fpr" --gpg-homedir="$gnupg" "$work/build" "$work/$app.yml"
  flatpak build-update-repo --title=Gelabber --comment="The Gelabber desktop app" --homepage=$homepage --default-branch=stable \
    --generate-static-deltas --prune --gpg-sign="$fpr" --gpg-homedir="$gnupg" "$repo"
  rm -rf "$work"
}

build() {
  local out=$3 url=${4:-$online}
  mkdir -p "$out"
  setup_key
  commit "$1" "$2" "$out/repo"
  cat > "$out/gelabber-blood.flatpakref" <<REF
[Flatpak Ref]
Name=$app
Branch=stable
Title=Gelabber
Url=${url%/}/repo/
SuggestRemoteName=gelabber-blood
Homepage=$homepage
IsRuntime=false
GPGKey=$(public_key "$gnupg" "$fpr")
RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo
REF
  rm -f "$out/repo/.lock"
}

mine() { flatpak --user "$@"; }

# A window with something in it, drawn without a graphics card.
starts() {
  local screen app_pid ok=1
  Xvfb :77 -screen 0 1400x900x24 >/dev/null 2>&1 & screen=$!
  export DISPLAY=:77
  until xdotool getmouselocation >/dev/null 2>&1; do sleep 0.1; done
  # The driver without a graphics card is in the runtime, and so is the only screen.
  mine run "$app" --server http://127.0.0.1:9 & app_pid=$!
  for _ in $(seq 300); do
    if [ "$(import -window root png:- | identify -format %k png:-)" -gt 100 ]; then ok=0; break; fi
    sleep 0.1
  done
  import -window root /tmp/flatpak.png
  xprop -id "$(xdotool search --onlyvisible --name 'Gelabber$' | tail -1)" WM_CLASS | grep -q "$app" || { echo "the window does not name $app" >&2; ok=1; }
  flatpak kill "$app" || true; wait $app_pid || true; kill $screen
  [ $ok = 0 ] || fail "the program does not draw its window"
}

play() {
  local out archive work port share=$HOME/.local/share/flatpak/exports/share version before other
  out=$(realpath "$1") archive=$(realpath "$2") work=$(mktemp -d)
  setup_key
  port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
  python3 -m http.server --bind 127.0.0.1 --directory "$out" "$port" >/dev/null 2>&1 & trap "kill $!" EXIT
  until curl -fs -o /dev/null "http://127.0.0.1:$port/gelabber-blood.flatpakref"; do sleep 0.1; done
  sed "s|^Url=.*|Url=http://127.0.0.1:$port/repo/|" "$out/gelabber-blood.flatpakref" > "$work/ours.flatpakref"

  other=$work/other; mkdir -m 700 "$other"
  gpg --homedir "$other" --batch --passphrase '' --quick-gen-key "Not Gelabber <other@invalid>" ed25519 sign 1d
  sed "s|^GPGKey=.*|GPGKey=$(public_key "$other" other@invalid)|" "$work/ours.flatpakref" > "$work/other.flatpakref"
  if mine -v install -y --noninteractive --from "$work/other.flatpakref" > "$work/other.log" 2>&1; then fail "it installs with another key"; fi
  grep -q "Can't check signature" "$work/other.log" || { cat "$work/other.log"; fail "another key was refused for another reason"; }
  mine remote-delete --force gelabber-blood >/dev/null 2>&1 || true

  mine install -y --noninteractive --from "$work/ours.flatpakref"
  grep -qx "Icon=$app" "$share/applications/$app.desktop"
  grep -qx "StartupWMClass=$app" "$share/applications/$app.desktop"
  grep -qx 'MimeType=x-scheme-handler/gelabber;' "$share/applications/$app.desktop"
  [ -f "$share/icons/hicolor/256x256/apps/$app.png" ]
  mine info --show-permissions "$app" | grep -qx 'filesystems=xdg-run/pipewire-0;' || fail "it may reach folders of the person"
  if mine run --command=ldd "$app" /app/lib/gelabber-blood/gelabber-blood | grep 'not found'; then fail "the runtime lacks a library"; fi
  mine run --command=grep "$app" -q '^Third-party software' "/app/share/licenses/$app/THIRD-PARTY-NOTICES.txt" || fail "the licences are missing"
  starts
  [ -d "$HOME/.var/app/$app/config/gelabber-blood" ] || fail "the settings are not in the folder of the Flatpak"

  version=$(mine info "$app" | sed -n 's/^ *Version: //p') before=$(mine info --show-commit "$app")
  commit "$version.1" "$archive" "$out/repo"
  mine update -y --noninteractive "$app"
  [ "$(mine info --show-commit "$app")" != "$before" ] && [ "$(mine info "$app" | sed -n 's/^ *Version: //p')" = "$version.1" ] || fail "the update did not come"

  mine uninstall -y --noninteractive --delete-data "$app"
  for left in "$share/applications/$app.desktop" "$share/icons/hicolor/256x256/apps/$app.png" "$HOME/.var/app/$app"; do [ ! -e "$left" ] || fail "left behind: $left"; done
  echo "ok: installed, started, updated and removed"
}

case ${1:-} in
  build) [ $# -ge 4 ] || fail "usage: repo.sh build VERSION ARCHIVE OUT [URL]"; build "$2" "$(realpath "$3")" "$4" "${5:-}";;
  # Taking the settings away asks the portals over the bus of a session.
  test) [ $# = 3 ] || fail "usage: repo.sh test OUT ARCHIVE"; [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || exec dbus-run-session -- "$0" "$@"; play "$2" "$3";;
  *) fail "usage: repo.sh build VERSION ARCHIVE OUT [URL] | test OUT ARCHIVE";;
esac
