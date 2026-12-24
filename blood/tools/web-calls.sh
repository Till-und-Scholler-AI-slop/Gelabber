#!/bin/sh
# usage: tools/web-calls.sh : builds what a browser needs for calls into .out/calls-web, with a page to
# try it against `calls serve`. On a Mac LLVM and lld come from Homebrew: Apple's clang has no WebAssembly.
set -eu
cd "$(dirname "$0")/.."
if [ "$(uname)" = Darwin ]; then
  export BLOOD_CC="${LLVM:-/opt/homebrew/opt/llvm@22/bin}/clang" BLOOD_WASM_LD="${LLD:-/opt/homebrew/opt/lld@22/bin}/wasm-ld"
fi
mkdir -p .out/calls-web
. tools/env.sh
BLOOD_QUERY_V2_COLD=1 blood build media.wasm --target wasm32-unknown-unknown --emit cdylib -o .out/calls-web/calls.wasm
cp media/web/js/*.js media/web/js/*.html .out/calls-web/
cp dsp/rnnoise.weights .out/calls-web/standard.weights
cp dsp/strong.weights .out/calls-web/strong.weights
cp veil/model/selfie_segmentation.tflite .out/calls-web/person.weights
ls -l .out/calls-web | awk 'NR > 1 { print $5, $9 }'
