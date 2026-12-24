#!/bin/sh
# usage: tools/native.sh [TRIPLE] : a static ngtcp2 with its OpenSSL backend for this computer, or for the target of
# `blood build --target`. It is built once per target and version in the user's cache. On a Mac it goes into
# third/quic/native, and OpenSSL comes from Homebrew. In a Linux container both go to /usr/local, or to where the compiler
# looks for the target: Blood lets a package name only its own folders and those of the system.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
version=1.25.0
sum=2a34d2484ba17847a5d11965704e9dd0fac4c6d8efc75ffe1ec7de66d8c6b6fb
ossl_version=4.1.1
ossl_sum=cb6a1080edd2f71fd0cf785d57df479fe67998aa166151f407cb50e50db8fc62
sha256() { if command -v sha256sum >/dev/null; then sha256sum -c - >/dev/null; else shasum -a 256 -c - >/dev/null; fi; }
caches=${XDG_CACHE_HOME:-$HOME/.cache}/gelabber-blood
case ${1:-$(uname -s)-$(uname -m)} in
  Darwin-*) cache=$caches/ngtcp2-$version;;
  Linux-aarch64|aarch64-*linux*) cache=$caches/ngtcp2-$version-linux-arm64 system=Linux cpu=aarch64 config=linux-aarch64 lib=/usr/local/lib/aarch64-linux-gnu cc="clang --target=aarch64-linux-gnu";;
  Linux-x86_64|x86_64-*linux*) cache=$caches/ngtcp2-$version-linux-x64 system=Linux cpu=x86_64 config=linux-x86_64 lib=/usr/local/lib/x86_64-linux-gnu cc="clang --target=x86_64-linux-gnu";;
  x86_64-*windows*) cache=$caches/ngtcp2-$version-windows-x64 system=Windows cpu=x86_64 config=mingw64 lib=/usr/x86_64-w64-mingw32/lib cc=x86_64-w64-mingw32-gcc;;
  *) echo "no ngtcp2 for ${1:-this computer}" >&2; exit 1;;
esac
if [ ! -f "$cache/lib/libngtcp2_crypto_ossl.a" ]; then
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  mkdir -p "$work/src" "$work/ossl" "$(dirname "$cache")"
  curl -fsSL -o "$work/src.tar.xz" "https://github.com/ngtcp2/ngtcp2/releases/download/v$version/ngtcp2-$version.tar.xz"
  echo "$sum  $work/src.tar.xz" | sha256
  tar -xJf "$work/src.tar.xz" -C "$work/src" --strip-components=1
  if [ -z "${system:-}" ]; then
    ossl=${OPENSSL_ROOT:-/opt/homebrew/opt/openssl@4}
    export MACOSX_DEPLOYMENT_TARGET=15.0
    set --
  else
    curl -fsSL -o "$work/ossl.tar.gz" "https://github.com/openssl/openssl/releases/download/openssl-$ossl_version/openssl-$ossl_version.tar.gz"
    echo "$ossl_sum  $work/ossl.tar.gz" | sha256
    tar -xzf "$work/ossl.tar.gz" -C "$work/ossl" --strip-components=1
    ossl=$work/out
    # Certificates come from where the system keeps them (`/etc/ssl/certs`), not from where this was built.
    (cd "$work/ossl"; CC=$cc AR=ar RANLIB=ranlib; [ "$system" = Linux ] || { AR=x86_64-w64-mingw32-ar RANLIB=x86_64-w64-mingw32-ranlib; }; export CC AR RANLIB
      ./Configure "$config" no-shared no-tests no-apps no-docs no-module no-legacy --prefix="$ossl" --libdir=lib --openssldir=/etc/ssl >/dev/null
      make -s -j"${BLOOD_JOBS:-4}" build_libs >/dev/null; make -s install_dev >/dev/null)
    set -- -DCMAKE_SYSTEM_NAME="$system" -DCMAKE_SYSTEM_PROCESSOR="$cpu" -DCMAKE_C_COMPILER="${cc%% *}" -DCMAKE_FIND_ROOT_PATH_MODE_PACKAGE=NEVER -DOPENSSL_USE_STATIC_LIBS=ON
    [ "$cc" = "${cc%% *}" ] || set -- "$@" -DCMAKE_C_COMPILER_TARGET="${cc#*=}" -DCMAKE_EXE_LINKER_FLAGS=-fuse-ld=lld
  fi
  cmake -S "$work/src" -B "$work/build" -DCMAKE_BUILD_TYPE=Release -DENABLE_LIB_ONLY=ON \
    -DENABLE_STATIC_LIB=ON -DENABLE_SHARED_LIB=OFF -DENABLE_OPENSSL=ON -DBUILD_TESTING=OFF \
    -DOPENSSL_ROOT_DIR="$ossl" -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_INSTALL_PREFIX="$work/out" "$@" >/dev/null
  cmake --build "$work/build" -j4 --target install >/dev/null
  # Two worktrees may build at once; the first one that finishes wins.
  mv -n "$work/out" "$cache"
fi
if [ -z "${system:-}" ]; then
  mkdir -p "$here/third/quic/native"
  cp -R "$cache/include" "$cache/lib" "$here/third/quic/native/"
else
  [ "$system-$cpu" != "$(uname -s)-$(uname -m)" ] || lib=/usr/local/lib
  include=/usr/local/include; [ "$system" = Linux ] || include=/usr/x86_64-w64-mingw32/include
  mkdir -p "$lib"
  cp -R "$cache/include/." "$include/"
  cp "$cache"/lib/*.a "$lib/"
fi
