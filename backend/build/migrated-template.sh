#!/bin/bash
# Makes template1 of the Postgres container <name> hold every migration, for
# own-postgres.sh and ci.yml's rust-test. #[sqlx::test] creates a database for
# each test and applies the migrations, and CREATE DATABASE copies template1:
# with the schema in there a test copies it instead of replaying every
# migration. sqlx still compares the checksums and applies what template1
# lacks. Where a migration fails, template1 stays empty and this fails.
# Usage: backend/build/migrated-template.sh <container>
set -euo pipefail
container=${1:?usage: migrated-template.sh <container>}
cd "$(dirname "$0")/../.."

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
sql() { docker exec -i "$container" psql -X -q -v ON_ERROR_STOP=1 -U gelabber "$@" >/dev/null; }
sql -d postgres -c 'CREATE DATABASE migrated'
migrations | sql -d migrated
sql -d postgres -c 'ALTER DATABASE template1 RENAME TO template1_empty' \
  -c 'ALTER DATABASE migrated RENAME TO template1'
