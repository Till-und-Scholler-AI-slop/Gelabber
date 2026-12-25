#!/usr/bin/env python3
"""usage: tools/plant.py PACKAGE_DIR... [--count 300] [--seed 1] [--shares srv=100,app=100] : plants many defects at once, each behind a switch.
       tools/plant.py --drop FILE:LINE... : takes some of them back
       tools/plant.py --patch N PROGRAM COPY : copies a program with defect N on
       tools/plant.py --turn N : turns N on in the source, for the tests; 0 turns all off
       tools/plant.py --note : makes the source write down every defect that a test goes through, and turns all off

Every chosen line becomes `if fault.on(17) { the defect } else { the line }`, so that one build has all of them.
`tools/mutate.py` compiles anew for each defect, which takes minutes. Run this only in a copy of the tree that nobody lands
from; `git checkout . && git clean -fd fault` there takes everything back.

Which one is on stands in a text of the program: the language lets no plain function read a file or a variable. `--patch`
changes it in a built program, and `--turn` in the source, where only that one function is compiled anew.

Writes .out/faults.tsv: number, place, kind, before, after. A line that cannot stand behind a switch is left out (a piece of a
longer statement, a pattern that names something, a line of a longer text). What the compiler refuses, `--drop` takes back.
After `--note`, `blood test --show-output FILES...` shows under each test the numbers of the places it goes through: only those
tests can find that defect. A test needs BLOOD_NO_VERDICT_CACHE=1 for that, or it answers from memory."""
import argparse, os, random, re, shutil, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mutate import ROOT, sites

LIST = ".out/faults.tsv"
PACKAGE = '/// One planted defect at a time.\nPackage { name: "fault" }\n'
MARK = "GELABBER-FAULT-%04d"
SWITCH = """/// One planted defect at a time.
namespace fault

const CHOSEN: str = "GELABBER-FAULT-0000, a text that is too long to stand inside of the value"

/// Whether the defect with this number is on.
@inline(never)
pub fn on(n: u64) -> bool {
    let chosen: u64 = 0
    for i in 15..19u64 { chosen = chosen * 10 + (CHOSEN.byte(i.black_box()) - '0').to_u64() }
    n == chosen
}
"""
NOTE = """/// Where a defect is planted.
namespace fault

pub fn on(n: u64) -> bool { dbg(n) == 0 }
"""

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
    # A field of a type, or several fields of a value.
    if m and (at_zero(old, " = ") or at_zero(old[:-1], ", ")): return None
    if m: return piece(m.end(), len(old))
    if re.match(r"(const|priv const|pub const)\b", old): return None
    return f"if {on} {{ {new} }} else {{ {old} }}"

def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("packages", nargs="*"); p.add_argument("--count", type=int, default=300); p.add_argument("--seed", type=int, default=1)
    p.add_argument("--shares", default="")
    p.add_argument("--drop", nargs="+", default=[])
    p.add_argument("--patch", nargs=3); p.add_argument("--turn", type=int); p.add_argument("--note", action="store_true")
    a = p.parse_args()
    if a.patch: return patch(int(a.patch[0]), a.patch[1], a.patch[2])
    os.chdir(ROOT)
    if a.drop: return drop(a.drop)
    if a.turn is not None or a.note:
        with open("fault/fault.blood", "w") as f: f.write(NOTE if a.note else SWITCH.replace(MARK % 0, MARK % a.turn))
        return
    if subprocess.run(["git", "status", "--porcelain", "."], stdout=subprocess.PIPE, text=True, check=True).stdout: sys.exit("commit first: the worktree has changes")
    todo, lines, whole = [], {}, 0
    for d in a.packages:
        for f in sorted(os.listdir(d)):
            path = os.path.join(d, f)
            # How something looks is for eyes, and one wrong word in a list of words for nobody.
            if not f.endswith(".blood") or f.endswith("_tests.blood") or f in ("package.blood", "look.blood", "common.blood"): continue
            lines[path] = open(path).read().split("\n")
            all_ = sites(path); whole += len(all_)
            inside, open_ = set(), False
            for n, l in enumerate(lines[path]):
                if open_: inside.add(n)
                if l.count('"""') % 2: open_ = not open_
            before = lambda n: next((x for x in reversed(lines[path][:n]) if x.strip()), "")
            for n, kind, new in all_:
                if n in inside: continue
                if re.search(r"( (&&|\|\||\+|-|=|==|\?\?)|\()$", before(n).split(" // ")[0].rstrip()): continue
                if switched(lines[path][n].split(" // ")[0].rstrip(), new, 0): todo.append((path, n, kind, new))
    # Where few lines are, few defects are, as with one after the other. One line gets one.
    random.Random(a.seed).shuffle(todo)
    taken, rows = set(), []
    room = {k: int(v) for k, v in (x.split("=") for x in a.shares.split(",") if x)}
    for path, n, kind, new in todo:
        if len(rows) == a.count: break
        top = path.split("/")[0]
        if (path, n) in taken or room.get(top, 1) == 0: continue
        if top in room: room[top] -= 1
        taken.add((path, n)); k = len(rows) + 1
        old = lines[path][n]; code = old.split(" // ")[0].rstrip()
        lines[path][n] = old[:len(old) - len(old.lstrip())] + switched(code, new, k)
        rows.append((str(k), f"{path}:{n + 1}", kind, old.strip(), new.strip()))
    for path in {r[1].split(":")[0] for r in rows}:
        with open(path, "w") as f: f.write("\n".join(lines[path]))
    os.makedirs("fault", exist_ok=True); os.makedirs(".out", exist_ok=True)
    with open("fault/package.blood", "w") as f: f.write(PACKAGE)
    with open("fault/fault.blood", "w") as f: f.write(SWITCH)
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

def patch(n, program, copy):
    data = open(program, "rb").read(); mark = (MARK % 0).encode()
    if data.count(mark) != 1: sys.exit(f"{program} has no switch, or one that is on")
    with open(copy, "wb") as f: f.write(data.replace(mark, (MARK % n).encode()))
    shutil.copymode(program, copy)
    if sys.platform == "darwin": subprocess.run(["codesign", "-s", "-", "-f", copy], check=True, stderr=subprocess.DEVNULL)

if __name__ == "__main__": main()
