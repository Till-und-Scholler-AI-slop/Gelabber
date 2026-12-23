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
for d in include src celt celt/arm celt/x86 silk silk/float silk/arm silk/x86; do
  mkdir -p "$out/$d"
  find "$d" -maxdepth 1 -name '*.h' -exec cp {} "$out/$d/" \;
done
list() { awk -v n="$1" '$0 ~ "^"n" *=" {on=1; next} on {sub(/\\/,""); gsub(/[ \t]/,""); if ($0=="") {on=0} else print}' "$2"; }
{ list CELT_SOURCES celt_sources.mk; list SILK_SOURCES silk_sources.mk; list SILK_SOURCES_FLOAT silk_sources.mk
  list OPUS_SOURCES opus_sources.mk; list OPUS_SOURCES_FLOAT opus_sources.mk; } > "$out/sources.txt"
{ list CELT_SOURCES_ARM_NEON_INTR celt_sources.mk; list SILK_SOURCES_ARM_NEON_INTR silk_sources.mk; } > "$out/sources-neon.txt"
cat "$out/sources.txt" "$out/sources-neon.txt" | while read -r f; do cp "$f" "$out/$f"; done
cp COPYING "$out/COPYING"
wc -l "$out/sources.txt" "$out/sources-neon.txt"; du -sh "$out"
# The NEON files compile everywhere and are empty except on arm64, so one source list serves every target.
while read -r f; do
  printf '/* Empty except on arm64. */\n#include "config.h"\n#if defined(__aarch64__)\n#include "%s"\n#endif\n' "$f" > "$out/arch_$(basename "$f")"
done < "$out/sources-neon.txt"
# The manifest has to name every file: a source that is missing there shows up as an undefined symbol.
for f in $(cat "$out/sources.txt") $(cd "$out" && ls arch_*.c); do
  grep -q "\"c/$f\"" "$here/opus/package.blood" || { echo "opus/package.blood does not list c/$f" >&2; exit 1; }
done
