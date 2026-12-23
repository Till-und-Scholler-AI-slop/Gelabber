#!/usr/bin/env python3
"""usage: tools/land.py : brings your committed work onto experimental/blood-rewrite, one agent after the other.

Merges the shared branch into yours and runs tools/all.sh. Then it takes a lock. If somebody else landed meanwhile, it merges
again and tests the packages that either side changed. At last it moves the shared branch to your commit. Exit 1 with a
conflict or a failing test: put it right in your worktree, commit, and run it again."""
import fcntl, os, subprocess, sys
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
def merge():
    if not ok("git", "merge", "--no-edit", "-q", SHARED):
        stop("conflict: resolve it, `git add`, `git commit --no-edit`, then run tools/land.py again")
    if not ok("blood", "pkg", "lock", stdout=subprocess.DEVNULL): stop("`blood pkg lock` fails, see above")
    if out("git", "status", "--porcelain", "package.lock"):
        subprocess.run(["git", "commit", "-q", "package.lock", "-m", "chore(blood): renew package.lock (GEL-759)", "-m", "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"], check=True)
def packages(files):
    """The folders with a manifest that hold these files. Those that reach the system's sound stay out."""
    found = set()
    for f in files:
        d = os.path.dirname(os.path.relpath(f, "blood"))
        while d and not os.path.exists(os.path.join(d, "package.blood")): d = os.path.dirname(d)
        if d and not d.startswith("third/") and d not in ("tools/canary", "media/mac", "host/calls_mac"): found.add(d)
    return sorted(found)
def changed(a, b): return out("git", "diff", "--name-only", f"{a}...{b}").splitlines()
merge()
tested = out("git", "rev-parse", SHARED)
if not ok("tools/all.sh"): stop("not landed: a check or test fails with everybody's work together")
with open(os.path.join(out("git", "rev-parse", "--path-format=absolute", "--git-common-dir"), "blood-land.lock"), "w") as lock:
    fcntl.flock(lock, fcntl.LOCK_EX)
    if out("git", "rev-parse", SHARED) != tested:
        both = packages(changed(tested, SHARED) + changed(SHARED, "HEAD"))
        print("others landed meanwhile; testing", *both, flush=True)
        merge()
        if both and not ok("tools/gate.sh", *both, stdout=subprocess.DEVNULL): stop("not landed: run tools/gate.sh " + " ".join(both))
    if not ok("git", "-C", home, "merge", "--ff-only", "-q", branch): stop(f"the shared worktree {home} does not take it; tell the lead")
    print("landed", out("git", "log", "--oneline", "-1"))
