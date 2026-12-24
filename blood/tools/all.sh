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
mkdir -p .out/all; rm -f .out/all/*
tools/native.sh
tools/trim.sh .blood/*
# Nine parts run at the same time, each may take 5 GB of memory. The next one starts when one is done, so the longest are first.
started=0
# A part with several commands joins them with &&: `set -e` does not work in here.
part() {
    name=$1; shift
    while [ $((started - $(find .out/all -name '*.code' | wc -l))) -ge 9 ]; do sleep 1; done
    started=$((started + 1))
    if [ ! -d ".blood/$name" ] && [ -d .blood/store-main ]; then
        if [ "$(uname)" = Darwin ]; then cp -c -R .blood/store-main ".blood/$name"; else cp --reflink=auto -R .blood/store-main ".blood/$name"; fi
    fi
    ( start=$(date +%s); code=0; "$@" > ".out/all/$name.log" 2>&1 || code=$?; echo "$code $(($(date +%s) - start))" > ".out/all/$name.code" ) &
}
plain() { name=$1; shift; blood --db ".blood/$name" test --timeout 120 "$@"; }
# By what is in them and not by their name: some tests stand right below what they test.
files() { grep -rl --include='*.blood' '^test "' "$@" | sort; }

# One test sends every command there is to a server full of data. It takes a minute on a quiet computer.
first="srv/app srv/accounts srv/servers srv/push"
part server-a tools/as-one.py srv:a test --timeout 120 '--timeout=srv.app.no command reads a whole table=600' $(files $first)
part server-b tools/as-one.py srv:b test --timeout 120 $(files srv | grep -v -E "^($(echo $first | tr ' ' '|'))/")
# Each test here starts a server, which makes its 250 tables and indexes first: 7 s in a plain program, 0.7 s in an optimised
# one. So they are --release, which keeps every check of the language: edge/ takes 335 s and not 972 s. A test with a tape
# needs the plain way. The server's own tests are quicker plain (650 s and 960 s), because all of it has to compile.
part edge blood --db .blood/edge test --release --skip-tag tape --timeout 120 $(files edge)
part real blood --db .blood/real test --release --timeout 120 $(files app/real)
# Whole towns of people, a server and their devices.
part town plain town sim
part hosts plain hosts host/net host/dbus host/outside host/system host/window host/stage tools/shot tools/site tools/ride tools/demo
part app tools/as-one.py app test --timeout 120 $(files app | grep -v '^app/real/')
client() { blood --db .blood/client check && plain client lang view kit tools/progress tools/testkit; }
part client client
part calls plain calls sfu call opus dsp veil media/wire media/host media/edge media/line media/client media/web media/wasm media/sim/sim_tests.blood
# These two run on a clock of their own, so a busy computer only makes them slower.
bad_network="media.sim.five people on a bad network hear and see each other while they come, go and lose rights"
part sim-a blood --db .blood/sim-a test "--timeout=$bad_network=600" media/sim/long_tests.blood --seeds 0:4
part sim-b blood --db .blood/sim-b test "--timeout=$bad_network=600" media/sim/long_tests.blood --seeds 4:4
part deps env BLOOD_DB=.blood/deps python3 tools/deps.py
# mark/ colours 16,000 letters in every language: 42 s in a plain program, 3 s in an optimised one.
rest() {
    plain rest store jobs host/gelabber model rights notice &&
        blood --db .blood/rest test --tag tape edge/http_tests.blood &&
        blood --db .blood/rest test --release --timeout 120 mark
}
part rest rest
wait
bad=0
for l in .out/all/*.log; do
    name=$(basename "$l" .log); read -r code seconds < ".out/all/$name.code"
    passed=$(grep '^ok ' "$l" | grep -o 'passed=[0-9]*' | awk -F= '{n += $2} END {if (n) print n " passed"}')
    if [ "$code" = 0 ]; then echo "$name: ${passed:-$(tail -1 "$l")}, ${seconds} s"; else bad=1; echo "$name FAILED"; grep -v '^  pass' "$l" | tail -40; fi
done
exit $bad
