#!/bin/sh
# usage: tools/all.sh : every test of ours, before a merge. Runs parts at the same time, each in a copy of this
# folder, because two `blood` commands in one store cancel each other. The copies share their blocks with it.
# A test gets 120 s instead of 30, because this Mac runs the suites of many agents at once.
# media/mac and host/calls_mac stay out: they reach the system's sound service (see docs/ARCHITECTURE.md).
set -eu
cd "$(dirname "$0")/.."
. tools/env.sh
blood check; python3 tools/deps.py
calls="sfu call opus dsp media/wire media/host media/edge media/line media/client media/web media/wasm media/sim/sim_tests.blood"
server="store jobs edge edge/client srv host/gelabber model rights mark"
client="lang view kit app host/net host/window host/stage tools/progress tools/shot tools/site tools/ride tools/demo tools/testkit"
top=$(mktemp -d "${TMPDIR:-/tmp}/gelabber-all-XXXXXX"); trap 'rm -rf "$top"' EXIT
part() {
    name=$1; shift
    if [ "$(uname)" = Darwin ]; then cp -c -R . "$top/$name"; else cp --reflink=auto -R . "$top/$name"; fi
    ( cd "$top/$name" && blood test --timeout 120 "$@" > "$top/$name.log" 2>&1; echo $? > "$top/$name.code" ) &
}
part calls $calls
part sim-a media/sim/long_tests.blood --seeds 0:4
part sim-b media/sim/long_tests.blood --seeds 4:4
part server $server
part client $client
wait
bad=0
for l in "$top"/*.log; do
    name=$(basename "$l" .log)
    if [ "$(cat "$top/$name.code")" = 0 ]; then echo "$name: $(tail -1 "$l")"; else bad=1; echo "$name FAILED"; grep -v '^  pass' "$l" | tail -40; fi
done
exit $bad
