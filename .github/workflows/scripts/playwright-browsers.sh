#!/usr/bin/env bash
# Installs Playwright's browsers for web/ and their system packages, the
# packages through apt-install.sh, which reads only Ubuntu's sources;
# --with-deps would read every source (GEL-404):
#
#   playwright-browsers.sh <browser>...    after npm ci in web/
set -euo pipefail
[ "$#" -gt 0 ] || { echo "usage: playwright-browsers.sh <browser>..." >&2; exit 2; }
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root/web"
# The dry run lists the missing packages indented by two spaces, one per
# line, and then exits 1; any other failure stops here. It simulates
# `apt-get install`, so it also lists installed packages that have a newer
# version. The runner image's package lists are older than the archive
# until apt-install.sh updates them, which reveals such packages (GEL-580):
# a second round installs them, and a third listing that is not empty fails.
for round in 1 2 3; do
  status=0
  listing=$(npx playwright install-deps --dry-run "$@" 2>&1) || status=$?
  [ "$status" -eq 0 ] && break
  if ! grep -q '^Missing system dependencies' <<<"$listing"; then
    printf '%s\n' "$listing" >&2
    exit "$status"
  fi
  mapfile -t deps < <(printf '%s\n' "$listing" | sed -n 's/^  \([^ ]\+\)$/\1/p')
  if [ "$round" -eq 3 ] || [ "${#deps[@]}" -eq 0 ]; then
    printf '%s\n' "$listing"
    exit "$status"
  fi
  echo "System packages for $*: ${deps[*]}"
  "$root/.github/workflows/scripts/apt-install.sh" "${deps[@]}"
done
npx playwright install "$@"
