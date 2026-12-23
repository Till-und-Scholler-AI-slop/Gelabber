#!/bin/sh
# usage: tools/web-test.sh : the DOM script in Chromium, Firefox and WebKit. Build first with `tools/web.sh demo`.
# WebKit draws no frame on a Mac whose screen is asleep. `IN_DOCKER=1` runs all three in Playwright's own image.
set -eu
cd "$(dirname "$0")/../host/web/test"
[ -d node_modules/playwright-core ] || PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 npm ci --no-audit --no-fund
[ -n "${IN_DOCKER:-}" ] || exec npm test
exec docker run --rm --init --network none --ipc host -e BROWSERS -v "$(cd ../../.. && pwd):/blood:ro" -w /blood/host/web/test \
  mcr.microsoft.com/playwright:v1.65.1-noble npm test
