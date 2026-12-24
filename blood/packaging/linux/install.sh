#!/bin/sh
# Adds the Gelabber of this folder to the app launcher of the user who runs
# it, and lets gelabber:// links open in it. For that user only; never as
# root. Running it again changes nothing; after moving the folder, run it
# again from the new place.
#
#   ./install.sh            the launcher entry, its icon and the link scheme
#   ./install.sh --remove   takes all of that back (the settings stay)
set -eu

fail() {
  echo "install.sh: $*" >&2
  exit 1
}

here="$(cd "$(dirname "$0")" && pwd -P)"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
apps="$data/applications"
entry="$apps/gelabber-blood.desktop"
icons="$data/icons/hicolor/256x256/apps"
icon="$icons/gelabber-blood.png"
mimeapps="$config/mimeapps.list"
scheme=x-scheme-handler/gelabber

# The launcher's list of which app opens what.
refresh() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$apps" 2>/dev/null || true
  fi
}

# The Exec= value of the binary next to this script: quoted, as the desktop
# entry specification wants an absolute path with any character.
exec_value() {
  printf '%s' "$here/gelabber-blood" | sed -e 's/\\/\\\\\\\\/g' -e 's/["`$]/\\\\&/g' -e 's/%/%%/g' |
    awk '{ printf "\"%s\" %%U\n", $0 }'
}

# Writes <file> from stdin, only if its content changes.
put() {
  new="$(mktemp)"
  cat >"$new"
  if [ -f "$1" ] && cmp -s "$new" "$1"; then
    rm -f "$new"
  else
    mkdir -p "$(dirname "$1")"
    chmod 644 "$new"
    mv "$new" "$1"
  fi
}

# Removes the directory and its parents below <top> while they are empty.
prune() {
  dir="$1"
  while [ "$dir" != "$2" ] && [ "${dir#"$2"/}" != "$dir" ] && rmdir "$dir" 2>/dev/null; do
    dir="$(dirname "$dir")"
  done
}

install_entry() {
  [ -x "$here/gelabber-blood" ] || fail "no gelabber-blood next to this script in $here"
  [ -f "$here/gelabber-blood.desktop" ] && [ -f "$here/gelabber-blood.png" ] ||
    fail "gelabber-blood.desktop or gelabber-blood.png is missing in $here"
  value="$(exec_value)"
  # ENVIRON, not -v: awk would read the backslashes of -v as escapes.
  EXEC="Exec=$value" awk '/^Exec=/ { print ENVIRON["EXEC"]; next } { print }' "$here/gelabber-blood.desktop" | put "$entry"
  put "$icon" <"$here/gelabber-blood.png"
  refresh
  if command -v xdg-mime >/dev/null 2>&1; then
    xdg-mime default gelabber-blood.desktop "$scheme"
  else
    echo "xdg-mime is missing: gelabber:// links open in Gelabber only if the desktop picks it by itself."
  fi
  printf 'Gelabber is in the app launcher (%s); it starts %s.\n' "$entry" "$here/gelabber-blood"
}

remove_entry() {
  rm -f "$entry" "$icon"
  refresh
  if [ -f "$mimeapps" ]; then
    # This app's name out of the scheme's lines; a line left without an app goes.
    awk -v key="$scheme=" '
      index($0, key) == 1 {
        n = split(substr($0, length(key) + 1), apps, ";")
        kept = ""
        for (i = 1; i <= n; i++) if (apps[i] != "" && apps[i] != "gelabber-blood.desktop") kept = kept apps[i] ";"
        if (kept != "") print key kept
        next
      }
      { print }' "$mimeapps" | put "$mimeapps"
    # A list with nothing but section headers was this script's alone.
    if ! grep -Eqv '^\[.*\]$|^[[:space:]]*$' "$mimeapps"; then
      rm -f "$mimeapps"
    fi
  fi
  # The cache update-desktop-database left behind, if it lists no app any more.
  if [ -f "$apps/mimeinfo.cache" ] && ! grep -Eqv '^\[MIME Cache\]$|^[[:space:]]*$' "$apps/mimeinfo.cache"; then
    rm -f "$apps/mimeinfo.cache"
  fi
  prune "$icons" "$data"
  prune "$apps" "$data"
  prune "$config" "$HOME"
  printf 'Gelabber is out of the app launcher. Its settings stay in %s.\n' \
    "$config/gelabber-blood"
}

[ "$(id -u)" != 0 ] || fail "run it as the user who uses Gelabber, not as root: it installs for that user only"
case "${1:-}" in
  "") install_entry ;;
  --remove) remove_entry ;;
  *) fail "usage: install.sh [--remove]" ;;
esac
