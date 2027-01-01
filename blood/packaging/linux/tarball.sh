#!/bin/sh
# usage: packaging/linux/tarball.sh OUT_DIR [x64|arm64] : builds the program and packs OUT_DIR/gelabber-blood-linux-x64.tar.gz
# (or -arm64). Runs in the image of packaging/linux/Dockerfile. NOBUILD=1 packs the program that is there.
set -eu
cd "$(dirname "$0")/../.."
out=$(mkdir -p "${1:?usage: tarball.sh OUT_DIR}" && cd "$1" && pwd)
case ${2:-$(uname -m)} in x86_64|x64) arch=x64 cpu=x86_64;; aarch64|arm64) arch=arm64 cpu=aarch64;; *) echo "no package for ${2:-$(uname -m)}" >&2; exit 1;; esac
lib=/usr/local/lib; [ "$cpu" = "$(uname -m)" ] || lib=/usr/local/lib/$cpu-linux-gnu
[ -n "${NOBUILD:-}" ] || { blood pkg fetch; tools/native.sh "$cpu-unknown-linux-gnu"; BLOOD_CC=$PWD/packaging/linux/cc tools/build.sh host.program.main --target "$cpu-unknown-linux-gnu"; }
name=gelabber-blood-linux-$arch
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
pkg=$work/$name; mkdir "$pkg"
cp .out/host.program "$pkg/gelabber-blood"; cp "$lib/libwgpu_native.so" "$pkg/"
chmod 755 "$pkg/gelabber-blood" "$pkg/libwgpu_native.so"
patchelf --set-rpath '$ORIGIN' "$pkg/gelabber-blood"
install -m755 packaging/linux/install.sh "$pkg/"
install -m644 packaging/linux/README.txt packaging/linux/gelabber-blood.desktop packaging/THIRD-PARTY-NOTICES.txt "$pkg/"
install -m644 packaging/icon.png "$pkg/gelabber-blood.png"

newest=$(cat "$pkg/gelabber-blood" "$pkg/libwgpu_native.so" | grep -ao 'GLIBC_2\.[0-9]*' | sort -Vu | tail -1)
[ "$(printf '%s\n' GLIBC_2.31 "$newest" | sort -V | tail -1)" = GLIBC_2.31 ] || { echo "it asks for $newest and may ask for GLIBC_2.31 at most" >&2; exit 1; }
# Only a computer of the same kind can load it. test.sh does that for the other one.
if [ "$cpu" = "$(uname -m)" ]; then
  missing=$(ldd -r "$pkg/gelabber-blood" 2>&1 | grep -E "not found|undefined symbol" || true)
  [ -z "$missing" ] || { echo "$missing" >&2; exit 1; }
  ldd "$pkg/gelabber-blood" | grep -q "$pkg/libwgpu_native.so" || { echo "the program does not take the libwgpu_native.so next to it" >&2; exit 1; }
fi
tar --sort=name --owner=0 --group=0 --numeric-owner -C "$work" -czf "$out/$name.tar.gz" "$name"
sha256sum "$out/$name.tar.gz"
