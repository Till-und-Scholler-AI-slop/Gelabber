#!/bin/sh
# Observability stack only: a login role for postgres-exporter that may read
# PostgreSQL's statistics (pg_monitor) and no table. Idempotent: every start
# re-applies the password from .env; data stays untouched.
set -eu

role=gelabber_monitor
if [ "${#POSTGRES_MONITOR_PASSWORD}" -lt 8 ]; then
  echo "POSTGRES_MONITOR_PASSWORD must have at least 8 characters (openssl rand -hex 24)." >&2
  exit 1
fi
if [ "$POSTGRES_MONITOR_PASSWORD" = "${PGPASSWORD:-}" ]; then
  echo "POSTGRES_MONITOR_PASSWORD must differ from POSTGRES_PASSWORD." >&2
  exit 1
fi

# \getenv, not -v: the password stays out of the process arguments.
psql -v ON_ERROR_STOP=1 -q <<SQL
\getenv monitor_password POSTGRES_MONITOR_PASSWORD
SET client_min_messages = warning;
SELECT 'CREATE ROLE $role' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '$role') \gexec
ALTER ROLE $role WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD :'monitor_password';
GRANT pg_monitor TO $role;
SQL
echo "PostgreSQL role $role may read statistics only."
