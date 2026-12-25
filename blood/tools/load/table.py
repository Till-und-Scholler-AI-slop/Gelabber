#!/usr/bin/env python3
"""usage: table.py [results.jsonl] : the median of the runs for each part, and the lowest and highest in brackets where they are apart."""
import collections, json, os, statistics, sys

rows = {}
for l in open(sys.argv[1] if len(sys.argv) > 1 else os.path.expanduser("~/.local/share/gelabber-blood/measure/load/results.jsonl")):
    d = json.loads(l)
    if d["part"] in ("start", "end") or not d["run"]: continue
    # The last line of a run counts, so that a part that something disturbed can be measured again.
    rows[(d["where"], d["part"], d.get("people"), d.get("readers"), d.get("rate"), d["side"], d["run"])] = d

def flat(d, at=""):
    for k, v in d.items():
        if isinstance(v, dict): yield from flat(v, f"{at}{k}.")
        elif isinstance(v, (int, float)) and k not in ("at", "people", "readers", "rate"): yield at + k, v
groups = collections.defaultdict(lambda: collections.defaultdict(list))
for (where, part, people, readers, rate, side, run), d in rows.items():
    for k, v in flat(d): groups[(where, part, people or 0, readers or 0, rate or 0)][(k, side)].append(v)
def shown(v):
    if not v: return "-"
    f = lambda x: f"{x:.0f}" if abs(x) >= 100 else f"{x:.2f}".rstrip("0").rstrip(".")
    m, lo, hi = statistics.median(v), min(v), max(v)
    return f(m) if hi - lo <= abs(m) * 0.1 else f"{f(m)} ({f(lo)}-{f(hi)})"
SKIP = ("broken", "own_", "n", "seconds", "first_quarter", "last_quarter", "frames", "frame_bytes", "expected", "sent", "delivered", "vm_cpu", "first_back", "half_back", "last_back", "last_loaded", "max")
for key in sorted(groups, key=str):
    where, part, people, readers, rate = key
    print(f"\n{where} {part}" + (f", {people} people" if people else "") + (f", {readers} readers, {rate:g}/s" if readers else ""))
    g = groups[key]
    for k in dict.fromkeys(k for k, _ in g):
        if any(k.split(".")[-1].startswith(s) if len(s) > 1 else k.split(".")[-1] == s for s in SKIP) and not k.startswith("after_ready"): continue
        print(f"  {k:32} blood {shown(g.get((k, 'blood'))):26} rust {shown(g.get((k, 'rust')))}   n={len(g.get((k, 'blood'), []))},{len(g.get((k, 'rust'), []))}")
