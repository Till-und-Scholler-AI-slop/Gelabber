#!/usr/bin/env bash
# The C compiler and linker the release binary is built with (tarball.sh): the
# clang, lld and Debian sysroot (glibc 2.31) of the libwebrtc package, as for
# the media core. The machine's own would bind it to the machine's glibc.
#
#   GELABBER_LIBWEBRTC_DIR=<package> sysroot-cc.sh <clang arguments>
set -euo pipefail
package="${GELABBER_LIBWEBRTC_DIR:?the libwebrtc package (desktop/README.md)}"
exec "$package/toolchain/bin/clang" --target=x86_64-linux-gnu --sysroot="$package/sysroot" \
  -fuse-ld=lld -Wno-unused-command-line-argument "$@"
