#!/bin/bash
# usage: LINUX=folder BLOOD=program HOLD="program that holds others back" series.sh RUN... : one whole measurement of both servers for each RUN,
# with the order turned round each time so that neither always finds the quieter computer. About 25 minutes a run. Repeats a part alone with
# LOAD_RUN=NAME run.py SIDE PART...; table.py takes the last line of a run for each part.
# Before each run it waits up to QUIET_WAIT seconds (900) until less than QUIET (9) processes want a core, because the Rust server with its
# databases needs six cores and the Blood server one: a busy computer would slow down one side more than the other.
set -u; cd "$(dirname "$0")"
export LOAD_STEPS="5:250,500,750,1000,1500;50:100,250,500,750,1000;500:50,100,200,400,800"
quiet() { local end=$(($(date +%s) + ${QUIET_WAIT:-900})); while [ $(sysctl -n vm.loadavg | awk '{print int($2)}') -ge ${QUIET:-9} ] && [ $(date +%s) -lt $end ]; do sleep 5; done; }
one() { quiet; LOAD_RUN=$run ${HOLD:-} python3 run.py "$@"; }
for run in "$@"; do
  sides="blood rust"; [ $((run % 2)) = 0 ] && sides="rust blood"
  for side in $sides; do one $side people=6 idle steady; one $side people=100 idle steady; done
  for side in $sides; do one $side people=1000 idle steady=50 most why=5:1000 why=500:200; done
  for side in $sides; do one $side people=1000 connect storm history=100000 read signin; done
done
