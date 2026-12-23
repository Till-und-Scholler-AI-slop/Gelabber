#!/usr/bin/env python3
"""usage: tools/mutate.py PACKAGE_DIR... [--suite NAME=TARGET[,TARGET...]]... [--count 60] [--seed 1] [--jobs 3] [--out FILE.tsv]

Plants one small defect after the other into the packages, each in a copy of this folder, and asks each suite whether it
notices. Without --suite there is one, `own`: the tests of the packages themselves. Prints a table with one line per defect
and, for each suite, how many it found. A defect that does not compile is replaced by another. Some defects change nothing
that anybody could see (a buffer one larger); read the ones that got away before you call them holes."""
import argparse, os, random, re, shutil, subprocess, sys, tempfile, threading

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
OUT_OF_ORDER = re.compile(r"^\s*(//|///|namespace |@|pub use |use |test )")
CALL = re.compile(r"^\s*[a-z][\w.]*(\[[^\]]*\][\w.]*)*\(.*\)\??$")
GUARD = re.compile(r"^\s*if .*\{ (fail|return|continue|break)\b.*\}$")
ASSIGN = re.compile(r"^\s*[a-z][\w.]*(\[[^\]]*\][\w.]*)* [+\-|]?= .*[^{(\[]$")
SWAPS = [
    ("compare", r" == ", " != "), ("compare", r" != ", " == "), ("edge", r" < ", " <= "), ("edge", r" <= ", " < "), ("edge", r" > ", " >= "), ("edge", r" >= ", " > "),
    ("logic", r" && ", " || "), ("logic", r" \|\| ", " && "), ("logic", r"\btrue\b", "false"), ("logic", r"\bfalse\b", "true"), ("logic", r"if !", "if "),
    ("sum", r" \+ ", " - "), ("sum", r" - ", " + "), ("sum", r"num\.min\(", "num.max("), ("sum", r"num\.max\(", "num.min("),
    ("number", r"(?<=[ (\[])\d+(?=[ )\],]|$)", lambda m: str(int(m.group()) + 1)),
    ("sql", r" AND ", " OR "), ("sql", r" DESC", " ASC"),
    ("option", r"\.is_some\(\)", ".is_none()"), ("option", r"\.is_none\(\)", ".is_some()"), ("option", r"\.is_empty\(\)", ".len() > 1"),
]

def sites(path):
    """Every defect this file can have: (line number, kind, new line)."""
    found = []
    for n, line in enumerate(open(path).read().split("\n")):
        if not line.strip() or OUT_OF_ORDER.match(line): continue
        code = line.split(" // ")[0].rstrip()
        indent = line[:len(line) - len(line.lstrip())]
        if GUARD.match(code): found.append((n, "guard gone", indent + "{}"))
        elif CALL.match(code): found.append((n, "call gone", indent + "{}"))
        elif ASSIGN.match(code) and not code.strip().startswith("let "): found.append((n, "assignment gone", indent + "{}"))
        if re.match(r"\s*(pub |priv )?(fn|struct|enum|layer|service|impl|trait|bundle)\b", code) and not re.search(r"\{ .* \}$", code): continue
        for kind, old, new in SWAPS:
            for m in re.finditer(old, code):
                if kind != "sql" and in_text(code, m.start()): continue
                found.append((n, kind, code[:m.start()] + (new(m) if callable(new) else new) + code[m.end():]))
    return found

def in_text(line, at):
    """Inside a quoted text, but outside of its ${...}."""
    quoted = depth = 0
    i = 0
    while i < at:
        c = line[i]
        if quoted and c == "\\": i += 1
        elif quoted and line[i:i + 2] == "${": depth, quoted, i = depth + 1, 0, i + 1
        elif not quoted and depth and c == "}": depth, quoted = depth - 1, 1
        elif c == '"': quoted ^= 1
        i += 1
    return bool(quoted)

def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("packages", nargs="+"); p.add_argument("--suite", action="append", default=[])
    p.add_argument("--count", type=int, default=60); p.add_argument("--seed", type=int, default=1)
    p.add_argument("--jobs", type=int, default=3); p.add_argument("--out")
    a = p.parse_args()
    os.chdir(ROOT)
    suites = [(s.split("=")[0], s.split("=")[1].split(",")) for s in a.suite] or [("own", a.packages)]
    todo = []
    for d in a.packages:
        for f in sorted(os.listdir(d)):
            if f.endswith(".blood") and not f.endswith("_tests.blood") and f != "package.blood":
                todo += [(os.path.join(d, f), *s) for s in sites(os.path.join(d, f))]
    total = len(todo)
    random.Random(a.seed).shuffle(todo)
    env = {k: v for k, v in os.environ.items() if not k.startswith("BLOOD_")} | {"BLOOD_JOBS": "4"}
    rows, lock = [], threading.Lock()
    top = tempfile.mkdtemp(prefix="gelabber-mutate-")
    def run(home, targets):
        """`found`, `missed`, or `refused` when it does not compile."""
        r = subprocess.run(["blood", "test", *targets], cwd=home, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
        last = re.findall(r"passed=(\d+) failed=(\d+) skipped=\d+ refused=(\d+)", r.stdout)
        if r.returncode == 0: return "missed"
        if not last or (int(last[-1][2]) and not int(last[-1][1])): return "refused"
        return "found"
    def worker(k):
        home = os.path.join(top, str(k))
        subprocess.run(["cp", "-c", "-R", ".", home] if sys.platform == "darwin" else ["cp", "--reflink=auto", "-R", ".", home], check=True)
        for name, targets in suites:
            if run(home, targets) != "missed": print(f"the suite {name} fails before any defect", flush=True); os._exit(2)
        while True:
            with lock:
                if len(rows) >= a.count or not todo: return
                path, n, kind, new = todo.pop()
            full = os.path.join(home, path)
            good = open(full).read()
            lines = good.split("\n"); old = lines[n]; lines[n] = new
            open(full, "w").write("\n".join(lines))
            got = []
            for name, targets in suites:
                got.append(run(home, targets))
                if got[-1] == "refused" and len(got) == 1: break
            open(full, "w").write(good)
            if got[0] == "refused": continue
            with lock:
                if len(rows) < a.count:
                    rows.append((f"{path}:{n + 1}", kind, *got, old.strip(), new.strip()))
                    print("\t".join(rows[-1][:2 + len(suites)]), "\t", old.strip()[:110], " => ", new.strip()[:110], flush=True)
    try:
        ts = [threading.Thread(target=worker, args=(k,)) for k in range(a.jobs)]
        for t in ts: t.start()
        for t in ts: t.join()
    finally: shutil.rmtree(top, ignore_errors=True)
    if a.out:
        with open(a.out, "w") as f:
            f.write("\t".join(["place", "kind", *(s[0] for s in suites), "before", "after"]) + "\n")
            for r in sorted(rows): f.write("\t".join(r) + "\n")
    print(f"{len(rows)} defects planted of {total} possible")
    for i, (name, _) in enumerate(suites):
        print(f"{name}: found {sum(r[2 + i] == 'found' for r in rows)} of {len(rows)}")
    if len(suites) > 1: print(f"together: found {sum('found' in r[2:2 + len(suites)] for r in rows)} of {len(rows)}")

main()
