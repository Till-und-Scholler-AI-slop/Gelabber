#!/bin/sh
# usage: tools/image.sh [flags of `docker build`] : builds the image `gelabber:latest` from this folder, as `docker compose build` in deploy/
# does. Docker without buildx, as with colima, ignores deploy/Dockerfile.dockerignore and would send it gigabytes.
set -eu
cd "$(dirname "$0")/../.."
flags=; [ "$(uname)" != Darwin ] || flags="--no-xattrs --no-mac-metadata"
COPYFILE_DISABLE=1 tar c $flags --exclude blood/.blood --exclude blood/.out --exclude blood/docs --exclude node_modules --exclude .env blood web/src/fonts web/public/icons web/public/inter-license.txt web/public/audio/*-LICENSE.txt web/public/video/*-LICENSE.txt |
    docker build -t gelabber:latest -f blood/deploy/Dockerfile "$@" -
