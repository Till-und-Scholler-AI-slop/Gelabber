#!/bin/sh
# usage: tools/new-worktree.sh DIR BRANCH : a worktree of its own for one agent, checked once (16 s).
set -eu
dir=${1:?usage: tools/new-worktree.sh DIR BRANCH} branch=${2:?}
here=$(git rev-parse --show-prefix)
git worktree add -q -b "$branch" "$dir" && dir=$(cd "$dir" && pwd)
cd "$dir/$here" && . tools/env.sh && tools/native.sh && blood check
