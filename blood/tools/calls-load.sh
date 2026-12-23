#!/bin/sh
# usage: tools/calls-load.sh [flags of `calls load`] : a call over real sockets on this machine, with
# the processor time that the server needed. Build first: tools/build.sh calls.main
set -eu
cd "$(dirname "$0")/.."
http=24480; udp=24433
.out/calls serve --http $http --udp $udp > /dev/null &
server=$!
trap 'kill $server 2>/dev/null || true' EXIT
i=0
until curl -s "http://127.0.0.1:$http/news" > /dev/null; do i=$((i + 1)); [ $i -lt 50 ] || { echo "the server does not answer"; exit 1; }; sleep 0.1; done
start=$(date +%s)
.out/calls load --http $http --udp $udp "$@"
echo "server: $(ps -o time= -p $server | tr -d ' ') of processor time in $(($(date +%s) - start)) s, $(($(ps -o rss= -p $server) / 1024)) MB"
curl -s "http://127.0.0.1:$http/stop" > /dev/null
wait $server
trap - EXIT
