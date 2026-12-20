#!/usr/bin/env bash
# The camera's background effects for the web client (GEL-184): builds
# public/video/segmentation.wasm, which holds the segmentation model, and
# installs the licences. The model is the file of desktop/background/model,
# pinned below; the crates have no dependencies, the compiler is pinned by
# version and the result must match the hash below. Downloads nothing. Needs
# rustup with Rust 1.100.0 and its wasm32-unknown-unknown target.
#
# After a change to desktop/background: `--update` prints the new hash, for
# this file, web/src/voice/background.ts and the provenance, which also names
# the source's; backgroundAssets.test.mjs holds all of them together.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
CRATE="$ROOT/../desktop/background"
TOOLCHAIN=1.100.0
MODEL_SHA256=8d13b7fae74af625c641226813616a2117bd6bca19eb3b75574621fc08557f27
WASM_SHA256=d31f4d65950dd1c95b199386400c7fe7a2fced4b957a293aed47a6264fa6120c

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
check() {
  local found
  found=$(sha256 "$2")
  [ "$found" = "$1" ] || { echo "$2 has the SHA-256 $found, not $1" >&2; exit 1; }
}

check "$MODEL_SHA256" "$CRATE/model/selfie_segmentation.tflite"

# A fixed directory, not mktemp: two builds from different directories gave
# different modules, so the build directory is part of the pin.
BUILD=/tmp/gelabber-segmentation-build
rm -rf "$BUILD"
mkdir "$BUILD"
trap 'rm -rf "$BUILD"' EXIT
mkdir "$BUILD/background" "$BUILD/segmentation"
cp -r "$CRATE/src" "$CRATE/model" "$BUILD/background/"
# The desktop workspace's fields, which the copy has no workspace to take from.
cat > "$BUILD/background/Cargo.toml" <<EOF
[package]
name = "gelabber-background"
version = "0.0.0"
edition = "2024"
EOF
cp -r "$ROOT/scripts/video/segmentation/." "$BUILD/segmentation/"
# A fresh CARGO_HOME: no user cargo config.
export CARGO_HOME="$BUILD/cargo" RUSTUP_TOOLCHAIN="$TOOLCHAIN"
export RUSTFLAGS="-C target-feature=+simd128 --remap-path-prefix=$BUILD=/build"
unset RUSTC_WRAPPER
(cd "$BUILD/segmentation" && cargo build --release --locked --target wasm32-unknown-unknown --target-dir "$BUILD/target")
WASM="$BUILD/target/wasm32-unknown-unknown/release/gelabber_segmentation.wasm"
if [ "${1:-}" = --update ]; then
  echo "segmentation.wasm: $(sha256 "$WASM")"
else
  check "$WASM_SHA256" "$WASM"
fi

install -m644 "$WASM" "$ROOT/public/video/segmentation.wasm"
{
  cat <<EOF
Third-party licence for the camera's background effects (GEL-184).
Provenance: SEGMENTATION-PROVENANCE.json.

segmentation.wasm is built by web/scripts/video/build-segmentation.sh from
Gelabber's own code (MIT, see the repository's LICENSE) and the Rust standard
library (MIT OR Apache-2.0, https://github.com/rust-lang/rust). It contains
MediaPipe's selfie segmentation model, unchanged, from
https://www.npmjs.com/package/@mediapipe/selfie_segmentation (The MediaPipe
Authors), which is under the Apache License 2.0:

EOF
  cat "$CRATE/model/LICENSE.txt"
} > "$ROOT/public/video/SEGMENTATION-LICENSE.txt"
