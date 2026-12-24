#!/bin/sh
# usage: tools/build.sh ENTRY [flags of `blood build`] : the only way we build a program.
# A normal rebuild can link old code (anomalyco/blood#2519, open in 0.0.22); this one plans everything again.
# GELABBER_QUICK=1 leaves the optimising out, for pictures and tests: a third of the time, half of the work.
. "$(dirname "$0")/env.sh"
entry=${1:?usage: tools/build.sh ENTRY [flags]}; shift
[ -z "${GELABBER_QUICK:-}" ] || set -- --dev "$@"
mkdir -p .out
BLOOD_QUERY_V2_COLD=1 exec blood build "$entry" -o ".out/${entry%%.main}" "$@"
