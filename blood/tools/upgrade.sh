#!/bin/sh
# usage: tools/upgrade.sh VERSION : moves the pin on a branch of its own and shows what broke and what got fixed.
# It never changes the machine's default toolchain; the other worktrees keep their own pin until they merge.
set -eu
ver=${1:?usage: tools/upgrade.sh VERSION, e.g. 0.0.24}
. "$(dirname "$0")/env.sh"
step() { printf '\n== %s\n' "$*"; }
step "install $ver next to the others";        blood toolchain install "$ver"
step "read what changed";                      gh release view "v$ver" -R anomalyco/blood --json body --jq .body | sed -n '/^## Changes/,/^---/p'
step "pin";                                    blood toolchain use "$ver"; blood --version
step "lock the first-party packages of $ver";  [ ! -f package.lock ] || blood pkg update
step "check (cold: the store is rebuilt)";     blood check
step "tests on this machine";                  blood test > .out/upgrade.log 2>&1 && tail -1 .out/upgrade.log || { grep -v '^  pass' .out/upgrade.log | tail -60; exit 1; }
step "compiler bugs we work around: fail = still there, pass or refused = the workaround can go"
( cd tools/canary && export BLOOD_DB="$GELABBER_STORES/canary" && blood toolchain use "$ver" >/dev/null && blood test 2>&1 | grep -E '^canary|^  (pass|fail)|^refused|listed=' | cut -c1-140 ) || true
step "stale objects, issue 2519";              d=$(mktemp -d); "$(dirname "$0")/stale-objects.sh" "$d/w" "$ver" && echo "fixed: build.sh can drop BLOOD_QUERY_V2_COLD" || echo "still there: keep tools/build.sh as it is"
step "next: tools/full.sh with an image of $ver, commit workspace.blood + package.lock, then every worktree merges it"
