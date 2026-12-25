#!/bin/sh
# usage: tools/full.sh [IMAGE] : every test in a fresh Linux container, as before a merge: tools/all.sh there, and the page in
# three browsers of Playwright's image. Nothing cached comes in, so no stale object can (anomalyco/blood#2519), and Linux is where
# the server runs. Its parts take turns, because one takes up to 9.4 GB: GELABBER_PARTS=2 MEMORY=20g is for a computer with more.
# On 25 December it took 33 minutes on a busy computer, with eight compilers at a time (GELABBER_JOBS): the server's part 553 s, and 1,845 s
# with the usual four.
# What each part said is in .out/full afterwards, also when one failed. Build tools/image.sh first: the browsers take its page.
set -eu
# The braces make the shell read all of it before it starts: it runs for half an hour, and somebody may edit it meanwhile.
{
cd "$(dirname "$0")/.."
box=blood-full-$$ bad=0
rm -rf .out/full; mkdir -p .out/full
trap 'docker rm -f "$box" >/dev/null 2>&1 || :' EXIT
flags=; [ "$(uname)" != Darwin ] || flags="--no-xattrs --no-mac-metadata"
start=$(date +%s)
docker create --name "$box" gelabber:latest >/dev/null
docker cp -q "$box:/srv/web" .out/full/web; docker rm "$box" >/dev/null; cp .out/full/web/demo/demo.wasm .out/full/
BLOOD_OUT="$PWD/.out/full" IN_DOCKER=1 tools/web-test.sh > .out/full/browsers.log 2>&1 & browsers=$!
docker run -d --init --memory "${MEMORY:-14g}" --memory-swap "${MEMORY:-14g}" -e GELABBER_PARTS="${GELABBER_PARTS:-1}" -e GELABBER_JOBS="${GELABBER_JOBS:-8}" -e GELABBER_ONCE=1 --name "$box" -w /w "${1:-blood-linux-desk:0.0.22}" sleep infinity >/dev/null
COPYFILE_DISABLE=1 tar $flags --exclude .blood --exclude .out --exclude .git --exclude node_modules -cf - . | docker exec -i "$box" tar -xf - --no-same-owner -C /w
# tools/as-one.py asks git for the files. The check fills the database that every part starts with.
docker exec "$box" sh -euc 'git init -q; . tools/env.sh; blood pkg fetch; tools/native.sh; blood check; tools/all.sh' > .out/full/all.log 2>&1 || bad=1
docker cp -q "$box:/w/.out/all" .out/full/parts || bad=1
docker exec "$box" grep -q '^oom_kill 0$' /sys/fs/cgroup/memory.events || echo "the container ran out of memory: give it more with MEMORY=18g, or fewer compilers with GELABBER_JOBS=4"
tail -80 .out/full/all.log
if wait "$browsers"; then echo "browsers: $(grep -o 'pass [0-9]*$' .out/full/browsers.log | tail -1)"; else bad=1; echo "browsers FAILED"; tail -60 .out/full/browsers.log; fi
echo "$(($(date +%s) - start)) s"
exit $bad
}
