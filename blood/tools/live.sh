#!/bin/sh
# usage: tools/live.sh [web|desk] [SERVER] : the client at the real server program, `.out/gelabber` if absent; both hosts without a name.
# WINDOW=1 opens the windows of the first desktop person and of the second device on the screen for about 20 seconds. Two people in two real browsers, the account of a third, and two in desktop windows that nobody sees. OUT=folder keeps pictures.
# Build first with `tools/build.sh gelabber.main`, `tools/web.sh` and `tools/build.sh tools.ride.main`. Ends within two minutes on a quiet computer.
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
curl -s -o "$dir/up" --retry 200 --retry-delay 0 --retry-max-time 20 --retry-connrefused http://localhost:$port/ || true
EOF
    cat > "$dir/stop" <<EOF
#!/bin/sh
kill -9 \$(cat "$dir/pid")
EOF
    mkdir "$dir/guests"
    cat > "$dir/guest" <<EOF
#!/bin/sh
exec "$PWD/.out/tools.ride" "http://localhost:$port" "$dir/guests" guest ${WINDOW:+window}
EOF
    mkdir "$dir/friends"
    cat > "$dir/friend" <<EOF
#!/bin/sh
{ "$PWD/.out/tools.ride" "http://localhost:$port" "$dir/friends" friend; echo \$? > "$dir/friends/done"; } > "$dir/friends/log" 2>&1 < /dev/null &
EOF
    cat > "$dir/friend-gone" <<EOF
#!/bin/sh
i=0
while [ ! -s "$dir/friends/done" ] && [ \$i -lt 100 ]; do sleep 0.1; i=\$((i + 1)); done
cat "$dir/friends/log" >&2
[ "\$(cat "$dir/friends/done")" = 0 ]
EOF
    chmod +x "$dir/start" "$dir/stop" "$dir/guest" "$dir/friend" "$dir/friend-gone"
    trap '"$dir/stop" 2>/dev/null || true; rm -rf "$dir"' EXIT
    cp upload/fixtures/film.mp4 "$dir/see.mp4"
    "$dir/start"
    ok=0
    .out/tools.ride "http://localhost:$port" "$dir" ${WINDOW:+window} || ok=1
    if [ -n "${OUT:-}" ]; then for f in picture film post forum call camera sea choose live again gone back failed guests/still guests/watch guests/apart guests/without guests/failed friends/rung friends/failed talk; do [ ! -f "$dir/$f.png" ] || cp "$dir/$f.png" "$OUT/desk-$(basename $f).png"; done; fi
    [ $ok = 0 ] || exit 1
fi
if [ $which != desk ]; then
    [ -d host/web/test/node_modules/playwright-core ] || (cd host/web/test && PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 npm ci --no-audit --no-fund)
    node host/web/test/live.mjs "$server"
    node host/web/test/accounts.mjs "$server"
fi
