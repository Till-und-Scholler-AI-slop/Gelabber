#!/bin/sh
# Fetches libopus 1.6.1, checks the hash and copies the C files the float build needs into opus/c.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
ver=1.6.1
sha=6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1
dl=$(mktemp -d); trap 'rm -rf "$dl"' EXIT
mkdir -p "$dl/opus"
curl -fsSL -o "$dl/opus.tar.gz" "https://downloads.xiph.org/releases/opus/opus-$ver.tar.gz"
echo "$sha  $dl/opus.tar.gz" | shasum -a 256 -c -
tar -xzf "$dl/opus.tar.gz" -C "$dl/opus" --strip-components=1
src="$dl/opus"; out="$here/opus/c"
rm -rf "$out"; mkdir -p "$out"
cd "$src"
for d in include src celt celt/arm celt/x86 silk silk/float silk/arm silk/x86 silk/float/x86; do
  mkdir -p "$out/$d"
  find "$d" -maxdepth 1 -name '*.h' -exec cp {} "$out/$d/" \;
done
list() { awk -v n="$1" '$0 ~ "^"n" *=" {on=1; next} on {sub(/\\/,""); gsub(/[ \t]/,""); if ($0=="") {on=0} else print}' "$2"; }
{ list CELT_SOURCES celt_sources.mk; list SILK_SOURCES silk_sources.mk; list SILK_SOURCES_FLOAT silk_sources.mk
  list OPUS_SOURCES opus_sources.mk; list OPUS_SOURCES_FLOAT opus_sources.mk; } > "$out/sources.txt"
{ list CELT_SOURCES_ARM_NEON_INTR celt_sources.mk; list SILK_SOURCES_ARM_NEON_INTR silk_sources.mk; } > "$out/sources-neon.txt"
{ list CELT_SOURCES_SSE celt_sources.mk; list CELT_SOURCES_SSE2 celt_sources.mk; } > "$out/sources-sse2.txt"
{ list CELT_SOURCES_SSE4_1 celt_sources.mk; list SILK_SOURCES_SSE4_1 silk_sources.mk; } > "$out/sources-sse4.txt"
{ list CELT_SOURCES_AVX2 celt_sources.mk; list SILK_SOURCES_AVX2 silk_sources.mk; list SILK_SOURCES_FLOAT_AVX2 silk_sources.mk; } > "$out/sources-avx2.txt"
cat "$out"/sources*.txt | while read -r f; do cp "$f" "$out/$f"; done
cp COPYING "$out/COPYING"
wc -l "$out"/sources*.txt; du -sh "$out"
# These files compile everywhere and are empty except on their processor, so one source list serves every target.
only() {
  while read -r f; do
    printf '/* Empty except where the compiler has %s. */\n#include "config.h"\n#if defined(%s)\n#include "%s"\n#endif\n' "$2" "$2" "$f" > "$out/arch_$(basename "$f")"
  done < "$out/$1"
}
only sources-neon.txt __aarch64__; only sources-sse2.txt __SSE2__; only sources-sse4.txt __SSE4_1__; only sources-avx2.txt __AVX2__
# The manifest has to name every file: a source that is missing there shows up as an undefined symbol.
for f in $(cat "$out/sources.txt") $(cd "$out" && ls arch_*.c); do
  grep -q "\"c/$f\"" "$here/opus/package.blood" || { echo "opus/package.blood does not list c/$f" >&2; exit 1; }
done
