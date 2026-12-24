#!/bin/sh
# usage: tools/smoke.sh : builds the server, starts the real program on a free port with an empty folder and
# uses it as a person does, with curl and a WebSocket client. Ends within a minute, leaves nothing behind.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd); cd "$root"
tools/build.sh gelabber.main >/dev/null
dir=$(mktemp -d); pid=
trap '[ -z "$pid" ] || kill -9 "$pid" 2>/dev/null || :; rm -rf "$dir"' EXIT
port=$(python3 -c 'import random,socket
while True:
    p=random.randrange(20001,49000); s=socket.socket()
    try: s.bind(("127.0.0.1",p)); print(p); break
    except OSError: pass')
mkdir "$dir/web"; echo '<!doctype html><title>Gelabber</title>' > "$dir/web/index.html"
export GELABBER_ADDRESS=127.0.0.1:$port GELABBER_DATA="$dir/data" GELABBER_WEB="$dir/web"
url=http://localhost:$port

fail() { echo "FAILED: $1"; cat "$dir/log"; exit 1; }
start() {
    .out/gelabber >>"$dir/lines" 2>>"$dir/log" & pid=$!
    for _ in $(seq 100); do curl -s -o /dev/null "$url/" && return; sleep 0.05; done
    fail "the server does not start"
}
stop() {
    kill -TERM "$pid"; code=0; wait "$pid" || code=$?; pid=
    [ "$code" = 0 ] || fail "the server ended with $code"
}
# expect WHAT WANTED GOT
expect() { case "$3" in $2) echo "ok: $1";; *) fail "$1: wanted $2, got $3";; esac; }
register() { curl -s -c "$dir/$2" -w ' %{http_code}' "$url/api/register" -d "{\"email\":\"$1@example.org\",\"password\":\"right horse\",\"name\":\"$1\",\"username\":\"$1\"}"; }
token() { awk '$6=="sid"{print $7}' "$dir/$1"; }

start
expect "the web client's page" '<!doctype html>*' "$(curl -s "$url/servers/1")"
expect "health" '{"status":"ok"}' "$(curl -s "$url/health")"
expect "ready" '{"status":"ready"*' "$(curl -s "$url/ready")"
expect "the numbers" 'gelabber_http_requests_total{method="GET",status="200"} *' "$(curl -s "$url/metrics" | grep GET.*200)"
expect "not through a proxy" 404 "$(curl -s -o /dev/null -w '%{http_code}' -H 'X-Forwarded-For: 203.0.113.9' "$url/metrics")"
expect "register" '{"In":{"id":*}} 201' "$(register till till)"
expect "register a second person" '{"In":{"id":*}} 201' "$(register rafi rafi)"
expect "a taken name" '*"Taken"* 409' "$(register till nobody)"
expect "sign in" '{"In":{"id":*}} 200' "$(curl -s -w ' %{http_code}' "$url/api/sign-in" -d '{"email":"till@example.org","password":"right horse"}')"
expect "a wrong password" '*"Wrong"* 401' "$(curl -s -w ' %{http_code}' "$url/api/sign-in" -d '{"email":"till@example.org","password":"wrong horse"}')"
expect "another site" '*403' "$(curl -s -b "$dir/till" -H 'Origin: https://evil.example' -w ' %{http_code}' "$url/api/sign-out" -d '')"

# A picture of its own making: 300 KB, so that it travels in many pieces.
python3 - "$dir/a.png" <<'PY'
import sys,zlib,struct,random
def c(t,d): return struct.pack(">I",len(d))+t+d+struct.pack(">I",zlib.crc32(t+d))
rows=b"".join(b"\0"+random.randbytes(960) for _ in range(320))
open(sys.argv[1],"wb").write(b"\x89PNG\r\n\x1a\n"+c(b"IHDR",struct.pack(">IIBBBBB",320,320,8,2,0,0,0))+c(b"IDAT",zlib.compress(rows))+c(b"IEND",b""))
PY
up=$(curl -s -b "$dir/till" -H 'Content-Type: image/png' --data-binary "@$dir/a.png" "$url/api/files?name=a.png")
expect "upload" '{"id":*"mime":"image/png"*"width":320,"height":320,*}' "$up"
file=$(echo "$up" | python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])')
curl -s -b "$dir/till" "$url/api/files/$file" | cmp - "$dir/a.png" && echo "ok: download"
curl -s -b "$dir/till" -r 1000-1999 "$url/api/files/$file" | cmp - "$(tail -c +1001 "$dir/a.png" | head -c 1000 > "$dir/part"; echo "$dir/part")" && echo "ok: a part of it"
expect "not for others yet" 404 "$(curl -s -o /dev/null -b "$dir/rafi" -w '%{http_code}' "$url/api/files/$file")"

node tools/smoke.mjs "$port" "$(token till)" "$(token rafi)" "$file" > "$dir/state" || fail "the live connection"
cat "$dir/state"
expect "now for others too" 200 "$(curl -s -o /dev/null -b "$dir/rafi" -w '%{http_code}' "$url/api/files/$file")"

expect "a line in the log for each request" '{"time":*"path":"/api/files/*' "$(grep /api/files/ "$dir/lines" | tail -1)"
expect "a wrong setting" 'GELABBER_LOG: *' "$(GELABBER_LOG=loud .out/gelabber 2>&1 || :)"
expect "a second server on the same folder" '*another server uses*' "$(GELABBER_ADDRESS=127.0.0.1:0 .out/gelabber 2>&1 || :)"
expect "backup" 'ok: *' "$(.out/gelabber backup "$dir/backup" 2>&1)"
stop; echo "ok: SIGTERM ends it with 0"
expect "backup without a server" 'no server uses*' "$(.out/gelabber backup "$dir/backup" 2>&1 || :)"

start; echo "ok: starts again"
node tools/smoke.mjs "$port" "$(token till)" "$(token rafi)" "$file" again || fail "after the restart"
stop

# The backup is a data folder of its own.
mkdir "$dir/data2"; cp "$dir"/backup/gelabber-*.db "$dir/data2/gelabber.db"; cp -R "$dir/backup/files" "$dir/data2/files"
GELABBER_DATA="$dir/data2"; start
node tools/smoke.mjs "$port" "$(token till)" "$(token rafi)" "$file" again || fail "from the backup"
curl -s -b "$dir/rafi" "$url/api/files/$file" | cmp - "$dir/a.png" && echo "ok: the backup has the file"
stop
grep -v listening "$dir/log" | sort | uniq -c
