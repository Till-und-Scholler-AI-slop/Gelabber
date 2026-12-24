#!/bin/sh
# usage: tools/full.sh [IMAGE] : every test in a fresh Linux container, as before a merge.
# Nothing cached comes in, so no stale object can (anomalyco/blood#2519), and Linux is where the server runs.
set -eu
COPYFILE_DISABLE=1 tar --no-xattrs --exclude .blood --exclude .out --exclude .git -cf - . |
  docker run --rm -i --memory 6g --platform linux/arm64 --name "blood-full-$$" "${1:-blood-linux-desk:0.0.21}" sh -euc '
    tar -xf - 2>/dev/null
    export BLOOD_JOBS=4
    [ ! -f package.lock ] || blood pkg fetch
    tools/native.sh
    blood check
    # What only a Mac has stays out. In groups, because one run of everything needs more memory than the container gets.
    find . -name package.blood -not -path "./.blood/*" -not -path "./media/mac/*" -not -path "./host/calls_mac/*" -not -path "./tools/canary/*" -exec dirname {} + | sort | xargs -n 12 | while read -r some; do
      blood test $some --timeout 300 > /tmp/log 2>&1 || { grep -v "^  pass" /tmp/log | tail -60; touch /tmp/bad; }
      tail -1 /tmp/log
    done
    [ ! -e /tmp/bad ]'
