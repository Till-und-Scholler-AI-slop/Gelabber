#!/bin/sh
# usage: packaging/windows/build.sh OUT_DIR : builds the program for Windows and OUT_DIR/gelabber-blood-windows-x64-setup.exe.
# Runs on Linux in the image of tools/linux/Dockerfile.desk. NOBUILD=1 packs the program that is there.
set -eu
cd "$(dirname "$0")/../.."
out=$(mkdir -p "${1:?usage: build.sh OUT_DIR}" && cd "$1" && pwd)
[ -n "${NOBUILD:-}" ] || { blood pkg fetch; tools/native.sh x86_64-pc-windows-msvc; BLOOD_CC=$PWD/tools/cross/mingw/cc tools/build.sh host.program.main --target x86_64-pc-windows-msvc; }
[ "$(head -c 2 .out/host.program)" = MZ ] || { echo ".out/host.program is no program for Windows" >&2; exit 1; }
version=$(sed -n 's/^pub const RELEASE: str = "\(.*\)"$/\1/p' model/release.blood)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
cp .out/host.program "$work/gelabber.exe"
cp packaging/icon.ico packaging/THIRD-PARTY-NOTICES.txt "$work/"
# With a byte order mark, without which older Windows editors misread the umlauts.
{ printf '\357\273\277'; sed 's/$/\r/' packaging/windows/README.txt; } > "$work/README.txt"
makensis -V2 -WX -INPUTCHARSET UTF8 "-DVERSION=$version" "-DSOURCE=$work" "-DOUTFILE=$out/gelabber-blood-windows-x64-setup.exe" packaging/windows/installer.nsi
sha256sum "$out/gelabber-blood-windows-x64-setup.exe"
