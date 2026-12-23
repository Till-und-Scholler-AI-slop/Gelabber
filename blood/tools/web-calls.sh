#!/bin/sh
# usage: tools/web-calls.sh : puts everything a browser needs for calls into .out/web
# LLVM and lld come from Homebrew, because Apple's clang has no WebAssembly.
set -eu
cd "$(dirname "$0")/.."
llvm=${LLVM:-/opt/homebrew/opt/llvm@22/bin}; lld=${LLD:-/opt/homebrew/opt/lld@22/bin}
export BLOOD_CC="$llvm/clang" BLOOD_WASM_LD="$lld/wasm-ld"
mkdir -p .out/web
. tools/env.sh
BLOOD_QUERY_V2_COLD=1 blood build media.wasm --target wasm32-unknown-unknown --emit cdylib -o .out/web/calls.wasm
cp media/web/js/*.js media/web/js/*.html .out/web/
cp dsp/rnstandard.weights .out/web/standard.weights
cp dsp/strong.weights .out/web/strong.weights
ls -l .out/web | awk 'NR > 1 { print $5, $9 }'
