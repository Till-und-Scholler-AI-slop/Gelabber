#!/bin/sh
# usage: tools/third.sh OLD NEW : carries our changes in third/ from one Blood source tree to the next, and writes third/patches.
# OLD and NEW are unpacked sources: curl -L https://codeload.github.com/anomalyco/blood/tar.gz/refs/tags/vX | tar -xz
# It merges like git does. With a conflict it names a folder: resolve and commit there, then run
# tools/third.sh --take FOLDER. With OLD = NEW it only writes the patches again, after a change in third/.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
packages="quic h3 abi ui"
layout() { # what we take of a source tree, under the names that it has here
    rsync -a --delete "$1/pkg/quic" "$1/pkg/http/h3" .
    rsync -a --delete --delete-excluded --exclude '*_tests.blood' --exclude export_tests --exclude /ui/terminal --exclude /ui/android \
        --exclude /ui/web --exclude /ui/examples --exclude /ui/ios --exclude /ui/inbox "$1/pkg/abi" "$1/pkg/ui" .
    grep -rl 'http\.h3' h3 | xargs perl -pi -e 's/http\.h3/h3/g'
}
ours() { for p in $packages; do rsync -a --delete --exclude native --exclude .blood --exclude .out "$1/$p/" "$2/$p/"; done; }
take() {
    ours . "$here/third"
    for p in $packages; do
        git diff --no-color --no-ext-diff new HEAD -- "$p" > "$here/third/patches/$p.patch"
        [ -s "$here/third/patches/$p.patch" ] || rm "$here/third/patches/$p.patch"
    done
}
if [ "${1:-}" = --take ]; then cd "$2" && take && exit; fi
old=$(cd "${1:?usage: tools/third.sh OLD NEW}" && pwd) new=$(cd "${2:?}" && pwd)
work=$(mktemp -d); cd "$work"; git init -q; git config user.name third; git config user.email third@example.invalid; git config merge.conflictStyle diff3
layout "$old"; git add -A .; git commit -qm old; git branch new
ours "$here/third" .; git add -A .; git commit -qm ours --allow-empty
git checkout -q new; layout "$new"; git add -A .; git commit -qm new --allow-empty; git checkout -q -
git merge -q -m merged new || { echo "conflicts: resolve and commit in $work, then tools/third.sh --take $work"; exit 1; }
take; cd "$here"; rm -rf "$work"
