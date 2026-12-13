#!/usr/bin/env bash
# The PWA smoke of e2e-extended.yml's `pwa-smoke` job: the service worker,
# manifest and install flow against the production nginx with the built
# client, as docs/v0.6-pwa.md describes (`npm run test:pwa-smoke`).
#
#   e2e-pwa-smoke.sh    after `npm ci` in web/
#
# Builds web/, starts the nginx image web/Dockerfile names as the container
# gelabber-pwa-test on 127.0.0.1:4173 with web/'s nginx.conf and storage
# origin script, waits until it answers (READY_SECONDS, default 60; else
# its log and a failure) and runs the smoke. The caller removes the
# container.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
ready_seconds="${READY_SECONDS:-60}"
npm run --prefix web build
image="$(sed -n 's/^FROM \(nginx:[^ ]*\).*/\1/p' web/Dockerfile)"
if [ -z "$image" ]; then
  echo "web/Dockerfile names no nginx image (FROM nginx:…)" >&2
  exit 1
fi
docker run -d --name gelabber-pwa-test -p 127.0.0.1:4173:80 \
  -e MINIO_PUBLIC_ENDPOINT=http://localhost:9000 \
  -v "$PWD/web/dist:/usr/share/nginx/html:ro" \
  -v "$PWD/web/nginx.conf:/etc/nginx/conf.d/default.conf:ro" \
  -v "$PWD/web/docker-entrypoint.d/40-gelabber-storage-origin.sh:/docker-entrypoint.d/40-gelabber-storage-origin.sh:ro" \
  "$image"
deadline=$((SECONDS + ready_seconds))
until curl -fsS http://127.0.0.1:4173/ >/dev/null; do
  if [ "$SECONDS" -ge "$deadline" ]; then
    docker logs gelabber-pwa-test
    exit 1
  fi
  sleep 1
done
npm run --prefix web test:pwa-smoke
