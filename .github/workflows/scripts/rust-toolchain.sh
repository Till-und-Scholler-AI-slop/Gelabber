#!/bin/sh
# Installs the toolchain rust-toolchain.toml names, with the components given
# as arguments, through the runner's rustup, and makes it the default for
# commands outside the checkout. Windows runs it in Git Bash.
# Usage: rust-toolchain.sh [component...]
set -eu
cd "$(dirname "$0")/../../.."
# Without a name, rustup installs the toolchain of rust-toolchain.toml.
rustup toolchain install --profile minimal --no-self-update
if [ "$#" -gt 0 ]; then
  rustup component add "$@"
fi
toolchain=$(rustup show active-toolchain)
toolchain=${toolchain%% *}
rustup default "$toolchain"
# Swatinem/rust-cache hashes every installed toolchain into its key, so the
# runner image's own (a new stable each image update) would change every
# key (GEL-578). Only the pinned one stays.
rustup toolchain list | tr -d '\r' | while read -r installed _; do
  if [ -n "$installed" ] && [ "$installed" != "$toolchain" ]; then
    rustup toolchain uninstall "$installed"
  fi
done
# Incremental builds only grow the target directory in CI.
if [ -n "${GITHUB_ENV:-}" ] && [ -z "${CARGO_INCREMENTAL+set}" ]; then
  echo CARGO_INCREMENTAL=0 >> "$GITHUB_ENV"
fi
rustc --version --verbose
