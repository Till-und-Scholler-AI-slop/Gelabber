#!/usr/bin/env python3
"""usage: tools/parts.py : complains about a package with tests that no part of tools/all.sh runs. Without it a new package
is tested by its author and never again."""
import os, re, sys
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
# These reach the sound service of a Mac, and the canaries fail on purpose.
OUT = {"media/mac", "host/calls_mac", "tools/canary"}
with open("tools/all.sh", encoding="utf-8") as f: script = re.sub(r"(?m)^\s*#.*$", "", f.read())
runs = [l for l in script.splitlines() if re.search(r"\bplain\b|\btest\b", l) and "plain()" not in l]
named = {w for l in runs for w in l.replace('"', " ").split()}
missing, tested = [], 0
for base, dirs, files in os.walk("."):
    dirs[:] = sorted(d for d in dirs if not d.startswith(".") and d != "node_modules")
    if "package.blood" not in files: continue
    package = os.path.relpath(base)
    if any(package == o or package.startswith(o + "/") for o in OUT): continue
    above = package.split("/")
    named_whole = any("/".join(above[:n]) in named for n in range(1, len(above) + 1))
    count = here = 0
    for f in files:
        if f.endswith(".blood"):
            with open(os.path.join(base, f), encoding="utf-8") as text: n = len(re.findall(r'(?m)^\s*test "', text.read()))
            here += n
            if f"{package}/{f}" not in named: count += n
    tested += here > 0
    if count and not named_whole: missing.append(f"{package}: {count} tests that no part of tools/all.sh runs")
print("\n".join(missing) or f"ok: every one of {tested} packages with tests is in a part of tools/all.sh")
sys.exit(bool(missing or not tested))
