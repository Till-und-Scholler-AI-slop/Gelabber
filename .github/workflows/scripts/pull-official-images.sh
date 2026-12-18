#!/usr/bin/env bash
# Pulls official Docker Hub images (postgres, redis, …) while Docker Hub and
# its mirror.gcr.io copy limit GitHub's shared runners (GEL-621). Each image
# comes from the daemon (its registry mirror, then Docker Hub) or else from
# AWS's copy of the official images, and keeps its Docker Hub name.
#
#   pull-official-images.sh postgres:19.0-alpine3.24 redis:8.12.2-alpine
set -euo pipefail

pull() {
  local image=$1 copy="public.ecr.aws/docker/library/$1" attempt
  for attempt in 1 2 3; do
    if docker pull --quiet "$image"; then return 0; fi
    if docker pull --quiet "$copy"; then docker tag "$copy" "$image"; return 0; fi
    sleep $((attempt * 10))
  done
  echo "::error::$image: neither Docker Hub, its mirror nor public.ecr.aws gave it" >&2
  return 1
}

pids=()
for image in "$@"; do
  pull "$image" &
  pids+=("$!")
done
status=0
for pid in "${pids[@]}"; do
  wait "$pid" || status=1
done
exit "$status"
