#!/usr/bin/env bash
# The browser checks of e2e-extended.yml's `server-checks` jobs against a
# running app (web/scripts/e2e/server-checks.mjs, `npm run test:e2e-server`):
# starts the built API and SFU and the web client's Vite, waits until all
# three answer, runs the checks and stops the three again.
#
#   e2e-server-checks.sh [<check>...]
#                           after `cargo build -p gelabber-api -p gelabber-media`
#                           and `npm ci` in web/
#
# Without arguments it runs every check; else the checks named as
# server-checks.mjs lists them (e2e/chat-workflows.mjs, smoke-reactions.mjs).
#
# The API reads its environment (API_ADDR=127.0.0.1:8080, DATABASE_URL, …)
# from the caller; GELABBER_SMOKE_URL is Vite on 127.0.0.1:5174. The
# servers' logs go to $TMPDIR (default /tmp), gelabber-checks-*.log; the
# last lines of each are printed when the three do not answer within
# READY_SECONDS (default 120).
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
: "${GELABBER_SMOKE_URL:?the web client the checks open, http://127.0.0.1:5174}"
ready_seconds="${READY_SECONDS:-120}"
logs="${TMPDIR:-/tmp}"
# A null sink as the speakers for Firefox's audio context (GEL-417).
pulseaudio --start --exit-idle-time=-1
pactl load-module module-null-sink sink_name=gelabber-speakers >/dev/null
backend/target/debug/gelabber-api >"$logs/gelabber-checks-api.log" 2>&1 &
api=$!
# Native ICE needs an address that is not loopback, as for the fault runs.
ip="$(ip -4 -o addr show scope global | awk '{print $4}' | cut -d/ -f1 | head -n 1)"
MEDIA_ADDR=127.0.0.1:8081 MEDIA_ICE_BIND="$ip:0" MEDIA_ADVERTISED_IP="$ip" \
  backend/target/debug/gelabber-media >"$logs/gelabber-checks-media.log" 2>&1 &
media=$!
(cd web && exec node node_modules/vite/bin/vite.js --host 127.0.0.1 --port 5174 --strictPort) \
  >"$logs/gelabber-checks-vite.log" 2>&1 &
vite=$!
trap 'kill "$api" "$media" "$vite" 2>/dev/null || true' EXIT
deadline=$((SECONDS + ready_seconds))
until curl -fsS http://127.0.0.1:8080/ready >/dev/null \
  && curl -fsS http://127.0.0.1:8081/ready >/dev/null \
  && curl -fsS "$GELABBER_SMOKE_URL/" >/dev/null; do
  if [ "$SECONDS" -ge "$deadline" ]; then
    echo "API, SFU or Vite did not come up within ${ready_seconds}s"
    tail -n 50 "$logs/gelabber-checks-api.log" "$logs/gelabber-checks-media.log" \
      "$logs/gelabber-checks-vite.log"
    exit 1
  fi
  sleep 2
done
if [ "$#" -gt 0 ]; then
  set -- -- "$@"
fi
npm run --prefix web test:e2e-server "$@"
