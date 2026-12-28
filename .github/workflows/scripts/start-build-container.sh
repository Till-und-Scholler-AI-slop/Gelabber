#!/usr/bin/env bash
# Starts the container that a job's steps build in as root
# (desktop-arch-repo.yml, desktop-flatpak.yml), from an official Docker Hub
# image. A step, not `container:`: the runner pulls that from one registry
# only, and fails the job when it refuses (GEL-757).
#
#   start-build-container.sh <image> [docker run options]
#
# The container is gelabber-build. A step runs in it with
#
#   shell: docker exec -e NAME gelabber-build sh -e {0}
#
# It has the workspace, its working directory, and $RUNNER_TEMP, where the
# runner writes {0}, at the paths they have outside; the files it writes there
# belong to its users. Of the job's variables a step sees only those its -e
# name, never the container itself, and HOME is root's own.
set -euo pipefail
image="${1:?usage: start-build-container.sh <image> [docker run options]}"
shift
"$(dirname "$0")/pull-official-images.sh" "$image"
docker run -d --init --name gelabber-build \
  -v "$GITHUB_WORKSPACE:$GITHUB_WORKSPACE" -v "$RUNNER_TEMP:$RUNNER_TEMP" -w "$GITHUB_WORKSPACE" \
  "$@" "$image" sleep infinity
