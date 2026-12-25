#!/bin/sh
# usage: tools/update-test.sh OLD_IMAGE : an installation of an older version is brought to `gelabber:latest` and back again, as
# docs/HOSTING.md says under Update and Restore. For the old image: `git archive COMMIT` into a folder and tools/image.sh there, and
# give what it makes another name than gelabber:latest. Needs Node. Leaves nothing behind.
set -eu
old=${1:?usage: tools/update-test.sh OLD_IMAGE}
tools=$(cd "$(dirname "$0")" && pwd); cd "$tools/../deploy"
dir=$(mktemp -d "$HOME/.gelabber-test-XXXXXX"); port=${PORT:-28843}
export COMPOSE_PROJECT_NAME="gelabber-update-$$" COMPOSE_FILE="$PWD/compose.yaml:$PWD/compose.proxy.yaml" COMPOSE_ENV_FILES=/dev/null
export GELABBER_PUBLIC="http://localhost:$port" GELABBER_PORT="127.0.0.1:$port" GELABBER_CALLS_PORT=$((port + 1))
trap 'docker compose down -v --timeout 6 >/dev/null 2>&1 || :; rm -rf "$dir"' EXIT
url=$GELABBER_PUBLIC
fail() { echo "FAILED: $1"; docker compose logs --no-log-prefix server 2>&1 | tail -5; exit 1; }
# expect WHAT WANTED GOT
expect() { case "$3" in $2) echo "ok: $1";; *) fail "$1: wanted $2, got $3";; esac; }
up() { GELABBER_IMAGE=$1 docker compose up -d --wait --wait-timeout 60 --no-build >"$dir/up" 2>&1 || return 1; curl -s -o /dev/null --retry 50 --retry-delay 0 --retry-all-errors "$url/ready"; }
person() { curl -s -c "$dir/$1" -o /dev/null -w '%{http_code}' "$url/api/$2" -d "{\"email\":\"$1@example.org\",\"password\":\"right horse\",\"name\":\"$1\",\"username\":\"$1\"}"; }
token() { awk '$6=="sid"{print $7}' "$dir/$1"; }
in_server() { docker compose exec -T server "$@"; }
# The messages, the people and the file of before, seen by a client of now. What it does itself is written twice and kept once.
used() {
    node "$tools/smoke.mjs" "$port" "$(token till)" "$(token rafi)" "$file" ${1:-} > "$dir/state" 2>&1 || { cat "$dir/state"; fail "what people wrote"; }
    curl -s -b "$dir/rafi" "$url/api/files/$file" | cmp - "$dir/a.png" || fail "the picture is another one"
}

up "$old" || fail "the old server starts"
expect "two people at the old server" "201 201" "$(person till register) $(person rafi register)"
python3 - "$dir/a.png" <<'PY'
import sys,zlib,struct,random
def c(t,d): return struct.pack(">I",len(d))+t+d+struct.pack(">I",zlib.crc32(t+d))
rows=b"".join(b"\0"+random.randbytes(960) for _ in range(320))
open(sys.argv[1],"wb").write(b"\x89PNG\r\n\x1a\n"+c(b"IHDR",struct.pack(">IIBBBBB",320,320,8,2,0,0,0))+c(b"IDAT",zlib.compress(rows))+c(b"IEND",b""))
PY
file=$(curl -s -b "$dir/till" -H 'Content-Type: image/png' --data-binary "@$dir/a.png" "$url/api/files?name=a.png" | python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])')
used; echo "ok: a server, 60 messages and a picture"
expect "a backup before the update" 'ok: *' "$(in_server gelabber backup /backups 2>&1 | tail -1)"

start=$(date +%s); up gelabber:latest || { cat "$dir/up"; fail "the new server starts with the old data"; }
echo "ok: the new server is healthy after $(($(date +%s) - start)) s"
expect "both are still signed in, and their passwords work" "200 200" "$(person till sign-in) $(person rafi sign-in)"
used again; echo "ok: messages, people and the picture are there"

up "$old" && fail "the old server starts with the new data"
expect "the old server refuses the new data and says why" '*written by a newer version*' "$(docker compose logs --no-log-prefix server 2>&1 | grep newer | tail -1)"
up gelabber:latest || fail "the new server after that"
used again; echo "ok: that attempt did no harm"

# Word for word from docs/HOSTING.md, with the name of the backup from the list.
export GELABBER_IMAGE="$old"
docker compose stop >/dev/null 2>&1
name=$(docker compose run --rm --no-deps server sh -c 'ls /backups' 2>/dev/null | tr -d '\r' | grep 'db$' | tail -1)
docker compose run --rm --no-deps server sh -euc "
    rm -rf /data/gelabber.db* /data/files /data/legal
    cp /backups/$name /data/gelabber.db
    cp -R /backups/files /data/files
    [ ! -d /backups/legal ] || cp -R /backups/legal /data/legal" 2>/dev/null
up "$old" || fail "the old server starts with the restored data"
# Whoever signed in after the backup has to do it again.
expect "both sign in again" "200 200" "$(person till sign-in) $(person rafi sign-in)"
used again; echo "ok: back at the old version with the backup from before"
