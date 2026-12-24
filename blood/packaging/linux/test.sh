#!/bin/sh
# usage: packaging/linux/test.sh ARCHIVE SERVER [IMAGE] : installs, starts, updates and removes the archive of
# tarball.sh as a person would, in a fresh container that never saw Blood. SERVER is `.out/gelabber` for Linux.
# Pictures and logs go to $OUT. That the program loads on Debian 11 is seen by tarball.sh; the driver there that draws
# without a graphics card cannot draw into Xvfb.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
archive=${1:?usage: test.sh ARCHIVE SERVER [IMAGE]}; server=${2:?usage: test.sh ARCHIVE SERVER [IMAGE]}
box=$(docker run -d --init "${3:-debian:trixie-slim}" sleep 600)
trap 'docker rm -f "$box" >/dev/null' EXIT
# In one line each: what README.txt asks for, and what a desktop and a person bring.
docker exec -e DEBIAN_FRONTEND=noninteractive "$box" sh -euc 'apt-get update -qq; apt-get install -y -qq --no-install-recommends >/dev/null \
    libwayland-client0 libxkbcommon0 libxcb1 libxcb-randr0 libharfbuzz0b libfontconfig1 libfreetype6 libvulkan1 mesa-vulkan-drivers fonts-dejavu-core \
    xvfb x11-utils xdotool openbox imagemagick xdg-utils desktop-file-utils libglib2.0-bin python3 procps
  useradd -m person; mkdir /t; chown person /t'
docker cp "$here/test.py" "$box:/t/"
docker cp "$archive" "$box:/t/app.tar.gz"
docker cp "$server" "$box:/t/gelabber"
ok=0
docker exec -u person -w /home/person "$box" python3 /t/test.py || ok=1
docker exec -u root "$box" sh -c 'cd /tmp && tar -xzf /t/app.tar.gz && ! ./gelabber-blood-linux-*/install.sh 2>/dev/null' || { echo "install.sh ran as root"; ok=1; }
if [ -n "${OUT:-}" ]; then mkdir -p "$OUT"; docker exec "$box" sh -c 'cd /t && tar -cf - *.png *.log 2>/dev/null' | tar -xf - -C "$OUT"; fi
exit $ok
