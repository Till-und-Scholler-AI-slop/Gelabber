#!/bin/sh
# usage: packaging/flatpak/test.sh ARCHIVE : makes the Flatpak of an archive for this processor in a fresh container and
# plays `repo.sh test` with it. The container is privileged, because a Flatpak makes a sandbox of its own. With OUT a
# picture goes there. It loads about 1 GB from Flathub.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
archive=${1:?usage: test.sh ARCHIVE}
version=$(sed -n 's/^pub const RELEASE: str = "\(.*\)"$/\1/p' "$here/../../model/release.blood")
box=$(docker run -d --init --privileged debian:trixie-slim sleep 3600)
trap 'docker rm -f "$box" >/dev/null' EXIT
docker exec -e DEBIAN_FRONTEND=noninteractive "$box" sh -euc 'apt-get update -qq; apt-get install -y -qq --no-install-recommends >/dev/null \
    flatpak flatpak-builder ostree gpg gpg-agent appstream desktop-file-utils python3 curl ca-certificates dbus dbus-daemon \
    xvfb xdotool x11-utils imagemagick; mkdir /t'
docker cp "$here/." "$box:/t/flatpak"; docker cp "$archive" "$box:/t/app.tar.gz"
ok=0
docker exec "$box" sh -euc "/t/flatpak/repo.sh build $version /t/app.tar.gz /t/out; /t/flatpak/repo.sh test /t/out /t/app.tar.gz" || ok=1
if [ -n "${OUT:-}" ]; then mkdir -p "$OUT"; docker exec "$box" sh -c 'cat /tmp/flatpak.png' > "$OUT/flatpak.png" || true; fi
exit $ok
