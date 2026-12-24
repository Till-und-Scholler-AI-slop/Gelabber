#!/bin/sh
# Gelabber for Arch Linux: adds the signed [gelabber-blood] pacman repository and
# installs gelabber-blood from it. Updates then come with pacman -Syu
# (or yay -Syu). Running it again only installs or updates the package.
#
#   curl -fsSL https://till-und-scholler-ai-slop.github.io/Gelabber/blood/install.sh | sudo sh
#
# Arguments go to pacman, e.g. `sudo sh -s -- --noconfirm`. What it does by
# hand: packaging/README.md.
set -eu

repo_url=https://till-und-scholler-ai-slop.github.io/Gelabber/blood
fingerprint=5992A8FD7578E86E36D45A4001C81EE2C2C0BBC5
conf=/etc/pacman.conf

fail() {
  echo "gelabber install: $*" >&2
  exit 1
}

# The primary keys' fingerprints in an armored key file, one per line.
key_fingerprints() {
  gpg --homedir "$1" --batch --with-colons --show-keys "$2" 2>/dev/null |
    awk -F: '/^pub:/ { primary = 1; next } /^fpr:/ && primary { print $10; primary = 0 }'
}

# All in one function: `curl | sh` has read the whole script before anything
# runs, so pacman cannot read the rest of it as input.
main() {
  [ "$(id -u)" = 0 ] || fail "needs root: curl -fsSL $repo_url/install.sh | sudo sh"
  command -v pacman-key >/dev/null 2>&1 || fail "needs pacman (Arch Linux or a derivative)"
  [ "$(uname -m)" = x86_64 ] || fail "the package is built for x86_64 only, not $(uname -m)"

  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT

  echo "==> Repository key $fingerprint"
  curl -fsSL "$repo_url/gelabber-blood.asc" -o "$work/gelabber-blood.asc" || fail "could not download $repo_url/gelabber-blood.asc"
  mkdir -m 700 "$work/gnupg"
  found="$(key_fingerprints "$work/gnupg" "$work/gelabber-blood.asc")"
  [ "$found" = "$fingerprint" ] || fail "gelabber-blood.asc is not the key $fingerprint (it holds: ${found:-no key})"
  pacman-key --add "$work/gelabber-blood.asc" >/dev/null
  pacman-key --lsign-key "$fingerprint" >/dev/null

  server="Server = $repo_url/\$arch"
  if grep -q '^\[gelabber-blood\]' "$conf"; then
    # An older or hand-written section can point elsewhere; pacman then
    # gets 404 for gelabber-blood.db. Keep the section, replace its Server lines.
    current="$(awk '/^\[/ { s = /^\[gelabber-blood\]/ } s && /^[[:space:]]*Server[[:space:]]*=/' "$conf")"
    if [ "$current" = "$server" ]; then
      echo "==> $conf already has [gelabber-blood]"
    else
      echo "==> Setting the [gelabber-blood] server in $conf (was: ${current:-none}; copy in $conf.gelabber-blood.bak)"
      awk -v server="$server" '
        /^\[/ { s = /^\[gelabber-blood\]/; print; if (s) print server; next }
        s && /^[[:space:]]*Server[[:space:]]*=/ { next }
        { print }' "$conf" >"$work/pacman.conf"
      # Rewritten in place: the file keeps its owner and mode. The copy
      # restores it if the rewrite is cut short (Ctrl-C, full disk).
      cp -p "$conf" "$conf.gelabber-blood.bak"
      cat "$work/pacman.conf" >"$conf"
    fi
  else
    echo "==> Adding [gelabber-blood] to $conf"
    printf '\n[gelabber-blood]\nSigLevel = Required DatabaseRequired\n%s\n' "$server" >>"$conf"
  fi

  # pacman asks on the terminal, not on the pipe that brought this script.
  echo "==> pacman -Syu gelabber-blood (updates the rest of the system too)"
  if (: </dev/tty) 2>/dev/null; then
    pacman -Syu --needed "$@" gelabber-blood </dev/tty
  else
    pacman -Syu --needed "$@" gelabber-blood
  fi

  echo "==> Done: start it with 'gelabber-blood' or from the app launcher. Updates come with pacman -Syu."
}

main "$@"
