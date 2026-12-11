#!/usr/bin/env bash
# The desktop checks of .agents/toolkit.json (the pre-push hook, queue
# workers): desktop/checks.sh lint|test|build, from the repository root.
#
# macOS has no native media core (libwebrtc, desktop/native), so there the
# checks leave out what links it: the tests of gelabber-media-core, gelabber
# and gelabber-parity, and the app's build. Clippy still checks every crate,
# against an empty core directory as desktop-native.yml does on Windows. CI
# runs the rest; on other systems this runs the full set.
set -euo pipefail

step=${1:?usage: desktop/checks.sh lint|test|build}
manifest=desktop/Cargo.toml
links_core=(gelabber-media-core gelabber gelabber-parity)
media='package(gelabber-media-core) | package(gelabber-call)'

mac=false
if [ "$(uname -s)" = Darwin ]; then
  mac=true
  mkdir -p desktop/target/no-core
  export GELABBER_MEDIA_LIB_DIR="$PWD/desktop/target/no-core"
  without_core=(--workspace)
  for package in "${links_core[@]}"; do without_core+=(--exclude "$package"); done
fi

# The pre-push hook shows the lines that start with "pre-push: ".
left_out() {
  echo "pre-push: desktop $step on macOS leaves out $1 (no media core here); CI runs it."
}

case $step in
  lint)
    cargo fmt --manifest-path "$manifest" --all -- --check
    cargo clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings ;;
  test)
    if $mac; then
      left_out "the tests of ${links_core[*]}"
      cargo nextest run --profile ci --locked --manifest-path "$manifest" --no-fail-fast "${without_core[@]}"
      cargo test --locked --manifest-path "$manifest" --doc "${without_core[@]}"
    else
      cargo nextest run --profile ci-media --locked --manifest-path "$manifest" --no-fail-fast -E "$media"
      cargo nextest run --profile ci --locked --manifest-path "$manifest" --no-fail-fast -E "not ($media)"
      cargo test --locked --manifest-path "$manifest" --doc
    fi ;;
  build)
    if $mac; then
      left_out "cargo build -p gelabber"
    else
      cargo build --locked --manifest-path "$manifest" -p gelabber
    fi ;;
  *)
    echo "desktop/checks.sh: unknown step $step (lint, test or build)" >&2
    exit 2 ;;
esac
