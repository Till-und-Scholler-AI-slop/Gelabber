#!/usr/bin/env python3
"""Writes wgpu.txt: the licences of libwgpu_native.so, which the Linux packages carry.
usage: packaging/licences/wgpu.py SOURCE RUST_DOC
SOURCE: a checkout of github.com/gfx-rs/wgpu-native at the tag in packaging/linux/Dockerfile (WGPU).
RUST_DOC: share/doc/rust of the toolchain that its rust-toolchain.toml names."""
import html, json, re, subprocess, sys
from pathlib import Path

source, rust = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
TARGET = "x86_64-unknown-linux-gnu"
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET],
                                 cwd=source, check=True, capture_output=True, text=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}


def is_macro(p):
    return any("proc-macro" in t["kind"] for t in p["targets"])


# What ends up in the library: normal dependencies, without what only runs in the compiler.
inside, waiting = set(), [meta["resolve"]["root"]]
while waiting:
    at = waiting.pop()
    if at in inside or is_macro(packages[at]):
        continue
    inside.add(at)
    waiting += [d["pkg"] for d in nodes[at]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

texts, without = {}, []
NAMES = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense)", re.I)
for p in sorted((packages[i] for i in inside), key=lambda p: p["name"]):
    name = f"{p['name']} {p['version'].split('+')[0]}" if p["id"] != meta["resolve"]["root"] else "wgpu-native"
    folder = Path(p["manifest_path"]).parent
    found = [f for f in sorted(folder.iterdir()) if f.is_file() and NAMES.match(f.name)]
    if not found:
        without.append(f"{name}: {p['license']}, {p['repository']}")
    for f in found:
        text = "\n".join(line.rstrip() for line in f.read_text(errors="replace").strip().splitlines())
        texts.setdefault(re.sub(r"\s+", " ", text), (text, []))[1].append(name)

page = html.unescape(re.sub(r"<[^>]+>", "", (rust / "COPYRIGHT-library.html").read_text()))
page = re.sub(r"\n\s*\n\s*\n+", "\n\n", "\n".join(line.rstrip() for line in page.strip().splitlines()))

out = ["The library is built from these Rust packages. A licence text stands once, under all that name it.", ""]
if without:
    out += ["These carry no text of their own in their source; the usual text of the licence they name applies:", "",
            *("  " + w for w in without), ""]
for text, names in sorted(texts.values(), key=lambda t: t[1]):
    out += ["-" * 78, ", ".join(sorted(set(names))), "-" * 78, text, ""]
out += ["-" * 78, "The standard library of Rust", "-" * 78, page, ""]
(Path(__file__).parent / "wgpu.txt").write_text("\n".join(out))
print(len(inside), "packages,", len(texts), "texts,", len(without), "without a text")
