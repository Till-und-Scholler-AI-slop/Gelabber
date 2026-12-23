#!/bin/sh
# usage: tools/live.sh [SERVER] : two people in two real browsers at the real server program, `.out/gelabber` if absent.
# Build first with `tools/build.sh gelabber.main` and `tools/web.sh`. Ends within a minute; OUT=folder keeps pictures.
set -eu
cd "$(dirname "$0")/.."
exec node host/web/test/live.mjs "$(realpath "${1:-.out/gelabber}")"
