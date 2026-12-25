#!/bin/sh
# Fetches libvpx 1.17.0 and copies what VP8 needs on the processors of our desktop programs into media/mac/vpx: for Macs
# with NEON, for Windows with AVX2 and without assembler, so that a C compiler is enough. Linux takes VP8 from GStreamer.
# Runs on a Mac.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
ver=1.17.0
commit=6df3ec34557879fff673706f4a1d9fbd0f3a6f0e
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
git -c advice.detachedHead=false clone -q --depth 1 -b "v$ver" https://github.com/webmproject/libvpx "$work/src" 2> /dev/null
[ "$(git -C "$work/src" rev-parse HEAD)" = "$commit" ] || { echo "v$ver is another commit than $commit" >&2; exit 1; }
out="$here/media/mac/vpx"; rm -rf "$out"; mkdir -p "$out/c" "$out/port" "$work/bin"
# configure asks for an assembler also when it is told to do without.
printf '#!/bin/sh\nexit 1\n' > "$work/bin/nasm"; chmod +x "$work/bin/nasm"
# processor NAME ARCH TARGET FLAGS... : the headers and the list of sources for it
processor() {
  name=$1; arch=$2; target=$3; shift 3; mkdir "$work/$name" "$out/port/$name"; cd "$work/$name"
  PATH="$work/bin:$PATH" ../src/configure --target="$target" --disable-vp9 --disable-examples --disable-tools --disable-docs --disable-unit-tests \
    --disable-webm-io --disable-libyuv --disable-postproc --disable-runtime-cpu-detect --enable-realtime-only "$@" > /dev/null
  make libvpx_srcs.txt vp8_rtcd.h vpx_dsp_rtcd.h vpx_scale_rtcd.h vpx_version.h > /dev/null
  # Without assembler configure forgets one function that the rest calls.
  { grep '\.c$' libvpx_srcs.txt | grep -v 'vpx_config\|write_yuv_frame'; [ "$name" = arm ] || echo vpx_ports/emms_mmx.c; } | LC_ALL=C sort -u > "$out/sources-$name.txt"
  cp vp8_rtcd.h vpx_dsp_rtcd.h vpx_scale_rtcd.h "$out/port/$name/"
  # What depends on the system and not on the processor.
  sed -e 's/^#define HAVE_PTHREAD_H .*/#ifdef _WIN32\n#include <errno.h>\n#define HAVE_PTHREAD_H 0\n#define HAVE_UNISTD_H 0\n#else\n#define HAVE_PTHREAD_H 1\n#define HAVE_UNISTD_H 1\n#endif/;t' \
    -e '/^#define HAVE_UNISTD_H /d' -e 's/^#define HAVE_PTHREAD_SETNAME_NP .*/#define HAVE_PTHREAD_SETNAME_NP 0/' vpx_config.h > "$out/port/$name/vpx_config.h"
  cp vpx_version.h "$out/port/"
  cd "$work/src"
  while read -r f; do cc -arch "$arch" -march=native -MM -I"$work/$name" -I. "$f" 2> /dev/null || cc -arch "$arch" -mavx2 -MM -I"$work/$name" -I. "$f"; done < "$out/sources-$name.txt" |
    tr -s ' \\' '\n\n' | grep '\.[ch]$' | grep -v '^/' >> "$work/files"
}
processor arm arm64 arm64-darwin24-gcc --disable-neon-i8mm --disable-sve --disable-sve2
processor x86 x86_64 x86_64-darwin24-gcc --disable-x86-asm --disable-avx512
for h in vpx_config vp8_rtcd vpx_dsp_rtcd vpx_scale_rtcd; do
  printf '/* Written by tools/vendor-vpx.sh. */\n#ifdef __aarch64__\n#include "arm/%s.h"\n#else\n#include "x86/%s.h"\n#endif\n' $h $h > "$out/port/$h.h"
done
cd "$work/src"
LC_ALL=C sort -u "$work/files" | while read -r f; do mkdir -p "$out/c/$(dirname "$f")"; cp "$f" "$out/c/$f"; done
cp LICENSE PATENTS "$out/c/"
# The manifest has to name every file: a source that is missing there shows up as an undefined symbol.
for f in $(cat "$out"/sources-*.txt | sort -u); do
  grep -q "\"vpx/c/$f\"" "$here/media/mac/package.blood" || { echo "media/mac/package.blood does not list vpx/c/$f" >&2; missing=1; }
done
wc -l "$out"/sources-*.txt; du -sh "$out"
[ -z "${missing:-}" ]
