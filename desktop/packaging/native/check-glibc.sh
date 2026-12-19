#!/usr/bin/env bash
# Checks that Linux programs and libraries run on glibc 2.31 (desktop/README.md):
#
#   check-glibc.sh <file>...
#
# Names each symbol a file takes from a newer glibc and fails.
set -euo pipefail
: "${1:?usage: check-glibc.sh <file>...}"
oldest=2.31
status=0
for file in "$@"; do
  symbols="$(readelf -W --dyn-syms "$file")"
  newer="$(awk -v oldest="$oldest" '
    BEGIN { split(oldest, want, ".") }
    match($0, /@GLIBC_[0-9.]+/) {
      split(substr($0, RSTART + 7, RLENGTH - 7), have, ".")
      if (have[1] + 0 > want[1] + 0 || (have[1] + 0 == want[1] + 0 && have[2] + 0 > want[2] + 0)) print "  " $8
    }' <<<"$symbols")"
  if [ -n "$newer" ]; then
    printf '%s needs a glibc newer than %s:\n%s\n' "$file" "$oldest" "$newer" >&2
    status=1
  fi
done
exit "$status"
