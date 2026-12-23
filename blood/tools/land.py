#!/usr/bin/env python3
"""usage: tools/land.py : brings your committed work onto experimental/blood-rewrite, one agent after the other.

Takes a lock, merges the shared branch into yours, renews package.lock, runs tools/all.sh, and moves the shared branch
to your commit. Exit 1 with a conflict or a failing test: put it right in your worktree, commit, and run it again."""
import fcntl, os, subprocess, sys, time
SHARED = "experimental/blood-rewrite"
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
def out(*a): return subprocess.run(a, stdout=subprocess.PIPE, text=True, check=True).stdout.strip()
def ok(*a, **k): return subprocess.run(a, **k).returncode == 0
def stop(why): print(why); sys.exit(1)
branch = out("git", "branch", "--show-current")
if not branch.startswith("experimental/blood-") or branch == SHARED: stop(f"run it in your own worktree, not on {branch!r}")
if out("git", "status", "--porcelain"): stop("commit first: the worktree has changes")
outside = [f for f in out("git", "diff", "--name-only", f"{SHARED}...HEAD").splitlines() if not f.startswith("blood/")]
if outside: stop(f"only files under blood/ may change, not {outside[:5]}")
home = next((b.splitlines()[0][9:] for b in out("git", "worktree", "list", "--porcelain").split("\n\n") if f"branch refs/heads/{SHARED}" in b), None)
if not home: stop(f"no worktree holds {SHARED}")
with open(os.path.join(out("git", "rev-parse", "--path-format=absolute", "--git-common-dir"), "blood-land.lock"), "w") as lock:
    start = time.time()
    fcntl.flock(lock, fcntl.LOCK_EX)
    if time.time() - start > 1: print(f"waited {time.time() - start:.0f} s for others")
    if not ok("git", "merge", "--no-edit", "-q", SHARED):
        stop("conflict: resolve it, `git add`, `git commit --no-edit`, then run tools/land.py again")
    if not ok("blood", "pkg", "lock", stdout=subprocess.DEVNULL): stop("`blood pkg lock` fails, see above")
    if out("git", "status", "--porcelain", "package.lock"):
        subprocess.run(["git", "commit", "-q", "package.lock", "-m", "chore(blood): renew package.lock (GEL-759)", "-m", "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"], check=True)
    if not ok("tools/all.sh"): stop("not landed: a check or test fails with everybody's work together")
    if not ok("git", "-C", home, "merge", "--ff-only", "-q", branch): stop(f"the shared worktree {home} does not take it; tell the lead")
    print("landed", out("git", "log", "--oneline", "-1"))
