#!/usr/bin/env python3
"""usage: tools/deploy-env.py : complains about a variable that the server reads and somebody who follows docs/HOSTING.md
cannot set: compose.yaml has to hand it on, and env.example has to explain it."""
import os, re, sys
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
def read(path):
    with open(path, encoding="utf-8") as f: return f.read()
names = re.search(r"pub const NAMES:.*?= \[(.*?)\]", read("host/gelabber/settings.blood"), re.S).group(1)
names = re.findall(r'"(GELABBER_\w+)"', names)
image = set(re.findall(r"(GELABBER_\w+)=", read("deploy/Dockerfile")))
# The port alone is set, because the address inside of the container never changes.
compose = set(re.findall(r"^      (GELABBER_\w+):", read("deploy/compose.yaml"), re.M)); example = set(re.findall(r"^#?(GELABBER_\w+)=", read("deploy/env.example"), re.M)) | {"GELABBER_CALLS"}
bad = [f"{n}: deploy/compose.yaml does not hand it to the server" for n in names if n not in compose | image]
bad += [f"{n}: deploy/env.example does not explain it" for n in names if n not in example | image]
print("\n".join(bad) or f"ok: {len(names)} settings, all of them reach the server")
sys.exit(bool(bad or not names))
