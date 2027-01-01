#!/bin/sh
# usage: tools/all.sh : every test of ours. Agents do not run it: tools/land.py does, for everybody who waits.
# Its parts run at the same time on the same files, each with a database of its own, because two `blood` commands in one
# database cancel each other. The databases stay in $GELABBER_STORES (tools/env.sh) and keep the next run short. They take about 15 GB.
# media/mac and host/calls_mac stay out: they reach the system's sound service (see docs/ARCHITECTURE.md).
set -eu
cd "$(dirname "$0")/.."
export GELABBER_LANDING=1; . tools/env.sh
free=$(df -Pk . | awk 'NR==2 {print int($4/1048576)}')
[ "$free" -ge 10 ] || { echo "only $free GB free on this disk, tools/all.sh needs 10: tell the lead"; exit 3; }
mkdir -p .out/all; rm -f .out/all/*
tools/native.sh
tools/trim.sh "$GELABBER_STORES"/*
# Three parts run at the same time, because one takes several GB of memory: nine at once took the whole computer down.
# The third begins only with 30 GB available, because a part grows to 14 GB: on 25 December 2026 less than 5 GB were left.
# GELABBER_PARTS=1 is for a computer or a container with less than 20 GB, as in tools/full.sh.
started=0
# GELABBER_ONCE=1, for a container that goes away afterwards, deletes the database of each part that is done: together they take 16 GB.
# A part with several commands joins them with &&: `set -e` does not work in here.
part() {
    name=$1; shift
    while run=$((started - $(find .out/all -name '*.code' | wc -l))); [ $run -ge "${GELABBER_PARTS:-3}" ] || { [ $run -ge 2 ] && [ "$(python3 tools/bin/blood --available)" -lt 30 ]; }; do sleep 2; done
    started=$((started + 1))
    if [ ! -d "$GELABBER_STORES/$name" ] && [ -d "$GELABBER_STORES/store-main" ]; then
        if [ "$(uname)" = Darwin ]; then cp -c -R "$GELABBER_STORES/store-main" "$GELABBER_STORES/$name"; else cp --reflink=auto -R "$GELABBER_STORES/store-main" "$GELABBER_STORES/$name"; fi
    fi
    ( start=$(date +%s); code=0; "$@" > ".out/all/$name.log" 2>&1 || code=$?; took=$(($(date +%s) - start))
      [ -z "${GELABBER_ONCE:-}" ] || rm -rf "$GELABBER_STORES/$name"
      echo "$code $took" > ".out/all/$name.code" ) &
}
plain() { name=$1; shift; blood --db "$GELABBER_STORES/$name" test --timeout 120 "$@"; }

# One test sends every command there is to a server full of data. It takes a minute on a quiet computer.
server() { tools/as-one.py srv test --timeout 120 '--timeout=srv.app.no command reads a whole table=600' srv; c=$?; [ -z "${GELABBER_ONCE:-}" ] || rm -rf "$GELABBER_STORES/one-srv"; return $c; }
part server server
# Each test here starts a server, which makes its 250 tables and indexes first. That takes 7 s in a plain program and 0.7 s
# with --release, but optimising everything after each change takes longer than it saves: 754 s and not 603 s in a full run.
part edge plain edge edge
# Whole towns of people, a server and their devices.
part town plain town sim
part hosts plain hosts host/net host/dbus host/outside host/system host/faces host/window host/stage host/desk host/lower host/player tools/shot tools/site tools/ride tools/demo
part app plain app app
# What people start. The tests never link the first two, so a function that is missing in C shows only here.
programs() { for p in gelabber host.program tools.ride; do GELABBER_DB="$GELABBER_STORES/programs" tools/build.sh $p.main --dev || return 1; done; }
part programs programs
client() { blood --db "$GELABBER_STORES/client" check && plain client lang view kit tools/progress tools/testkit; }
part client client
# The page in a real browser, with a server inside the page. It takes the optimised build: tools/web-test.sh says why.
web() { GELABBER_DB="$GELABBER_STORES/web" tools/web.sh demo && BROWSERS=chromium tools/web-test.sh; }
# A container has no browser: tools/full.sh runs this part in one that has.
if command -v node > /dev/null; then part web web; else echo "web: left out, there is no node here"; fi
part calls plain calls sfu call opus dsp veil media/wire media/host media/edge media/line media/client media/web media/wasm media/sim/sim_tests.blood media/sim/day_tests.blood host/call third/quic third/h3
# These two run on a clock of their own, so a busy computer only makes them slower.
bad_network="media.sim.five people on a bad network hear and see each other while they come, go and lose rights"
part sim-a blood --db "$GELABBER_STORES/sim-a" test "--timeout=$bad_network=600" media/sim/long_tests.blood --seeds 0:4
part sim-b blood --db "$GELABBER_STORES/sim-b" test "--timeout=$bad_network=600" media/sim/long_tests.blood --seeds 4:4
part deps sh -c 'python3 tools/parts.py && python3 tools/deploy-env.py && BLOOD_DB="$GELABBER_STORES/deps" python3 tools/deps.py'
# mark/ colours 16,000 letters in every language: 42 s in a plain program, 3 s in an optimised one.
rest() {
    plain rest store jobs upload cards push host/gelabber model rights notice &&
        blood --db "$GELABBER_STORES/rest" test --release --timeout 120 mark
}
part rest rest
wait
# The programs and the page from above at a real server. It was broken for hours while everything else passed.
part live tools/live.sh
wait
bad=0
for l in .out/all/*.log; do
    name=$(basename "$l" .log); read -r code seconds < ".out/all/$name.code"
    passed=$(grep '^ok ' "$l" | grep -o 'passed=[0-9]*' | awk -F= '{n += $2} END {if (n) print n " passed"}')
    if [ "$code" = 0 ]; then echo "$name: ${passed:-$(tail -1 "$l")}, ${seconds} s"; else bad=1; echo "$name FAILED"; grep -v '^  pass' "$l" | tail -40; fi
done
exit $bad
