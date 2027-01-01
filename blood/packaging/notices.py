#!/usr/bin/env python3
"""Writes packaging/THIRD-PARTY-NOTICES.txt, which every package of the desktop app carries.
usage: packaging/notices.py [--check]
Takes the texts of the Blood distribution that `blood` belongs to and those in packaging/licences
(wgpu.txt there comes from wgpu.py). --check writes nothing and fails when the file is not this."""
import shutil, subprocess, sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
version = subprocess.run(["blood", "--version"], check=True, capture_output=True, text=True).stdout.split()[1].lstrip("v")
blood = next((d for d in [Path.home() / f".blood/toolchains/v{version}", Path(shutil.which("blood")).resolve().parent]
              if (d / "THIRD-PARTY-NOTICES.md").exists()), None)
if blood is None:
    sys.exit("the Blood distribution with its THIRD-PARTY-NOTICES.md is not there")
own = root / "packaging/licences"

PARTS = [
    ("Blood", f"The language's library and its packages, among them the drawing of the window, version {version}, partly changed (third/).", [blood / "LICENSE"]),
    ("Software in Blood", "What the notices of the Blood distribution name. Not all of it is in this program.", [blood / "THIRD-PARTY-NOTICES.md", blood / "UNICODE-LICENSE.txt"]),
    ("Opus", "The sound of calls.", [root / "opus/c/COPYING"]),
    ("libvpx", "VP8 for the pictures of calls, in the programs for macOS and Windows only.", [root / "media/mac/vpx/c/LICENSE", root / "media/mac/vpx/c/PATENTS"]),
    ("ngtcp2", "The connection of calls (QUIC).", [own / "ngtcp2.txt"]),
    ("OpenSSL", "The encryption of that connection.", [own / "openssl.txt"]),
    ("AWS-LC", "The encryption of every other connection (HTTPS), with Argon2 beside it.", [own / "awslc.txt"]),
    ("RNNoise", "The noise filter: a port to Blood and the trained weights, whose archive names no licence of its own.", [own / "rnnoise.txt"]),
    ("DeepFilterNet", "The strong noise filter: a port of libDF to Blood and the weights of DeepFilterNet3.", [own / "deepfilternet.txt"]),
    ("Inter", "The typeface, cut to four weights and to the characters of European languages.", [own / "inter.txt"]),
    ("Unicode emoji and CLDR", "The list of emoji and their German and English names.", [own / "unicode.txt"]),
    ("wgpu-native", "libwgpu_native.so, in the packages for Linux only.", [own / "wgpu.txt"]),
]

line = "=" * 78
out = ["Third-party software in the desktop app of Gelabber (Blood)", line, ""]
out += [f"{i}. {name}: {what}" for i, (name, what, _) in enumerate(PARTS, 1)] + [""]
for i, (name, _, files) in enumerate(PARTS, 1):
    out += [line, f"{i}. {name}", line, ""]
    for f in files:
        out += [f.read_text().strip(), ""]
text = "\n".join(out)
target = root / "packaging/THIRD-PARTY-NOTICES.txt"
if "--check" in sys.argv[1:]:
    sys.exit(0 if target.read_text() == text else "packaging/THIRD-PARTY-NOTICES.txt is old: run packaging/notices.py")
target.write_text(text)
