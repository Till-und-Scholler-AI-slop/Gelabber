#!/usr/bin/env python3
"""Refuses a use of a package that the manifest does not declare, and cycles between packages.
Blood accepts both inside a workspace (anomalyco/blood#1601). usage: tools/deps.py (in the workspace root)"""
import json, os, re, subprocess, sys
names, declared = {}, {}
for base, dirs, files in os.walk("."):
    dirs[:] = [d for d in dirs if not d.startswith(".") and d not in ("canary", "node_modules")]
    if "package.blood" in files:
        text = re.sub(r"//.*", "", open(os.path.join(base, "package.blood")).read())
        name = re.search(r'\bname:\s*"([^"]+)"', text).group(1)
        names[os.path.relpath(base)] = name
        declared[name] = set(re.findall(r'\bDep\s*\{\s*name:\s*"([^"]+)"', text))
def owner(path):
    while path and path not in names: path = os.path.dirname(path)
    return names.get(path)
run = subprocess.run(["blood", "map", "--deps", "--json", "--limit", "1000000"], stdout=subprocess.PIPE, text=True)
if run.returncode: sys.exit("blood map fails, and `blood check` says why: " + run.stdout[-3000:])
graph, bad = {}, []
for edge in json.loads(run.stdout)["deps"]:
    a, b = owner(edge["from"]), owner(edge["to"])
    if a and b and a != b: graph.setdefault(a, set()).add(b)
for a in sorted(graph):
    for b in sorted(graph[a] - declared[a]): bad.append(f'{a} uses {b}: add `Dep {{ name: "{b}" }}` to the manifest of {a}, or remove the use')
def reach(start, seen):
    for n in graph.get(start, ()):
        if n not in seen: seen.add(n); reach(n, seen)
    return seen
ring = sorted(n for n in graph if n in reach(n, set()))
if ring: bad.append(f"cycle between {', '.join(ring)}: move the shared part into a package below them")
print("\n".join(bad) or f"ok: {sum(map(len, graph.values()))} uses between {len(names)} packages, all declared, no cycle")
sys.exit(bool(bad))
