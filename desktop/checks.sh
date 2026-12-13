#!/usr/bin/env bash
# The desktop checks of .agents/toolkit.json (the pre-push hook, queue
# workers): desktop/checks.sh lint|test|build, from the repository root.
#
# macOS has no native media core (libwebrtc, desktop/native), so there the
# checks leave out what links it: the tests of gelabber-media-core, gelabber
# and gelabber-parity, and the app's build. Clippy still checks every crate,
# against an empty core directory as desktop-native.yml does on Windows. CI
# runs the rest; on other systems this runs the full set.
#
# Code behind #[cfg(windows)] or #[cfg(target_os = "linux")] is only linted
# for its own target, so on macOS lint also runs clippy for Windows and Linux
# with cargo-zigbuild, on the crates desktop-native.yml lints there without
# the core (the core's build script needs libwebrtc for the target). It
# fails with the install command when zig, cargo-zigbuild or a target is
# missing.
set -euo pipefail

export CARGO_PROFILE_DEV_DEBUG=${CARGO_PROFILE_DEV_DEBUG:-0}
if [ -z "${RUSTC_WRAPPER+x}" ] && command -v sccache >/dev/null; then
  export RUSTC_WRAPPER=sccache
fi

step=${1:?usage: desktop/checks.sh lint|test|build}
manifest=desktop/Cargo.toml
links_core=(gelabber-media-core gelabber gelabber-parity)
# The tests that start the media engine run one at a time (profile ci-media).
media='package(gelabber-media-core) | (package(gelabber-call) & test(/^media::/))'
cross_targets=(x86_64-pc-windows-gnu x86_64-unknown-linux-gnu)
cross_packages=(-p gelabber -p gelabber-ui -p gelabber-call -p gelabber-client -p gelabber-i18n)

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

# Fails with one line naming the install command for what the cross-target
# clippy runs lack.
need_cross_tools() {
  local install=() targets=() sysroot target
  command -v zig >/dev/null || install+=('brew install zig')
  command -v cargo-zigbuild >/dev/null || install+=('cargo install --locked cargo-zigbuild')
  sysroot=$(rustc --print sysroot)
  for target in "${cross_targets[@]}"; do
    [ -d "$sysroot/lib/rustlib/$target" ] || targets+=("$target")
  done
  [ ${#targets[@]} -eq 0 ] || install+=("rustup target add ${targets[*]}")
  [ ${#install[@]} -eq 0 ] && return
  local joined
  joined=$(printf ' && %s' "${install[@]}")
  echo "pre-push: desktop lint on macOS also runs clippy for Windows and Linux; install what it needs once: ${joined:4}" >&2
  exit 1
}

case $step in
  lint)
    if $mac; then need_cross_tools; fi
    cargo fmt --manifest-path "$manifest" --all -- --check
    cargo clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings
    if $mac; then
      for target in "${cross_targets[@]}"; do
        cargo-zigbuild clippy --locked --manifest-path "$manifest" --target "$target" "${cross_packages[@]}" \
          --all-targets -- -D warnings
      done
    fi ;;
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
