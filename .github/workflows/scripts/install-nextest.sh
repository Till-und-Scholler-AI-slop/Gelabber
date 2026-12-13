#!/bin/sh
# Installs the pinned cargo-nextest into Cargo's bin folder, for ci.yml and
# desktop-native.yml alike: one version, one checksum per platform (the
# release's own .sha256 files). Windows runs it in Git Bash.
set -eu
version=0.9.149
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*)
    target=x86_64-pc-windows-msvc
    sha256=8e7609fffb5a938c9b48d8788a89699fc83c39d07a9d9dbc61554f661b51d9d8
    binary=cargo-nextest.exe
    ;;
  Darwin)
    target=universal-apple-darwin
    sha256=47b9941765a9ff94e304a3fe5444ac1c7593da655525b8b69f8f2b31a9217507
    binary=cargo-nextest
    ;;
  *)
    # backend/media/Dockerfile installs the same two Linux builds.
    case "$(uname -m)" in
      x86_64 | amd64)
        target=x86_64-unknown-linux-musl
        sha256=d65c7f14bcb5c1566d1ecd534c5da8dedb81ba58586e478b0ab81c877d2bd8ad
        ;;
      aarch64 | arm64)
        target=aarch64-unknown-linux-musl
        sha256=533c9b431c2bb1dcb216e02e474263db0cdcd556373b72cc34830fb417058a6b
        ;;
      *)
        echo "install-nextest.sh: no pinned cargo-nextest for $(uname -m)" >&2
        exit 1
        ;;
    esac
    binary=cargo-nextest
    ;;
esac
archive=$(mktemp)
trap 'rm -f "$archive"' EXIT
curl -fsSL --retry 3 --retry-all-errors \
  "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-${version}/cargo-nextest-${version}-${target}.tar.gz" \
  -o "$archive"
# Compared by hand: macOS's sha256sum checks only a file of sums.
actual=$(sha256sum "$archive" | cut -d ' ' -f 1)
if [ "$actual" != "$sha256" ]; then
  echo "install-nextest.sh: $target archive has SHA-256 $actual, not $sha256" >&2
  exit 1
fi
bin=${CARGO_HOME:-$HOME/.cargo}/bin
# CARGO_HOME is a Windows path there (C:\Users\...); tar wants Git Bash's.
if command -v cygpath > /dev/null; then
  bin=$(cygpath -u "$bin")
fi
mkdir -p "$bin"
tar -xzf "$archive" -C "$bin" "$binary"
