#!/bin/sh
# usage: tools/build.sh ENTRY [flags of `blood build`] : the only way we build a program.
# A normal rebuild can link old code (anomalyco/blood#2519, open in 0.0.21); this one plans everything again.
. "$(dirname "$0")/env.sh"
entry=${1:?usage: tools/build.sh ENTRY [flags]}; shift
mkdir -p .out
BLOOD_QUERY_V2_COLD=1 exec blood build "$entry" -o ".out/${entry%%.main}" "$@"
