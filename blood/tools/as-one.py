#!/usr/bin/env python3
"""usage: tools/as-one.py FOLDER[:PART] ARGS... : runs `blood ARGS` where all packages below FOLDER are a single one called FOLDER.
Source tools/env.sh first: it says where databases are. Two at the same time need a PART each, any word: it gives them a mirror and a database of their own.

Blood links one test program per package and compiles all that it reaches again for each. The server has thirty packages on one
common core, so its tests took 648 s apart and 203 s as one. The packages stay what they are: this works in a mirror of the
workspace, .out/one-FOLDER-PART, and `blood check` with tools/deps.py watch over the borders in the real one."""
import os, re, shutil, subprocess, sys
(folder, _, part), args = sys.argv[1].partition(":"), sys.argv[2:]
one = f"one-{folder}-{part}".rstrip("-")
if "--update" in args: sys.exit("--update would change the mirror: run it in the workspace")
root = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")); os.chdir(root)
mirror = f".out/{one}"
def read(path):
    with open(path) as f: return f.read()
def write(path, text):
    if os.path.exists(path) and read(path) == text: return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f: f.write(text)

def block(text, at):
    """The end of the bracket that opens at `at`."""
    depth = 0
    for i in range(at, len(text)):
        depth += (text[i] in "[{") - (text[i] in "]}")
        if depth == 0: return i + 1
    sys.exit(f"{folder}: a bracket stays open")
def take(text, field):
    """(the text without this list of dependencies, {name: [its entries]})"""
    m = re.search(rf"\b{field}:\s*\[", text)
    if not m: return text, {}
    end, found, at = block(text, m.end() - 1), {}, m.end()
    while (at := text.find("Dep {", at, end)) >= 0:
        stop = block(text, at + 4); entry = text[at:stop]; at = stop
        found.setdefault(re.search(r'\bname:\s*"([^"]+)"', entry).group(1), []).append(entry)
    return text[:m.start()] + text[end:], found
def join(entries):
    """One entry with the abilities of all."""
    caps = sorted({c for e in entries for m in [re.search(r"\bcaps:\s*\[(.*?)\]", e)] if m for c in m.group(1).replace(" ", "").split(",") if c})
    bare = re.sub(r",?\s*\bcaps:\s*\[.*?\]", "", entries[0]).rstrip("} ")
    return bare + (f", caps: [{', '.join(caps)}]" if caps else "") + " }"
def lists(deps, tests): return f"deps: [{', '.join(join(e) for _, e in sorted(deps.items()))}]\n    test_deps: [{', '.join(join(e) for _, e in sorted(tests.items()))}]"

files = set(subprocess.run(["git", "ls-files", "-co", "--exclude-standard"], stdout=subprocess.PIPE, text=True, check=True).stdout.splitlines())
files = {f for f in files if os.path.isfile(f)}
def inside(name): return name == folder or name.startswith(folder + ".")

# Packages outside that stand on FOLDER stay out of the mirror: its tests cannot need them, and each would have to grant
# what all of FOLDER may do.
packages, needs = {}, {}
for f in files:
    if os.path.basename(f) == "package.blood":
        names = re.findall(r'\bname:\s*"([^"]+)"', re.sub(r"(?m)^\s*//.*\n?", "", read(f)))
        packages[os.path.dirname(f)], needs[names[0]] = names[0], set(names[1:])
above = set()
while more := {n for n in needs if not inside(n) and n not in above and any(inside(d) or d in above for d in needs[n])}: above |= more
out = {d for d, n in packages.items() if n in above}
def owner(f):
    while f and (f := os.path.dirname(f)) not in packages: pass
    return f
files = {f for f in files if owner(f) not in out}
made, deps, tests = {}, {}, {}
for f in sorted(files):
    if os.path.basename(f) != "package.blood": continue
    text = re.sub(r"(?m)^\s*//.*\n?", "", read(f))
    left, own = take(text, "deps"); left, own_tests = take(left, "test_deps")
    if f.startswith(folder + "/"):
        rest = re.sub(r'Package\s*\{|\}|\bname:\s*"[^"]+"|,', "", left).strip()
        if rest: sys.exit(f"{f}: tools/as-one.py does not know how to join {rest!r}")
        for of, to in ((own, deps), (own_tests, tests)):
            for n, e in of.items():
                if not inside(n): to.setdefault(n, []).extend(e)
        made[f] = None
if None not in made.values(): sys.exit(f"no package below {folder}/")
for n in set(deps) & set(tests): deps[n] += tests.pop(n)
made[f"{folder}/package.blood"] = f'Package {{\n    name: "{folder}"\n    {lists(deps, tests)}\n}}\n'
made["workspace.blood"] = read("workspace.blood").replace(f'"{folder}/*"', f'"{folder}"')
for d in out: made["workspace.blood"] = re.sub(rf'"{re.escape(d)}",?', "", made["workspace.blood"])

for base, dirs, names in os.walk(mirror):
    if base == mirror: dirs[:] = [d for d in dirs if d not in (".out",)]
    for n in names:
        f = os.path.relpath(os.path.join(base, n), mirror)
        if f != "package.lock" and (f not in files or made.get(f, "") is None): os.remove(os.path.join(base, n))
for f in files - set(made) - {"package.lock"}:
    to, now = os.path.join(mirror, f), os.stat(f)
    try: old = os.stat(to); same = (old.st_mtime_ns, old.st_size) == (now.st_mtime_ns, now.st_size)
    except FileNotFoundError: same = False; os.makedirs(os.path.dirname(to), exist_ok=True)
    if not same: shutil.copy2(f, to)
for f, text in made.items():
    if text is not None: write(os.path.join(mirror, f), text)
os.chdir(mirror)
if subprocess.run(["blood", "pkg", "lock"], stdout=subprocess.DEVNULL).returncode: sys.exit("`blood pkg lock` fails in the mirror")
os.execvp("blood", ["blood", "--db", os.path.join(os.environ["GELABBER_STORES"], one), *args])
