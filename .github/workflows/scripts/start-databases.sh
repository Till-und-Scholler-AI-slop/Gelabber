#!/usr/bin/env bash
# Starts the Postgres and Redis that deploy/compose/compose.yaml pins on
# 127.0.0.1:5432 and 127.0.0.1:6379 and waits until both answer (the jobs of
# ci.yml and e2e-extended.yml). A step, not `services:`: the runner pulls
# those from one registry only, and fails the job when it refuses (GEL-752).
#
# The containers are gelabber-e2e-postgres and gelabber-e2e-redis.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
image_of() { sed -n "s/^ *image: \($1:[^ ]*\).*/\1/p" "$root/deploy/compose/compose.yaml" | head -1; }
postgres="$(image_of postgres)"
redis="$(image_of redis)"
"$root/.github/workflows/scripts/pull-official-images.sh" "$postgres" "$redis"
# In memory and without waiting for the disk: a test database that outlives
# no run (GEL-583).
docker run -d --name gelabber-e2e-postgres -p 127.0.0.1:5432:5432 --tmpfs /var/lib/postgresql \
  -e POSTGRES_USER=gelabber -e POSTGRES_PASSWORD=gelabber -e POSTGRES_DB=gelabber \
  "$postgres" -c fsync=off -c synchronous_commit=off -c full_page_writes=off
docker run -d --name gelabber-e2e-redis -p 127.0.0.1:6379:6379 "$redis"
# Over TCP: the entrypoint's setup server listens only on its socket.
deadline=$((SECONDS + 120))
until docker exec gelabber-e2e-postgres pg_isready -q -h 127.0.0.1 -U gelabber -d gelabber \
    && docker exec gelabber-e2e-redis redis-cli ping >/dev/null; do
  if [ "$SECONDS" -ge "$deadline" ]; then
    echo "Postgres and Redis were not both ready within 120 s" >&2
    exit 1
  fi
  sleep 0.5
done
