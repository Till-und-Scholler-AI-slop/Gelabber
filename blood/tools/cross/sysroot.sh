#!/bin/sh
# usage: sysroot.sh OUT_DIR : fetches a Debian 12 x86-64 + arm64 sysroot (glibc 2.36, musl 1.2.3, C++ headers) from packages, no emulation
set -eu
out=${1:?}; mkdir -p "$out"; out=$(cd "$out" && pwd)
docker rm -f blood-scale-sysroot >/dev/null 2>&1 || true
docker run --name blood-scale-sysroot debian:bookworm-slim sh -euc '
  dpkg --add-architecture amd64; dpkg --add-architecture arm64; apt-get update -qq; mkdir -p /d /s; cd /d; chown _apt /d
  for a in amd64 arm64; do
    apt-get download -qq libc6:$a libc6-dev:$a libgcc-12-dev:$a libgcc-s1:$a linux-libc-dev:$a libcrypt-dev:$a libstdc++-12-dev:$a libstdc++6:$a musl:$a musl-dev:$a
    mkdir -p /s/$a; for f in *_$a.deb; do dpkg -x $f /s/$a; done; rm -f ./*.deb
  done
  tar -C /s -cf /sysroot.tar .'
docker cp blood-scale-sysroot:/sysroot.tar "$out/sysroot.tar"; docker rm blood-scale-sysroot >/dev/null
tar -C "$out" -xf "$out/sysroot.tar" && unlink "$out/sysroot.tar"
# absolute links would point into this Mac
find "$out" -type l | while read -r l; do t=$(readlink "$l"); case $t in /*) a=$(echo "${l#$out/}" | cut -d/ -f1); ln -sfn "$out/$a$t" "$l";; esac; done
du -sh "$out"/*
