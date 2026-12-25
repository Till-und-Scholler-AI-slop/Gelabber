#!/bin/sh
# usage: tools/gate.sh PACKAGE_DIR... : the finish gate of one agent, from the workspace root
set -eu
. "$(dirname "$0")/env.sh"
[ $# -gt 0 ] || { echo "usage: tools/gate.sh PACKAGE_DIR..."; exit 2; }
blood check                                   # all packages: a changed signature breaks callers elsewhere
python3 "$(dirname "$0")/deps.py"
blood lint "$@"                               # warnings fail, advice does not
log=$(mktemp); trap 'rm -f "$log"' EXIT
run() { blood test "$@" > "$log" 2>&1 || { grep -v '^  pass' "$log" | tail -60; exit 1; }; tail -1 "$log"; }
# A whole call takes 10 s per seed. One seed here, eight in tools/all.sh.
rest=; for p in "$@"; do case $p in
    media/sim|media/sim/|media) run media/sim/long_tests.blood --seeds 0:1; rest="$rest media/sim/sim_tests.blood media/sim/day_tests.blood";;
    *) rest="$rest $p";;
esac; done
[ -z "$rest" ] || run $rest
