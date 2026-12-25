#!/usr/bin/env python3
"""usage: tools/plant.py PACKAGE_DIR... [--count 300] [--seed 1] : plants many defects at once, each behind a switch.
       tools/plant.py --ask NAME [--only 1,5,9] [--at-once 2] [--limit 300] -- COMMAND... : runs it once with each defect on

Every chosen line becomes `if fault.on(17) { the defect } else { the line }`, so that one build has all of them, and the variable
GELABBER_FAULT=17 turns one on. `tools/mutate.py` compiles anew for each defect, which takes minutes. Run this only in a copy
of the tree that nobody lands from; `git checkout . && git clean -fd fault` there takes everything back.

Writes .out/faults.tsv: number, place, kind, before, after. A line that cannot stand behind a switch is left out (a piece of a longer
statement, a pattern that names something). What the compiler refuses, `tools/plant.py --drop FILE:LINE...` takes back. `--ask` writes .out/faults-NAME.tsv, a line per defect:
number, found or missed, seconds. It asks first without any defect, because a command that fails anyway finds nothing, and goes on
where it was stopped. In the command stands {package} for the folder of the defect. A test needs BLOOD_NO_VERDICT_CACHE=1, or it
answers from memory; this sets it."""
import argparse, os, random, re, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mutate import ROOT, sites

LIST = ".out/faults.tsv"

def parts(code):
    """[(depth before the character, character, in a text)]"""
    out, depth, quoted, nested, i = [], 0, False, [], 0
    while i < len(code):
        c = code[i]
        if quoted:
            out.append((depth, c, True))
            if c == "\\": i += 1; out.append((depth, code[i], True)) if i < len(code) else None
            elif code[i:i + 2] == "${": nested.append(depth); quoted = False; i += 1; out.append((depth, "{", True)); depth += 1
            elif c == '"': quoted = False
        else:
            if c in ")]}":
                depth -= 1
                if c == "}" and nested and nested[-1] == depth: nested.pop(); quoted = True
            out.append((depth, c, False) if not (c == "}" and quoted) else (depth, c, True))
            if c in "([{": depth += 1
            if c == '"': quoted = True
            elif c == "'" and (m := re.match(r"'(\\.|[^'])'", code[i:])):
                for x in m.group()[1:]: out.append((depth, x, True))
                i += len(m.group()) - 1
        i += 1
    return out, depth, quoted

def at_zero(code, what):
    p, _, _ = parts(code)
    return [i for i in range(len(code) - len(what) + 1) if code.startswith(what, i) and p[i][0] == 0 and not p[i][2]]

def switched(old, new, n):
    """The line with both, or None."""
    old, new, on = old.strip(), new.strip(), f"fault.on({n})"
    p, depth, quoted = parts(old)
    if quoted or len(p) != len(old): return None
    def piece(a, b):
        """The defect lies in old[a:b], an expression."""
        tail = len(old) - b
        if old[:a] != new[:a] or old[b:] != new[len(new) - tail:] or old[a:b].strip() == "": return None
        bad = new[a:len(new) - tail].strip()
        return f"{old[:a]}if {on} {{ {bad} }} else {{ {old[a:b].strip()} }}{old[b:]}"
    if depth == 1 and old.endswith("{"):
        m = re.match(r"(\} else )?(if|while|match) |(for .+? in )", old)
        if not m: return None
        got = piece(m.end(), len(old) - 2)
        return got and got[:m.end()] + "(" + got[m.end():-2] + ") {"
    if depth or min(d for d, _, _ in p) < 0: return None
    if re.match(r"(&&|\|\||\.|\+ |- |\?|\||,|else\b|\}|case )", old) or re.search(r"( (&&|\|\||\+|-|=|==|\?\?)|[(\[{,])$", old): return None
    if new == "{}": return f"if !{on} {{ {old} }}"
    if re.match(r"(pub |priv )?fn ", old):
        a = [i for i in at_zero(old, "{")]
        return piece(a[-1] + 2, len(old) - 2) if a and old.endswith(" }") else None
    if old.startswith("let "):
        a = at_zero(old, " = ")
        if not a: return None
        b = at_zero(old, " else {")
        return piece(a[0] + 3, b[0] if b and not re.match(r"let \S+ = if ", old) and not re.match(r"let \w+: .* = if ", old) else len(old))
    arrow = at_zero(old, " => ")
    if arrow:
        return piece(arrow[0] + 4, len(old))
    m = re.match(r"\w+: (?!:)", old)
    if m: return piece(m.end(), len(old))
    if re.match(r"(const|priv const|pub const)\b", old): return None
    return f"if {on} {{ {new} }} else {{ {old} }}"

def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("packages", nargs="*"); p.add_argument("--count", type=int, default=300); p.add_argument("--seed", type=int, default=1)
    p.add_argument("--drop", nargs="+", default=[])
    p.add_argument("--ask"); p.add_argument("--only", default=""); p.add_argument("--at-once", type=int, default=2); p.add_argument("--limit", type=int, default=300)
    at = sys.argv.index("--") if "--" in sys.argv else len(sys.argv)
    a = p.parse_args(sys.argv[1:at])
    os.chdir(ROOT)
    if a.drop: return drop(a.drop)
    if a.ask: return ask(a.ask, sys.argv[at + 1:], {x for x in a.only.split(",") if x}, a.at_once, a.limit)
    if subprocess.run(["git", "status", "--porcelain", "."], stdout=subprocess.PIPE, text=True, check=True).stdout: sys.exit("commit first: the worktree has changes")
    todo, lines, whole = [], {}, 0
    for d in a.packages:
        for f in sorted(os.listdir(d)):
            path = os.path.join(d, f)
            if not f.endswith(".blood") or f.endswith("_tests.blood") or f == "package.blood": continue
            lines[path] = open(path).read().split("\n")
            all_ = sites(path); whole += len(all_)
            before = lambda n: next((x for x in reversed(lines[path][:n]) if x.strip()), "")
            for n, kind, new in all_:
                if re.search(r"( (&&|\|\||\+|-|=|==|\?\?)|\()$", before(n).split(" // ")[0].rstrip()): continue
                if switched(lines[path][n].split(" // ")[0].rstrip(), new, 0): todo.append((path, n, kind, new))
    # Where few lines are, few defects are, as with one after the other. One line gets one.
    random.Random(a.seed).shuffle(todo)
    taken, rows = set(), []
    for path, n, kind, new in todo:
        if len(rows) == a.count: break
        if (path, n) in taken: continue
        taken.add((path, n)); k = len(rows) + 1
        old = lines[path][n]; code = old.split(" // ")[0].rstrip()
        lines[path][n] = old[:len(old) - len(old.lstrip())] + switched(code, new, k)
        rows.append((str(k), f"{path}:{n + 1}", kind, old.strip(), new.strip()))
    for path in {r[1].split(":")[0] for r in rows}:
        with open(path, "w") as f: f.write("\n".join(lines[path]))
    os.makedirs("fault", exist_ok=True); os.makedirs(".out", exist_ok=True)
    with open("fault/package.blood", "w") as f: f.write('/// One planted defect at a time.\nPackage { name: "fault" }\n')
    with open("fault/fault.blood", "w") as f:
        f.write('namespace fault\n\n/// Whether the defect with this number is on.\npub fn on(n: u64) -> bool {\n    let text = provide { std.sys.EnvSys } { std.sys.Env.var("GELABBER_FAULT") }\n    text is .Some(s) && s == "$n"\n}\n')
    text = open("workspace.blood").read()
    with open("workspace.blood", "w") as f: f.write(text.replace('"rights",', '"rights", "fault",', 1))
    for d in a.packages:
        path = os.path.join(d, "package.blood"); text = open(path).read()
        text = re.sub(r"\n( *)deps: \[", r'\n\1deps: [Dep { name: "fault" }, ', text, count=1) if re.search(r"\n *deps: \[", text) else re.sub(r'(name: "[^"]+")', r'\1\n    deps: [Dep { name: "fault" }]', text, count=1)
        with open(path, "w") as f: f.write(text)
    write(rows)
    print(f"{len(rows)} defects behind switches; {len(todo)} of {whole} possible ones could be")

def write(rows):
    with open(LIST, "w") as f:
        for r in rows: f.write("\t".join(x.replace("\t", " ") for x in r) + "\n")

def drop(places):
    rows = [l.rstrip("\n").split("\t") for l in open(LIST)]
    left = []
    for r in rows:
        if r[1] not in places: left.append(r); continue
        path, n = r[1].rsplit(":", 1); lines = open(path).read().split("\n"); now = lines[int(n) - 1]
        lines[int(n) - 1] = now[:len(now) - len(now.lstrip())] + r[3]
        with open(path, "w") as f: f.write("\n".join(lines))
    write(left)
    print(f"{len(rows) - len(left)} taken back, {len(left)} left")

def ask(name, command, only, at_once, limit):
    rows = [l.rstrip("\n").split("\t") for l in open(LIST)]
    out = f".out/faults-{name}.tsv"
    done = {l.split("\t")[0] for l in open(out)} if os.path.exists(out) else set()
    def run(n, package):
        env = os.environ | {"BLOOD_NO_VERDICT_CACHE": "1", "GELABBER_FAULT": n}
        from_ = time.time()
        try: bad = subprocess.run([x.replace("{package}", package) for x in command], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=limit).returncode != 0
        except subprocess.TimeoutExpired: bad = True
        return bad, time.time() - from_
    todo = [r for r in rows if r[0] not in done and (not only or r[0] in only)]
    package = lambda r: os.path.dirname(r[1])
    with ThreadPoolExecutor(at_once) as ex:
        packages = sorted({package(r) for r in todo}) if any("{package}" in x for x in command) else [""]
        sick = {p for p, (bad, _) in zip(packages, ex.map(lambda p: run("0", p), packages)) if bad}
        if sick: sys.exit(f"fails without a defect too: {' '.join(sorted(sick)) or ' '.join(command)}")
        def one(r):
            bad, took = run(r[0], package(r))
            with open(out, "a") as f: f.write(f"{r[0]}\t{'found' if bad else 'missed'}\t{took:.0f}\n")
        list(ex.map(one, todo))
    got = [l.split("\t")[1] for l in open(out)]
    print(f"{name}: {got.count('found')} of {len(got)} found")

if __name__ == "__main__": main()
