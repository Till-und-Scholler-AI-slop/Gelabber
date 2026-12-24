#!/bin/sh
# usage: tools/all.sh : every test of ours. Agents do not run it: tools/land.py does, for everybody who waits.
# Its parts run at the same time on the same files, each with a database of its own, because two `blood` commands in one
# database cancel each other. The databases stay in .blood/ and keep the next run short. They take about 15 GB.
# media/mac and host/calls_mac stay out: they reach the system's sound service (see docs/ARCHITECTURE.md).
set -eu
cd "$(dirname "$0")/.."
export GELABBER_LANDING=1; . tools/env.sh
free=$(df -Pk . | awk 'NR==2 {print int($4/1048576)}')
[ "$free" -ge 10 ] || { echo "only $free GB free on this disk, tools/all.sh needs 10: tell the lead"; exit 3; }
calls="sfu call opus dsp veil media/wire media/host media/edge media/line media/client media/web media/wasm media/sim/sim_tests.blood"
edge="store jobs $(ls edge/*_tests.blood | grep -v /edge_tests) edge/client host/gelabber model rights mark notice"
client="lang view kit app tools/progress tools/testkit"
hosts="host/net host/dbus host/outside host/system host/window host/stage tools/shot tools/site tools/ride tools/demo"
mkdir -p .out/all; rm -f .out/all/*
tools/native.sh
tools/trim.sh .blood/*
part() {
    name=$1; shift
    if [ ! -d ".blood/$name" ] && [ -d .blood/store-main ]; then
        if [ "$(uname)" = Darwin ]; then cp -c -R .blood/store-main ".blood/$name"; else cp --reflink=auto -R .blood/store-main ".blood/$name"; fi
    fi
    ( start=$(date +%s); code=0; "$@" > ".out/all/$name.log" 2>&1 || code=$?; echo "$code $(($(date +%s) - start))" > ".out/all/$name.code" ) &
}
client_part() { blood --db .blood/client check && blood --db .blood/client test --timeout 120 $client; }
part deps env BLOOD_DB=.blood/deps python3 tools/deps.py
part calls blood --db .blood/calls test --timeout 120 $calls
# These two run on a clock of their own, so a busy computer only makes them slower.
bad_network="media.sim.five people on a bad network hear and see each other while they come, go and lose rights"
part sim-a blood --db .blood/sim-a test "--timeout=$bad_network=600" media/sim/long_tests.blood --seeds 0:4
part sim-b blood --db .blood/sim-b test "--timeout=$bad_network=600" media/sim/long_tests.blood --seeds 4:4
# One test sends every command there is to a server full of data. It takes a minute on a quiet computer.
part server tools/as-one.py srv test --timeout 120 '--timeout=srv.app.no command reads a whole table=600' srv
part edge blood --db .blood/edge test --timeout 120 $edge
# Tests at real sockets run one after the other, so the longest have a part of their own.
part restarts blood --db .blood/restarts test --timeout 120 edge/edge_tests.blood
part client client_part
part hosts blood --db .blood/hosts test --timeout 120 $hosts
# Whole towns of people, a server and their devices.
part town blood --db .blood/town test --timeout 120 sim
wait
bad=0
for l in .out/all/*.log; do
    name=$(basename "$l" .log); read -r code seconds < ".out/all/$name.code"
    if [ "$code" = 0 ]; then echo "$name: $(tail -1 "$l"), ${seconds} s"; else bad=1; echo "$name FAILED"; grep -v '^  pass' "$l" | tail -40; fi
done
exit $bad
