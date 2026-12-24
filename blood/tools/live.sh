#!/bin/sh
# usage: tools/live.sh [web|desk] [SERVER] : the client at the real server program, `.out/gelabber` if absent; both hosts without a name.
# WINDOW=1 opens the desktop window on the screen for about 20 seconds. Two people in two real browsers, the account of a third, and one in a desktop window that nobody sees. OUT=folder keeps pictures.
# Build first with `tools/build.sh gelabber.main`, `tools/web.sh` and `tools/build.sh tools.ride.main`. Ends within two minutes.
set -eu
cd "$(dirname "$0")/.."
which=all
case "${1:-}" in web|desk) which=$1; shift;; esac
server=$(realpath "${1:-.out/gelabber}")

if [ $which != web ]; then
    dir=$(mktemp -d "${TMPDIR:-/tmp}/gelabber-ride-XXXXXX")
    port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
    cat > "$dir/start" <<EOF
#!/bin/sh
GELABBER_ADDRESS=127.0.0.1:$port GELABBER_DATA="$dir/data" GELABBER_WEB="$PWD/.out/web" "$server" > "$dir/server.log" 2>&1 < /dev/null &
echo \$! > "$dir/pid"
curl -s -o "$dir/up" --retry 50 --retry-delay 0 --retry-max-time 5 --retry-connrefused http://localhost:$port/ || true
EOF
    cat > "$dir/stop" <<EOF
#!/bin/sh
kill -9 \$(cat "$dir/pid")
EOF
    mkdir "$dir/guests"
    cat > "$dir/guest" <<EOF
#!/bin/sh
exec "$PWD/.out/tools.ride" "http://localhost:$port" "$dir/guests" guest
EOF
    chmod +x "$dir/start" "$dir/stop" "$dir/guest"
    trap '"$dir/stop" 2>/dev/null || true; rm -rf "$dir"' EXIT
    "$dir/start"
    ok=0
    .out/tools.ride "http://localhost:$port" "$dir" ${WINDOW:+window} || ok=1
    if [ -n "${OUT:-}" ]; then for f in picture call camera sea choose live gone back failed guests/still guests/watch guests/failed; do [ ! -f "$dir/$f.png" ] || cp "$dir/$f.png" "$OUT/desk-$(basename $f).png"; done; fi
    [ $ok = 0 ] || exit 1
fi
if [ $which != desk ]; then
    [ -d host/web/test/node_modules/playwright-core ] || (cd host/web/test && PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 npm ci --no-audit --no-fund)
    node host/web/test/live.mjs "$server"
    node host/web/test/accounts.mjs "$server"
fi
