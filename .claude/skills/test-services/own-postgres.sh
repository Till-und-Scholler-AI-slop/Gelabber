#!/bin/bash
# Runs a command against a Postgres server of its own, with Redis and MinIO
# from services.sh, and removes the server afterwards. Test runs in parallel
# worktrees must not share a server: #[sqlx::test] names each test's
# database after the test's path, so a second run drops the first one's.
# Usage: .claude/skills/test-services/own-postgres.sh <command> [args...]
set -euo pipefail
script=$(realpath "$0")
cd "$(dirname "$script")/../../.."

# A session started before its user joined the docker group reaches Docker
# through sg; the command then runs inside it too (run-native-ci.sh uses Docker).
if ! docker info >/dev/null 2>&1 && sg docker -c 'docker info' >/dev/null 2>&1; then
  exec sg docker -c "$(printf '%q ' "$script" "$@")"
fi

# The image of the deployment, as in CI.
image=$(grep -o 'image: postgres:[^ ]*' deploy/compose/compose.yaml | head -1)
image=${image#image: }
name=gelabber-test-postgres-$$-$RANDOM
docker run -d --rm --name "$name" -p 127.0.0.1::5432 --tmpfs /var/lib/postgresql \
  -e POSTGRES_USER=gelabber -e POSTGRES_PASSWORD=gelabber -e POSTGRES_DB=gelabber \
  "$image" -c fsync=off -c synchronous_commit=off -c full_page_writes=off -c max_connections=200 >/dev/null
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
# Over TCP: the image's first start initialises the database through a
# server that listens on its socket only, then restarts it.
for attempt in $(seq 300); do
  docker exec "$name" pg_isready -q -h 127.0.0.1 -U gelabber -d gelabber && break
  if [ "$attempt" = 300 ]; then echo "Postgres did not start" >&2; exit 1; fi
  sleep 0.2
done
port=$(docker port "$name" 5432/tcp | head -1)

# One run at a time starts the shared ones, or two would replace each other's MinIO.
vars=$(SERVICES_WITHOUT_POSTGRES=1 flock -o "${XDG_RUNTIME_DIR:-/tmp}/gelabber-test-services.lock" \
  .claude/skills/test-services/services.sh)
eval "$vars"
export DATABASE_URL="postgres://gelabber:gelabber@$port/gelabber"
"$@"
