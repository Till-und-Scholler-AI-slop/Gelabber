#!/usr/bin/env bash
# The Linux tarball of the native app, as CI attaches it to a release.
#
#   tarball.sh [--binary <gelabber>] <libgelabber_media.so> [<out-dir>]
#
# Builds desktop/gelabber in release against the given media core with the
# toolchain of the libwebrtc package in GELABBER_LIBWEBRTC_DIR (sysroot-cc.sh),
# unless --binary names a built one. Checks the core with check-core.sh, strips
# both, checks the binary (no shared C++ runtime, the core found next to it,
# no WebKitGTK, libsoup or GTK) and that both run on glibc 2.31, and writes
# <out-dir>/gelabber-native-linux-x64.tar.gz (default: the current directory).
# Respects CARGO_TARGET_DIR and CARGO_BUILD_JOBS.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
name=gelabber-native-linux-x64

binary=""
if [ "${1:-}" = "--binary" ]; then
  binary="$(realpath "${2:?--binary needs a path}")"
  shift 2
fi
lib="$(realpath "${1:?usage: tarball.sh [--binary <gelabber>] <libgelabber_media.so> [<out-dir>]}")"
out="${2:-.}"
test -f "$lib" || { echo "no media core at $lib" >&2; exit 1; }
"$here/check-core.sh" "$lib"
notices="$here/THIRD-PARTY-NOTICES.txt"
test -f "$notices" || {
  echo "$notices is missing: run desktop/packaging/third-party-notices.py" >&2
  exit 1
}

if [ -z "$binary" ]; then
  : "${GELABBER_LIBWEBRTC_DIR:?the libwebrtc package, whose toolchain builds the binary (desktop/README.md)}"
  # The core's directory: its build script links it from there.
  GELABBER_MEDIA_LIB_DIR="$(dirname "$lib")" CC="$here/sysroot-cc.sh" \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$here/sysroot-cc.sh" \
    cargo build --release --locked --manifest-path "$repo/desktop/Cargo.toml" -p gelabber
  binary="${CARGO_TARGET_DIR:-$repo/desktop/target}/release/gelabber"
fi
test -x "$binary" || { echo "no binary at $binary" >&2; exit 1; }

mkdir -p "$out"
out="$(realpath "$out")"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
pkg="$stage/$name"
mkdir "$pkg"
strip --strip-unneeded -o "$pkg/gelabber" "$binary"
strip --strip-unneeded -o "$pkg/libgelabber_media.so" "$lib"
install -m644 "$here/README.txt" "$notices" "$here/gelabber.desktop" "$pkg/"
install -m644 "$repo/desktop/packaging/icons/icon.png" "$pkg/gelabber.png"
install -m755 "$here/install.sh" "$pkg/"

fail() {
  echo "tarball: $*" >&2
  exit 1
}
needed() {
  readelf -d "$1" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'
}

# The core's own checks ran above (check-core.sh); the binary may not bring
# the system's C++ runtime in either.
if needed "$pkg/gelabber" | grep -E '^lib(stdc|c)\+\+'; then
  fail "gelabber depends on a shared C++ runtime"
fi
if needed "$pkg/gelabber" | grep -E '^lib(webkit2gtk|javascriptcoregtk|soup|gtk|gdk)-'; then
  fail "gelabber depends on WebKitGTK, libsoup or GTK"
fi
"$here/check-glibc.sh" "$pkg/gelabber" "$pkg/libgelabber_media.so" ||
  fail "the package does not run on the oldest glibc it promises"
# First, or the build machine's core directory (also in it, for cargo run) wins.
readelf -d "$pkg/gelabber" | grep -E '\((RUNPATH|RPATH)\)' | grep -qF '[$ORIGIN' ||
  fail "gelabber's rpath does not start with \$ORIGIN: it would not load the libgelabber_media.so next to it"
if needed "$pkg/gelabber" | grep -qx libgelabber_media.so; then
  found="$(env -u LD_LIBRARY_PATH ldd "$pkg/gelabber" | awk '$1 == "libgelabber_media.so" {print $3}')"
  [ "$found" = "$pkg/libgelabber_media.so" ] ||
    fail "gelabber loads libgelabber_media.so from ${found:-nowhere}, not from next to itself"
else
  # Until the call engine is linked in, nothing of the core is used.
  echo "note: gelabber does not load libgelabber_media.so (no gm_* call in the binary)"
fi

tarball="$out/$name.tar.gz"
tar --sort=name --owner=0 --group=0 --numeric-owner -C "$stage" -czf "$tarball" "$name"
tar -tvzf "$tarball"
echo "dynamic dependencies of gelabber: $(needed "$pkg/gelabber" | tr '\n' ' ')"
sha256sum "$tarball"
