#!/usr/bin/env bash
# Docker pulls docker.io images through mirror.gcr.io and falls back to
# Docker Hub when the mirror lacks one: Docker Hub limits and at times
# refuses GitHub's shared runner addresses (GEL-621). Before any
# container starts, since the restart stops them.
set -euo pipefail
config=/etc/docker/daemon.json
current='{}'
if [ -s "$config" ]; then current="$(sudo cat "$config")"; fi
jq '."registry-mirrors" = ["https://mirror.gcr.io"]' <<<"$current" | sudo tee "$config" >/dev/null
sudo systemctl restart docker
docker info --format '{{json .RegistryConfig.Mirrors}}'
