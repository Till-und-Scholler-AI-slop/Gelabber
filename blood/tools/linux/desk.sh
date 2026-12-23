#!/bin/sh
# usage: tools/linux/desk.sh SCRIPT.py : plays a script on a Linux desktop of its own, inside a container that has the
# programs of tools/linux/Dockerfile.desk, from /w with both programs built. Pictures and logs go to /tmp/desk.
set -eu
cd "$(dirname "$0")/../.."
rm -rf /tmp/desk; mkdir -p /tmp/desk/home
export DISPLAY=:77 HOME=/tmp/desk/home XDG_RUNTIME_DIR=/tmp/desk PYTHONPATH=tools/linux LANG=de_DE.UTF-8
Xvfb :77 -screen 0 1400x900x24 >/dev/null 2>&1 & x=$!
trap 'kill $x' EXIT
until xdotool getmouselocation >/dev/null 2>&1; do :; done
openbox >/tmp/desk/openbox.log 2>&1 &
dbus-run-session -- python3 "$1"
