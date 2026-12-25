#!/bin/sh
# usage: tools/image-live.sh [udp|tcp] : the image `gelabber:latest` as somebody runs it for others, with our Compose file, Caddy and
# HTTPS, and host/web/test/live.mjs at it: two people in two browsers, which sit in a container of their own and reach the server
# through the ports of the machine. `tcp` leaves the UDP port shut, as many company networks do, so calls take the way through Caddy.
# MEMORY=512m and CPUS=1 limit the server. OUT=folder keeps pictures and the server's log. Leaves nothing behind.
set -eu
cd "$(dirname "$0")/../deploy"
way=${1:-udp}; port=${PORT:-28643}; udp=$((port + 1)); shut=; link=webtransport
[ "$way" != tcp ] || { shut=1; link=websocket; }
dir=$(mktemp -d)
export COMPOSE_PROJECT_NAME="blood-live-$$" COMPOSE_FILE="$PWD/compose.yaml:$dir/test.yaml" COMPOSE_ENV_FILES=/dev/null
# Caddy makes certificates of its own for names below .internal.
export GELABBER_PUBLIC="https://chat.internal:$port" GELABBER_CALLS_PORT=$udp GELABBER_OPERATORS=till@example.org
cat > "$dir/test.yaml" <<YAML
services:
  server:
    ports: !override [${shut:-"$udp:$udp/udp"}]
    ${MEMORY:+mem_limit: $MEMORY}
    ${MEMORY:+memswap_limit: $MEMORY}
    ${CPUS:+cpus: $CPUS}
  caddy:
    mem_limit: 256m
    ports: !override ["$port:$port"]
YAML
[ -z "$shut" ] || sed -i.bak "s/!override \[1\]/!override []/" "$dir/test.yaml"
trap 'docker compose down -v --timeout 6 >/dev/null 2>&1 || :; rm -rf "$dir"' EXIT
docker compose up -d --wait --wait-timeout 60 --no-build >"$dir/up" 2>&1 || { cat "$dir/up"; docker compose logs server | tail -20; exit 1; }
# Not `host-gateway`: with Docker in a virtual machine that is the computer around it, which hands on no UDP.
machine=$(docker network inspect bridge --format '{{(index .IPAM.Config 0).Gateway}}')
box=$(docker compose ps -q server) bad=0
socket=/var/run/docker.sock
docker run --rm --init --memory 6g --ipc host --name "$COMPOSE_PROJECT_NAME-browsers" --network "${COMPOSE_PROJECT_NAME}_default" --add-host "chat.internal:$machine" \
    -e GELABBER_AT="$GELABBER_PUBLIC" -e GELABBER_BOX="$box" -e GELABBER_LINK=$link -e NODE_TLS_REJECT_UNAUTHORIZED=0 -e NODE_NO_WARNINGS=1 ${OUT:+-e OUT=/pictures -v "$OUT:/pictures"} \
    -v $socket:$socket -v "$(cd .. && pwd):/blood:ro" -w /blood/host/web/test mcr.microsoft.com/playwright:v1.65.1-noble node live.mjs || bad=1
[ -z "${OUT:-}" ] || docker compose logs --no-log-prefix server > "$OUT/server.log" 2>&1
echo "the server needed at most $(docker exec "$box" cat /sys/fs/cgroup/memory.peak 2>/dev/null | awk '{print int($1 / 1048576)}') MB since its last start${MEMORY:+ of $MEMORY}"
docker compose stop --timeout 15 server >/dev/null 2>&1
last=$(docker compose logs --no-log-prefix server | tail -1)
case "$last" in *stopped*) echo "ok: it says goodbye when it is stopped";; *) bad=1; echo "FAILED: the last line is $last";; esac
exit $bad
