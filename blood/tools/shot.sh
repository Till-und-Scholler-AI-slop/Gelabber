#!/bin/sh
# usage: tools/shot.sh OUT SCENE... : pictures of example screens in the browser and in the desktop window,
# wide and phone, dark and light, without a server. `all` stands for every scene of app/play/scenes.blood.
# Build first with `tools/web.sh demo` and `tools/build.sh tools.shot.main`.
set -eu
out=${1:?usage: tools/shot.sh OUT SCENE...}; shift
mkdir -p "$out"; out=$(cd "$out" && pwd)
cd "$(dirname "$0")/.."
if [ "${1:-}" = all ]; then
  set -- $(sed -n '/^pub const SCENES/,/^]/p' app/play/scenes.blood | grep -o '"[a-z-]*"' | tr -d '"')
fi
.out/tools.shot "$out" "$@" & desk=$!
(cd host/web/test && node shot.mjs "$out" "$@") & web=$!
bad=0
wait $desk || bad=1
wait $web || bad=1
exit $bad
