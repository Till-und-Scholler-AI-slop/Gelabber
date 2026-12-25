#!/bin/sh
# usage: tools/deploy-test.sh : runs the image `gelabber:latest` with our Compose file under a name of its own and
# uses it as deploy/ and docs/HOSTING.md say: HTTPS, health, a crash, both kinds of backup, both restores.
# Needs Docker and the image (tools/image.sh). Without age on this computer it takes the one of an image of its own.
# Leaves nothing behind but that image, `blood-age`.
set -eu
cd "$(dirname "$0")/../deploy"
# In your home, because Docker in a virtual machine sees no other folder.
dir=$(mktemp -d "$HOME/.gelabber-test-XXXXXX"); port=${PORT:-28443}
cat > "$dir/ports.yaml" <<YAML
services:
  caddy:
    ports: !override ["127.0.0.1:$port:$port"]
YAML
export COMPOSE_PROJECT_NAME="gelabber-test-$$" COMPOSE_FILE="$PWD/compose.yaml:$dir/ports.yaml" COMPOSE_ENV_FILES=/dev/null
export GELABBER_PUBLIC="https://localhost:$port" GELABBER_OPERATORS=till@example.org GELABBER_MAIL=folder:/data/mail GELABBER_CALLS_PORT=$((port + 1))
trap 'docker compose down -v --timeout 6 >/dev/null 2>&1 || :; rm -rf "$dir"' EXIT
if ! command -v age-keygen >/dev/null; then
    docker image inspect blood-age >/dev/null 2>&1 || printf 'FROM alpine:3.25\nRUN apk add --no-cache age\n' | docker build -q -t blood-age - >/dev/null
    mkdir "$dir/bin"
    for tool in age age-keygen; do
        printf '#!/bin/sh\nexec docker run --rm -i --network none --memory 256m --user "%s" -v "%s:%s" blood-age %s "$@"\n' "$(id -u):$(id -g)" "$dir" "$dir" $tool > "$dir/bin/$tool"
        chmod +x "$dir/bin/$tool"
    done
    PATH="$dir/bin:$PATH"
fi
url=$GELABBER_PUBLIC
get() { curl -sk --max-time 10 "$@"; }
# expect WHAT WANTED GOT
expect() { case "$3" in $2) echo "ok: $1";; *) echo "FAILED: $1: wanted $2, got $3"; docker compose logs server | tail -20; exit 1;; esac; }
up() {
    docker compose up -d --wait --wait-timeout 60 --no-build >"$dir/up" 2>&1 || expect "it starts" yes "$(tail -3 "$dir/up")"
    # A Mac needs a moment until it hands the port on.
    for _ in $(seq 50); do get -o /dev/null "$url/ready" && return; sleep 0.1; done
    expect "the port answers" yes no
}
sign_in() { get -o /dev/null -w '%{http_code}' "$url/api/sign-in" -d '{"email":"till@example.org","password":"right horse"}'; }
shell() { docker compose run --rm --no-deps -T server "$@"; }
# In a folder of our own, so that each restore starts from nothing.
empty() { docker compose down --timeout 6 >/dev/null 2>&1; docker volume rm "${COMPOSE_PROJECT_NAME}_data" >/dev/null; }

up; echo "ok: one command starts it, healthy"
expect "HTTPS through Caddy" '*<title>*' "$(get "$url/")"
expect "HTTPS stays HTTPS" '*max-age=31536000*' "$(get -D - -o /dev/null "$url/" | grep -i strict-transport)"
expect "the demo is in the image" 200 "$(get -o /dev/null -w '%{http_code}' "$url/demo/index.html")"
expect "the numbers stay inside" 404 "$(get -o /dev/null -w '%{http_code}' "$url/metrics")"
expect "calls have a port of their own" "127.0.0.1:$((port + 1))" "$(docker compose port --protocol udp server $((port + 1)))"
expect "register" 202 "$(get -o /dev/null -w '%{http_code}' "$url/api/register" -d '{"email":"till@example.org","password":"right horse","name":"Till","username":"till"}')"
# The mail is a file here. Its text is one line of base64 after the other, below the first empty line.
letter() { docker compose exec -T server sh -c 'cat /data/mail/*.eml' 2>/dev/null | tr -d '\r' | sed '1,/^$/d' | base64 -d 2>/dev/null || :; }
for _ in $(seq 50); do link=$(letter | sed -n 's/.*verify-email#\([A-Za-z0-9_-]*\).*/\1/p'); [ -z "$link" ] || break; sleep 0.2; done
# Not inside of the $(…) below: the shell of a Mac would take the braces apart.
confirm="{\"Confirm\":{\"link\":\"$link\",\"password\":\"right horse\",\"username\":null}}"
expect "the link in the mail opens the account" 201 "$(get -o /dev/null -w '%{http_code}' "$url/api/door" -d "$confirm")"
expect "the client's own address in the log" '*"path":"/api/register"*' "$(docker compose logs --no-log-prefix server | grep api/register)"
expect "nothing to write to but its folders" '*Read-only*' "$(docker compose exec -T server touch /usr/x 2>&1 || :)"
expect "not root" 1000 "$(docker compose exec -T server id -u | tr -d '\r')"

# From outside: a container's first process cannot be killed from the inside, and `docker kill` counts as a wish.
box=$(docker compose ps -q server)
docker run --rm --pid=host --privileged --user 0 gelabber:latest sh -c "kill -9 $(docker inspect --format '{{.State.Pid}}' "$box")"
for _ in $(seq 50); do [ "$(docker inspect --format '{{.RestartCount}}' "$box")" = 0 ] || break; sleep 0.1; done
expect "Docker starts it again after a crash" 1 "$(docker inspect --format '{{.RestartCount}}' "$box")"
up; expect "with everything that was there" 200 "$(sign_in)"

expect "the first daily backup" 'gelabber-*.db' "$(docker compose exec -T server sh -c 'ls /backups | grep db$ | head -1')"
expect "a backup by command" 'ok: *' "$(docker compose exec -T server gelabber backup /backups 2>&1 | tail -1)"
age-keygen -o "$dir/key" 2>/dev/null; to=$(age-keygen -y "$dir/key")
expect "a wrong recipient stops nothing" '*does not accept*' "$(./backup.sh age1wrong "$dir/out" 2>&1)"
file=$(./backup.sh "$to" "$dir/out")
expect "an encrypted backup" "$dir/out/gelabber-*.tar.age" "$file"
expect "nothing readable left behind" "" "$(ls "$dir/out" | grep -v 'age$'; docker compose exec -T server ls /run/gelabber)"

empty
shell sh -euc 'cp "$(ls /backups/gelabber-*.db | tail -1)" /data/gelabber.db; cp -R /backups/files /data/files'
up; expect "the account is back from the daily backup" 200 "$(sign_in)"

empty
age -d -i "$dir/key" "$file" | shell sh -euc 'tar -xf - -C /data; mv /data/gelabber-*.db /data/gelabber.db'
up; expect "the account is back from the encrypted file" 200 "$(sign_in)"

# Behind the operator's own proxy: no Caddy, and plain HTTP on a port of this machine only.
docker compose down --timeout 6 >/dev/null 2>&1
export COMPOSE_FILE="$PWD/compose.yaml:$PWD/compose.proxy.yaml" GELABBER_PORT="127.0.0.1:$port"
url=http://localhost:$port; up
expect "without our Caddy" server "$(docker compose ps --services)"
expect "a proxy finds the server" 200 "$(get -o /dev/null -w '%{http_code}' -H "Host: localhost:$port" -H 'X-Forwarded-For: 203.0.113.9' "$url/health")"

# The dashboard, and numbers in it.
export COMPOSE_FILE="$COMPOSE_FILE:$PWD/compose.monitoring.yaml"
expect "no dashboard without a password" '*GELABBER_GRAFANA_PASSWORD*' "$(docker compose config 2>&1 >/dev/null || :)"
export GELABBER_GRAFANA_PASSWORD=pw GELABBER_GRAFANA_PORT="127.0.0.1:$((port + 1))"; up
numbers() { docker compose exec -T prometheus wget -qO- "http://localhost:9090/api/v1/query?query=$1" 2>/dev/null || :; }
for n in gelabber_people gelabber_calls gelabber_call_people gelabber_call_sent_bytes_total gelabber_database_bytes gelabber_uploads_bytes gelabber_http_requests_total node_memory_MemTotal_bytes node_filesystem_avail_bytes; do
    # Prometheus asks the server and the machine each at a time of its own.
    for _ in $(seq 60); do case "$(numbers $n)" in *'"value":['*) break;; esac; sleep 1; done
    expect "Prometheus has $n" '*"value":[[]*' "$(numbers $n)"
done
for _ in $(seq 60); do get -o /dev/null "http://127.0.0.1:$((port + 1))/api/health" && break; sleep 1; done
expect "whoever reaches Grafana sees the dashboard" '*"title":"Gelabber"*' "$(get "http://127.0.0.1:$((port + 1))/api/dashboards/uid/gelabber")"

docker compose stop --timeout 15 server >/dev/null 2>&1
expect "it says goodbye when it is stopped" '*stopped*' "$(docker compose logs --no-log-prefix server | tail -1)"
