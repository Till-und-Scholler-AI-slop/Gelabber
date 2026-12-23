#!/usr/bin/env python3
"""usage: tools/claims.py [--read] [ID...]

Holds the test titles that claim functions against docs/functions. Without ids it takes every claimed one. It complains
about an id that no list has or that decisions.tsv calls obsolete, a test that asserts nothing, a function with a client
side that no test of the client or of the whole claims, and the same for the server. --read prints the function with its
rules and the whole tests below it, for the question no script can answer: whether they show it. Exit 1 with a complaint."""
import csv, glob, os, re, sys
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
AREAS = ("accounts", "messages", "operations", "servers", "shell", "voice")
# Where a test can show each side. Tests of `app/play` and the edge drive both.
SIDES = {
    "client": ("app", "host", "view", "kit", "lang", "mark", "media", "call", "dsp", "opus", "sfu", "outside", "tools", "sim"),
    "server": ("srv", "edge", "store", "jobs", "rights", "host/gelabber", "app/play", "media", "sfu", "model", "mark", "upload", "outside", "sim"),
}
read = "--read" in sys.argv
wanted = [a for a in sys.argv[1:] if not a.startswith("--")]
functions, obsolete = {}, {}
for a in AREAS:
    with open(f"docs/functions/{a}.tsv", encoding="utf-8") as f:
        for row in csv.reader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
            if row and row[0] != "id": functions[row[0]] = row
with open("docs/functions/decisions.tsv", encoding="utf-8") as f:
    for row in csv.reader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
        if len(row) > 2 and row[1] == "obsolete": obsolete[row[0]] = row[2]
merged = {}
with open("docs/functions/merge-notes.tsv", encoding="utf-8") as f:
    for row in csv.reader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
        if len(row) > 2: merged.setdefault(row[1], []).append(f"{row[0]}: {row[2]}")
TITLE = re.compile(r'^( *)test\(?\s*"((?:[A-Z]+-\d+ )+)(.*)$')
claims = {}
for path in sorted(glob.glob("**/*.blood", recursive=True) + glob.glob("**/*.test.mjs", recursive=True)):
    if path.startswith(("third/", ".")) or "/node_modules/" in path: continue
    lines = open(path, encoding="utf-8").read().split("\n")
    for i, line in enumerate(lines):
        m = TITLE.match(line)
        if not m: continue
        end = i + 1
        while end < len(lines) and not re.match(r"^" + m[1] + r"[})]", lines[end]): end += 1
        body = "\n".join(lines[i:end + 1])
        for id in m[2].split(): claims.setdefault(id, []).append((path, i + 1, body))
bad = 0
def complain(id, why):
    global bad
    bad += 1
    print(f"{id}: {why}")
for id in wanted or sorted(claims):
    tests = claims.get(id, [])
    if id not in functions: complain(id, f"no such function, claimed in {tests[0][0] if tests else '-'}"); continue
    if id in obsolete and tests: complain(id, f"called obsolete ({obsolete[id]}) and still claimed in {tests[0][0]}")
    if not tests: complain(id, "no test claims it"); continue
    for path, line, body in tests:
        if "assert" not in body and "expect" not in body: complain(id, f"{path}:{line} asserts nothing in its own body")
    for side, dirs in SIDES.items():
        if side in functions[id][1].split("+") and not any(p.startswith(tuple(d + "/" for d in dirs)) for p, _, _ in tests):
            complain(id, f"has a {side} side, but only {', '.join(sorted({p for p, _, _ in tests}))} claims it")
    if read:
        print(f"\n=== {id} [{functions[id][1]}] {functions[id][2]}\n    rules: {functions[id][3]}")
        for note in merged.get(id, []): print(f"    also {note}")
        for path, line, body in tests: print(f"--- {path}:{line}\n{body}")
print(f"{len(claims)} functions claimed, {bad} complaints")
sys.exit(1 if bad else 0)
