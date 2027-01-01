#!/bin/sh
# usage: packaging/windows/test/test.sh SETUP : installs, updates, starts and removes what build.sh made as a person and
# the program's updater would, in a fresh Wine. What the window shows cannot be seen there: Wine draws none of it.
# On a computer without an x64 processor the emulator lacks AVX2, which the program needs. There build.sh packs a stand-in:
#   x86_64-w64-mingw32-gcc -mwindows -o .out/host.program packaging/windows/test/standin.c; NOBUILD=1 packaging/windows/build.sh DIR
# Logs and pictures go to $OUT.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
setup=${1:?usage: test.sh SETUP}
image=blood-wine:10
if ! docker image inspect $image >/dev/null 2>&1; then
    # Made in a container and not by a Dockerfile, because the old builder of Docker cannot build for another processor.
    # The setup is a 32-bit program, so Wine needs both halves.
    box=$(docker run -d --platform linux/amd64 debian:trixie-slim sleep 1800)
    trap 'docker rm -f "$box" >/dev/null' EXIT
    docker exec -e DEBIAN_FRONTEND=noninteractive "$box" sh -euc 'dpkg --add-architecture i386; apt-get update -qq
      apt-get install -y -qq --no-install-recommends wine wine64 wine32:i386 xvfb xdotool openbox imagemagick python3 procps gcc-mingw-w64-x86-64-win32 >/dev/null 2>&1
      rm -rf /var/lib/apt/lists/*; useradd -m person; mkdir /t; chown person /t'
    docker exec -u person "$box" sh -c 'wineboot -i >/dev/null 2>&1; wineserver -w'
    docker commit "$box" $image >/dev/null
    docker rm -f "$box" >/dev/null
fi
box=$(docker run -d --init --platform linux/amd64 -u person -e WINEDEBUG=-all -e DISPLAY=:89 $image sleep 9000)
trap 'docker rm -f "$box" >/dev/null' EXIT
docker cp "$here/test.py" "$box:/t/"; docker cp "$here/secret.c" "$box:/t/"
docker exec "$box" x86_64-w64-mingw32-gcc -o /t/secret.exe /t/secret.c -ladvapi32
docker cp "$setup" "$box:/t/setup.exe"
ok=0
docker exec "$box" python3 /t/test.py || ok=1
if [ -n "${OUT:-}" ]; then mkdir -p "$OUT"; docker exec "$box" sh -c 'cd /t && tar -cf - *.png *.log 2>/dev/null' | tar -xf - -C "$OUT"; fi
exit $ok
