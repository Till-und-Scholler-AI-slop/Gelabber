#!/bin/bash
# usage: tools/load/linux.sh FOLDER RUST : puts the three programs that `LINUX=FOLDER run.py` starts into FOLDER, for Linux on this computer's processor:
# `load` from here, `gelabber-api` from RUST (a checkout of the Rust version) and `gelabber` from the image that tools/image.sh made last.
# FOLDER has to be one that Docker sees: with Colima, one under your home folder.
# It compiles with at most 5.5 GB and keeps what cargo loads and makes in the volumes load-cargo and load-target.
set -eu
here=$(cd "$(dirname "$0")" && pwd); mkdir -p "$1"; out=$(cd "$1" && pwd); rust=$(cd "$2" && pwd)
compile() {  # SOURCE FOLDER_IN_IT TARGET FLAGS...
  local source=$1 folder=$2 target=$3; shift 3
  docker run --rm --memory 5500m --memory-swap 5500m --cpus 8 -v "${LOAD_CARGO:-load-cargo}:/cargo" -v load-target:/target -v "$source:/src:ro" -v "$out:/out" \
    -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR="$target" -w "/src/$folder" public.ecr.aws/docker/library/rust:1.100.1-slim-trixie \
    sh -c 'export RUSTUP_TOOLCHAIN=$(rustup toolchain list | head -1 | cut -d" " -f1); cargo build --release --locked "$@"' sh "$@"
}
compile "$here" . /target/gen
compile "$rust" backend /target -p gelabber-api
docker run --rm --user 0 -v load-target:/target:ro -v "$out:/out" --entrypoint cp gelabber:latest /target/gen/release/load /target/release/gelabber-api "$(docker run --rm --entrypoint sh gelabber:latest -c 'command -v gelabber')" /out/
ls -l "$out"
