#!/bin/sh
# Observability stack only: writes the bearer token Prometheus needs for
# MinIO's bucket metrics. MinIO's API is public (presigned uploads), so its
# metrics stay behind a token. mc signs the token with the root key; MinIO
# accepts it for the metrics endpoints only. Runs on every start, so a
# changed MINIO_ROOT_PASSWORD gets a new token.
set -eu

export MC_CONFIG_DIR=/tmp/mc
mc --quiet alias set local "${MINIO_INIT_ENDPOINT:-http://minio:9000}" \
  "${MINIO_ROOT_USER:?}" "${MINIO_ROOT_PASSWORD:?}" >/dev/null
token=$(mc --quiet admin prometheus generate local bucket --json |
  sed -n 's/.*"bearerToken":"\([^"]*\)".*/\1/p')
test -n "$token"
# Prometheus runs as nobody and reads the file on every scrape.
umask 022
printf '%s' "$token" > /token/minio.tmp
mv /token/minio.tmp /token/minio
echo "Prometheus token for MinIO bucket metrics written."
