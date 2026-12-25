#!/bin/sh
# usage: tools/web-test.sh : the DOM script in Chromium, Firefox and WebKit. Build first with `tools/web.sh demo`.
# Not with GELABBER_QUICK=1: that build has functions with 20,000 locals, and the browsers and node need over 20 GB
# to compile them. With the optimised one all three browsers need 4 GB and half the time.
# WebKit draws no frame on a Mac whose screen is asleep. `IN_DOCKER=1` runs all three in Playwright's own image,
# with BLOOD_OUT=folder on another build than the one in .out.
set -eu
cd "$(dirname "$0")/../host/web/test"
[ -d node_modules/playwright-core ] || PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 npm ci --no-audit --no-fund
[ -n "${IN_DOCKER:-}" ] || exec npm test
exec docker run --rm --init --memory 8g --network none --ipc host -e BROWSERS -v "$(cd ../../.. && pwd):/blood:ro" ${BLOOD_OUT:+-v "$BLOOD_OUT:/blood/.out:ro"} -w /blood/host/web/test \
  mcr.microsoft.com/playwright:v1.65.1-noble npm test
