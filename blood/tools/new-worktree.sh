#!/bin/sh
# usage: tools/new-worktree.sh DIR BRANCH : a worktree of its own for one agent, with a warm store.
# Run it in the main checkout after `blood check && blood test` there, while no blood command runs in it.
set -eu
dir=${1:?usage: tools/new-worktree.sh DIR BRANCH} branch=${2:?}
top=$(git rev-parse --show-toplevel) here=$(git rev-parse --show-prefix)
git worktree add -q -b "$branch" "$dir" && dir=$(cd "$dir" && pwd)
if [ -d "$top/${here}.blood" ]; then
  if [ "$(uname)" = Darwin ]; then cp -c -R "$top/${here}.blood" "$dir/${here}.blood"; else cp --reflink=auto -R "$top/${here}.blood" "$dir/${here}.blood"; fi
fi
cd "$dir/$here" && . tools/env.sh && tools/native.sh && blood check
