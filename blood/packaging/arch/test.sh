#!/bin/sh
# usage: packaging/arch/test.sh ARCHIVE : makes the pacman repository of the x64 archive in a fresh Arch Linux and plays
# `repo.sh test` with it. With OUT the repository, signed with a key for one day, and a picture go there.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
archive=${1:?usage: test.sh ARCHIVE}
version=$(sed -n 's/^pub const RELEASE: str = "\(.*\)"$/\1/p' "$here/../../model/release.blood")
box=$(docker run -d --init --platform linux/amd64 archlinux:base-devel sleep 3600)
trap 'docker rm -f "$box" >/dev/null' EXIT
# pacman's own sandbox needs a kernel feature that an emulated processor lacks, and the image leaves out documentation.
docker exec "$box" sh -euc 'sed -i "s/^#\?DisableSandbox.*//; s/^\[options\]/[options]\nDisableSandbox/; /^NoExtract/d" /etc/pacman.conf
  pacman -Syu --noconfirm --needed xorg-server-xvfb xdotool imagemagick desktop-file-utils vulkan-swrast ttf-dejavu >/dev/null 2>&1; mkdir /t'
docker cp "$here/." "$box:/t/arch"; docker cp "$archive" "$box:/t/gelabber-blood-linux-x64.tar.gz"
emulator=
if [ "$(docker version --format '{{.Server.Arch}}')" != amd64 ]; then
  # The program needs AVX2. An emulator that is older than QEMU 7.2 has none, so a newer one runs the program itself.
  emulator=/usr/local/bin/qemu-new
  docker run --rm debian:trixie-slim sh -euc 'cd /tmp; apt-get update -qq; apt-get download -qq qemu-user 2>/dev/null; dpkg -x qemu-user*.deb x; cat x/usr/bin/qemu-x86_64' |
    docker exec -i "$box" sh -c "cat > $emulator; chmod +x $emulator"
fi
ok=0
docker exec -e EMULATOR="$emulator" "$box" sh -euc "/t/arch/repo.sh build $version /t/gelabber-blood-linux-x64.tar.gz /t/site; /t/arch/repo.sh test /t/site /t/gelabber-blood-linux-x64.tar.gz" || ok=1
if [ -n "${OUT:-}" ]; then mkdir -p "$OUT"; docker exec "$box" sh -c 'tar -cf - -C /t site -C /tmp arch.png 2>/dev/null' | tar -xf - -C "$OUT"; fi
exit $ok
