#!/usr/bin/env bash
# Starts the native app with no server and empty settings for a few seconds
# (GELABBER_SMOKE) and checks that it paints its setup screen and ends
# cleanly: window, wgpu (lavapipe in CI), fonts and the platform shell.
#
#   smoke.sh <gelabber> [seconds]
#   smoke.sh --flatpak <app-id> [seconds]
#
# Without a display it runs under xvfb-run. Nothing outside a temporary
# directory is written. With --flatpak it starts the installed Flatpak with
# its own settings folder, ~/.var/app/<app-id>, which must not exist before
# and is deleted after.
set -euo pipefail
usage="usage: smoke.sh <gelabber> [seconds] | --flatpak <app-id> [seconds]"
if [ "${1:-}" = --flatpak ]; then
  app="${2:?$usage}"
  seconds="${3:-5}"
  settings="$HOME/.var/app/$app"
  if [ -e "$settings" ]; then
    echo "smoke: $settings exists; the test needs a user who never started the app" >&2
    exit 1
  fi
  launch=(flatpak run "--env=GELABBER_SMOKE=$seconds" "--env=RUST_LOG=${RUST_LOG:-info}" "$app")
else
  binary="$(realpath "${1:?$usage}")"
  seconds="${2:-5}"
fi
work="$(mktemp -d)"
if [ -z "${app:-}" ]; then
  settings="$work/config"
  launch=(env GELABBER_CONFIG_DIR="$settings" GELABBER_SMOKE="$seconds" RUST_LOG="${RUST_LOG:-info}" "$binary")
fi
# shellcheck disable=SC2064 # the values of now
trap "rm -rf '$work' '$settings'" EXIT
mkdir -m 700 "$work/run"

run=(env -u GELABBER_SERVER -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$work/run" "${launch[@]}")
if [ -z "${DISPLAY:-}" ]; then
  run=(xvfb-run -a -s "-screen 0 1280x800x24" "${run[@]}")
fi
status=0
timeout --kill-after=10 "$((seconds + 60))" "${run[@]}" >"$work/log" 2>&1 || status=$?
cat "$work/log"
if [ "$status" -ne 0 ] || ! grep -q '^gelabber smoke: ok on setup ' "$work/log"; then
  echo "smoke: the app did not reach its setup screen (exit status $status)" >&2
  exit 1
fi
# The run takes over nothing and writes no settings of its own.
written="$(find "$settings" -name settings.json 2>/dev/null || true)"
if [ -n "$written" ]; then
  echo "smoke: $written was written without a change" >&2
  exit 1
fi
echo "smoke: OK"
