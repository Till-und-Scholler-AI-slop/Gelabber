#!/bin/sh
# usage: tools/full.sh [IMAGE] : every test in a fresh Linux container, as before a merge.
# Nothing cached comes in, so no stale object can (anomalyco/blood#2519), and Linux is where the server runs.
set -eu
COPYFILE_DISABLE=1 tar --no-xattrs --exclude .blood --exclude .out --exclude .git -cf - . |
  docker run --rm -i --platform linux/arm64 --name "blood-full-$$" "${1:-blood-linux-desk:0.0.21}" sh -euc '
    tar -xf - 2>/dev/null
    export BLOOD_JOBS=8
    [ ! -f package.lock ] || blood pkg fetch
    tools/native.sh
    blood check
    # What only a Mac has stays out.
    blood test --timeout 120 $(find . -name package.blood -not -path "./.blood/*" -not -path "./media/mac/*" -not -path "./host/calls_mac/*" -not -path "./tools/canary/*" -exec dirname {} +) > /tmp/log || { grep -v "^  pass" /tmp/log | tail -60; exit 1; }
    tail -1 /tmp/log'
