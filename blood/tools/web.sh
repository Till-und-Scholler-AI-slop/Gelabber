#!/bin/sh
# usage: tools/web.sh [demo] : builds the browser client into .out/web, ready to be served as plain files.
# With `demo` it also builds .out/demo.wasm, the client with the fake server inside: for host/web/test, and
# as .out/web/demo for the page that visitors see first.
set -eu
cd "$(dirname "$0")/.."
export BLOOD_WASM_LD="${BLOOD_WASM_LD:-$(brew --prefix lld@22 2>/dev/null)/bin/wasm-ld}"
tools/build.sh host.web --target wasm32-unknown-unknown --emit cdylib
tools/build.sh tools.site
mkdir -p .out/web
cp host/web/site/*.html host/web/site/*.js host/web/site/*.css .out/web/
cp ../web/src/fonts/InterVariable-latin.woff2 .out/web/inter.woff2
cp ../web/src/fonts/InterVariable-latin-ext.woff2 .out/web/inter-ext.woff2
cp .out/host.web .out/web/app.wasm
tools/web-calls.sh
rm -rf .out/web/calls; mkdir .out/web/calls
cp .out/calls-web/*.js .out/calls-web/calls.wasm .out/calls-web/*.weights .out/web/calls/
.out/tools.site .out/web
chmod 644 .out/web/look.css
if [ "${1:-}" = demo ]; then
  tools/build.sh tools.demo --target wasm32-unknown-unknown --emit cdylib
  cp .out/tools.demo .out/demo.wasm
  mkdir -p .out/web/demo
  cp host/web/demo/* .out/web/demo/
  cp .out/demo.wasm .out/web/demo/demo.wasm
  .out/tools.site .out/web/demo
  rm .out/web/demo/look.css
fi
ls -l .out/web
