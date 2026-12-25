#!/bin/bash
# usage: LINUX=folder BLOOD=program HOLD="program that holds others back" series.sh RUN... : one whole measurement of both servers for each RUN,
# with the order turned round each time so that neither always finds the quieter computer. `series.sh history` fills a room with 100,000
# messages, once for each server, and reads it three times. Repeats a part alone with
# LOAD_RUN=NAME run.py SIDE PART...; table.py takes the last line of a run for each part.
# Before each run it waits up to QUIET_WAIT seconds (900) until less than QUIET (9) processes want a core, because the Rust server with its
# databases needs six cores and the Blood server one: a busy computer would slow down one side more than the other.
set -u; cd "$(dirname "$0")"; me="$PWD/$(basename "$0")"
export LOAD_STEPS="5:100,250,500,750,1000;50:25,50,100,250,500,750;500:10,25,50,100,200,400,800"
quiet() { local end=$(($(date +%s) + ${QUIET_WAIT:-900})); while [ $(sysctl -n vm.loadavg | awk '{print int($2)}') -ge ${QUIET:-9} ] && [ $(date +%s) -lt $end ]; do sleep 5; done; }
export LOAD_RUN
if [ "${2:-}" = _held ]; then  # everything in here runs without a pause
  case $1 in
  history) python3 run.py $3 people=1000 run=1 history=100000 many read signin restart run=2 read signin restart run=3 read signin;;
  *) LOAD_RUN=$1; sides="blood rust"; [ $(($1 % 2)) = 0 ] && sides="rust blood"
     case $3 in
     small) for side in $sides; do python3 run.py $side people=6 idle steady; python3 run.py $side people=100 idle steady; done;;
     large) for side in $sides; do python3 run.py $side people=1000 idle steady=50 most why=5:1000 why=500:200 storm; done;;
     esac;;
  esac; exit
fi
for run in "$@"; do
  if [ $run = history ]; then for side in blood rust; do quiet; ${HOLD:-} "$me" history _held $side; done; continue; fi
  for part in small large; do quiet; ${HOLD:-} "$me" $run _held $part; done
done
