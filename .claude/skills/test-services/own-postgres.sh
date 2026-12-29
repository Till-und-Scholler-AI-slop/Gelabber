#!/bin/bash
# Runs a command against a Postgres and a Redis server of its own, with MinIO
# from services.sh, and removes both servers afterwards. Test runs in parallel
# worktrees must not share Postgres: #[sqlx::test] names each test's
# database after the test's path, so a second run drops the first one's.
# Nor Redis: the keys of every run stay there, until reading them all takes
# longer than a test's voice seats live (GEL-682).
# Usage: .claude/skills/test-services/own-postgres.sh <command> [args...]
set -euo pipefail
script=$(realpath "$0")
cd "$(dirname "$script")/../../.."

# A session started before its user joined the docker group reaches Docker
# through sg; the command then runs inside it too (run-native-ci.sh uses Docker).
if ! docker info >/dev/null 2>&1 && sg docker -c 'docker info' >/dev/null 2>&1; then
  exec sg docker -c "$(printf '%q ' "$script" "$@")"
fi

# The images of the deployment, as in CI.
image_of() { sed -n "s/^ *image: \($1:[^ ]*\).*/\1/p" deploy/compose/compose.yaml | head -1; }
run=$$-$RANDOM
name=gelabber-test-postgres-$run
redis=gelabber-test-redis-$run
trap 'docker rm -f "$name" "$redis" >/dev/null 2>&1 || true' EXIT
docker run -d --rm --name "$redis" -p 127.0.0.1::6379 \
  "$(image_of redis)" redis-server --save "" --appendonly no >/dev/null
docker run -d --rm --name "$name" -p 127.0.0.1::5432 --tmpfs /var/lib/postgresql \
  -e POSTGRES_USER=gelabber -e POSTGRES_PASSWORD=gelabber -e POSTGRES_DB=gelabber \
  "$(image_of postgres)" -c fsync=off -c synchronous_commit=off -c full_page_writes=off -c max_connections=200 >/dev/null
# Over TCP: the image's first start initialises the database through a
# server that listens on its socket only, then restarts it.
for attempt in $(seq 300); do
  docker exec "$name" pg_isready -q -h 127.0.0.1 -U gelabber -d gelabber && break
  if [ "$attempt" = 300 ]; then echo "Postgres did not start" >&2; exit 1; fi
  sleep 0.2
done
for attempt in $(seq 300); do
  docker exec "$redis" redis-cli ping >/dev/null 2>&1 && break
  if [ "$attempt" = 300 ]; then echo "Redis did not start" >&2; exit 1; fi
  sleep 0.2
done

# #[sqlx::test] creates a database for each test and applies the migrations.
# CREATE DATABASE copies template1, so with the schema in there a test copies
# it in some 50 ms instead of replaying every migration in some 550 ms. sqlx
# still compares the checksums and applies what template1 lacks. Where a
# migration fails here, template1 stays empty and the tests report it.
migrations() {
  local checksum file name
  echo 'CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY, description TEXT NOT NULL,
    installed_on TIMESTAMPTZ NOT NULL DEFAULT now(), success BOOLEAN NOT NULL,
    checksum BYTEA NOT NULL, execution_time BIGINT NOT NULL);'
  { sha384sum backend/api/migrations/*.sql 2>/dev/null || shasum -a 384 backend/api/migrations/*.sql; } |
  while read -r checksum file; do
    cat "$file"
    name=${file##*/} name=${name%.sql}
    printf "\n;INSERT INTO _sqlx_migrations VALUES (%d, '%s', now(), true, '\\\\x%s', 0);\n" \
      "$((10#${name%%_*}))" "$(x=${name#*_}; echo "${x//_/ }")" "$checksum"
  done
}
sql() { docker exec -i "$name" psql -X -q -v ON_ERROR_STOP=1 -U gelabber "$@" >/dev/null; }
if sql -d postgres -c 'CREATE DATABASE migrated' && migrations | sql -d migrated; then
  sql -d postgres -c 'ALTER DATABASE template1 RENAME TO template1_empty' \
    -c 'ALTER DATABASE migrated RENAME TO template1'
else
  echo "own-postgres.sh: the migrations failed, so each test applies them itself" >&2
fi

postgres_address=$(docker port "$name" 5432/tcp | head -1)
redis_address=$(docker port "$redis" 6379/tcp | head -1)

# One run at a time starts the shared MinIO, or two would replace each other's.
vars=$(SERVICES_MINIO_ONLY=1 flock -o "${XDG_RUNTIME_DIR:-/tmp}/gelabber-test-services.lock" \
  .claude/skills/test-services/services.sh)
eval "$vars"
export DATABASE_URL="postgres://gelabber:gelabber@$postgres_address/gelabber"
export REDIS_URL="redis://$redis_address"
"$@"
