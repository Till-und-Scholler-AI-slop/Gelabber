#!/bin/sh
# usage: tools/build.sh ENTRY [flags of `blood build`] : the only way we build a program.
# tools/stale-objects.sh proves for each version of Blood that a rebuild never links old code; it did until 0.0.22.
# GELABBER_QUICK=1 leaves the optimising out, for pictures and tests: a third of the time, half of the work.
. "$(dirname "$0")/env.sh"
entry=${1:?usage: tools/build.sh ENTRY [flags]}; shift
[ -z "${GELABBER_QUICK:-}" ] || set -- --dev "$@"
mkdir -p .out
exec blood build "$entry" -o ".out/${entry%%.main}" "$@"
