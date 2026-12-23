#!/bin/sh
# Puts a static ngtcp2 with its OpenSSL backend into third/quic/native. It is built once per
# machine and version in the user's cache; other worktrees copy it from there.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
version=1.25.0
sum=2a34d2484ba17847a5d11965704e9dd0fac4c6d8efc75ffe1ec7de66d8c6b6fb
ossl=${OPENSSL_ROOT:-/opt/homebrew/opt/openssl@4}
cache=${XDG_CACHE_HOME:-$HOME/.cache}/gelabber-blood/ngtcp2-$version
if [ ! -f "$cache/lib/libngtcp2_crypto_ossl.a" ]; then
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  mkdir -p "$work/src" "$(dirname "$cache")"
  curl -fsSL -o "$work/src.tar.xz" "https://github.com/ngtcp2/ngtcp2/releases/download/v$version/ngtcp2-$version.tar.xz"
  echo "$sum  $work/src.tar.xz" | shasum -a 256 -c - >/dev/null
  tar -xJf "$work/src.tar.xz" -C "$work/src" --strip-components=1
  export MACOSX_DEPLOYMENT_TARGET=15.0
  cmake -S "$work/src" -B "$work/build" -DCMAKE_BUILD_TYPE=Release -DENABLE_LIB_ONLY=ON \
    -DENABLE_STATIC_LIB=ON -DENABLE_SHARED_LIB=OFF -DENABLE_OPENSSL=ON -DBUILD_TESTING=OFF \
    -DOPENSSL_ROOT_DIR="$ossl" -DCMAKE_INSTALL_PREFIX="$work/out" >/dev/null
  cmake --build "$work/build" -j4 --target install >/dev/null
  # Two worktrees may build at once; the first one that finishes wins.
  mv -n "$work/out" "$cache"
fi
mkdir -p "$here/third/quic/native"
cp -R "$cache/include" "$cache/lib" "$here/third/quic/native/"
