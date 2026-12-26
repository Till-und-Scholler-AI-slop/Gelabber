#!/usr/bin/env python3
"""usage: tools/land.py : brings your committed work onto experimental/blood-rewrite. Run it in the background: it may wait.

Merges the shared branch into yours, puts your commit in a queue and waits for a lock. Whoever gets the lock lands for all who
wait: it merges their commits in the worktree blood-land, runs tools/all.sh there once, and moves the shared branch. When that
fails it tests its own commit alone, so nobody waits for somebody else's fault twice. At last your branch takes the shared one.
Exit 1 with a conflict or a failing test: put it right in your worktree, commit, and run it again."""
import fcntl, json, os, subprocess, sys
SHARED = "experimental/blood-rewrite"
TRAILER = "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
def out(*a, **k): return subprocess.run(a, stdout=subprocess.PIPE, text=True, check=True, **k).stdout.strip()
def ok(*a, **k): return subprocess.run(a, **k).returncode == 0
def stop(why): print(why); sys.exit(1)
if len(sys.argv) > 1: stop(__doc__)
branch = out("git", "branch", "--show-current")
if not branch.startswith("experimental/blood-") or branch == SHARED: stop(f"run it in your own worktree, not on {branch!r}")
if out("git", "status", "--porcelain"): stop("commit first: the worktree has changes")
outside = [f for f in out("git", "diff", "--name-only", f"{SHARED}...HEAD").splitlines() if not f.startswith("blood/")]
if outside: stop(f"only files under blood/ may change, not {outside[:5]}")
trees = {}
for block in out("git", "worktree", "list", "--porcelain").split("\n\n"):
    path = block.splitlines()[0][9:]
    trees[os.path.basename(path)] = path
    if f"branch refs/heads/{SHARED}" in block: trees["home"] = path
if "home" not in trees or "blood-land" not in trees: stop(f"a worktree with {SHARED} and one named blood-land must exist; tell the lead")
home, bench = trees["home"], trees["blood-land"]
common = out("git", "rev-parse", "--path-format=absolute", "--git-common-dir")
queue = os.path.join(common, "blood-land"); os.makedirs(queue, exist_ok=True)
name = branch.split("/")[-1]
def path(who, kind): return os.path.join(queue, f"{who}.{kind}")
def put(where, value):
    with open(where + ".new", "w") as f: json.dump(value, f)
    os.replace(where + ".new", where)
def take(where):
    try:
        with open(where) as f: return json.load(f)
    except FileNotFoundError: return None
def drop(where):
    try: os.remove(where)
    except FileNotFoundError: pass
def alive(pid):
    try: os.kill(pid, 0); return True
    except OSError: return False

def try_together(requests):
    """Merges these commits on top of the shared branch and tests the result: (landed, refused with a reason)."""
    git = lambda *a: ok("git", "-C", bench, *a, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    git("merge", "--abort")
    if not git("checkout", "-q", "--detach", "-f", SHARED): stop(f"{bench} cannot check out {SHARED}; tell the lead")
    merged, refused = [], {}
    for r in requests:
        if git("merge", "--no-edit", "-q", "-m", f"Merge {r['who']} (GEL-759)", "-m", TRAILER, r["commit"]): merged.append(r["who"])
        else:
            git("merge", "--abort")
            refused[r["who"]] = "conflict with work that landed while you waited: run tools/land.py again, it shows the conflict"
    if not merged: return [], refused
    here = os.path.join(bench, "blood")
    if not ok("blood", "pkg", "lock", cwd=here, stdout=subprocess.DEVNULL): return [], {**refused, **{w: "`blood pkg lock` fails after the merge" for w in merged}}
    if out("git", "status", "--porcelain", "package.lock", cwd=here):
        subprocess.run(["git", "commit", "-q", "package.lock", "-m", "chore(blood): renew package.lock (GEL-759)", "-m", TRAILER], check=True, cwd=here)
    print("testing", *merged, "together" if len(merged) > 1 else "", flush=True)
    r = subprocess.run(["tools/all.sh"], cwd=here, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    if r.returncode:
        with open(os.path.join(queue, "failed.log"), "w") as f: f.write(f"{merged}\n{r.stdout}")
        print("failed, see", f.name, flush=True)
    if r.returncode: return [], {**refused, **{w: r.stdout[-12000:] for w in merged}}
    print(r.stdout, end="", flush=True)
    if not ok("git", "-C", home, "merge", "--ff-only", "-q", out("git", "-C", bench, "rev-parse", "HEAD")): stop(f"the shared worktree {home} does not take it; tell the lead")
    return merged, refused

if not ok("git", "merge", "--no-edit", "-q", SHARED): stop("conflict: resolve it, `git add`, `git commit --no-edit`, then run tools/land.py again")
subprocess.run(["tools/trim.sh", os.environ.get("BLOOD_DB", "")], check=True)
drop(path(name, "answer"))
put(path(name, "request"), {"who": name, "commit": out("git", "rev-parse", "HEAD"), "pid": os.getpid(), "alone": False})
with open(os.path.join(common, "blood-land.lock"), "w") as lock:
    print("waiting for the landing lock", flush=True)
    fcntl.flock(lock, fcntl.LOCK_EX)
    answer = take(path(name, "answer"))
    if not answer:
        mine = take(path(name, "request"))
        others = []
        for f in sorted(os.listdir(queue)):
            r = take(os.path.join(queue, f)) if f.endswith(".request") else None
            if r and r["who"] != name and not r["alone"]:
                if alive(r["pid"]): others.append(r)
                else: drop(os.path.join(queue, f))
        landed, refused = try_together([mine] + ([] if mine["alone"] else others))
        if name not in landed and others and not mine["alone"] and len(refused) > 1:
            for r in others: put(path(r["who"], "request"), {**r, "alone": True})
            landed, refused = try_together([mine])
        for who in landed: put(path(who, "answer"), {"landed": True})
        for who, why in refused.items(): put(path(who, "answer"), {"landed": False, "why": why})
        for who in [*landed, *refused]: drop(path(who, "request"))
        answer = take(path(name, "answer"))
    drop(path(name, "answer"))
if not answer["landed"]: stop("not landed: " + answer["why"])
if not ok("git", "merge", "--no-edit", "-q", SHARED): stop("landed, but your branch does not take the shared one: merge it by hand")
print("landed", out("git", "log", "--oneline", "-1", SHARED))
