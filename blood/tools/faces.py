#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["fonttools==4.60.1"]
# ///
"""usage: tools/faces.py : makes host/faces/c/*.ttf.inc, the instances of Inter that the desktop window draws with.
The toolkit takes one file per face and sets no axes, so each weight and each larger size is a file of its own. The
sources are the ones of ../web/src/fonts/INTER-PROVENANCE.json; the page gets the same shapes from their axes."""
import hashlib, io, json
from pathlib import Path
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

root = Path(__file__).resolve().parents[1]
sums = json.loads((root / "../web/src/fonts/INTER-PROVENANCE.json").read_text())["sources"]
# name, source, weight, optical size: the type scale of docs/LOOK.md, section 1.3.
FACES = [
    ("regular", "InterVariable.ttf", 400, 14), ("medium", "InterVariable.ttf", 500, 14),
    ("semibold", "InterVariable.ttf", 600, 14), ("bold", "InterVariable.ttf", 700, 14),
    ("title", "InterVariable.ttf", 600, 20), ("display", "InterVariable.ttf", 700, 28),
    ("italic", "InterVariable-Italic.ttf", 400, 14), ("semibold-italic", "InterVariable-Italic.ttf", 600, 14),
]
# Latin, Greek and Cyrillic with their signs, punctuation, currencies, arrows and shapes. The system has the rest.
RANGES = [(0x20, 0x52F), (0x1D00, 0x1FFF), (0x2000, 0x2BFF), (0x2C60, 0x2C7F), (0xA720, 0xA7FF), (0xFB00, 0xFB06), (0xFEFF, 0xFEFF), (0xFFFD, 0xFFFD)]
for name, source, weight, size in FACES:
    raw = (root / "../desktop/ui/assets/fonts" / source).read_bytes()
    assert hashlib.sha256(raw).hexdigest() == sums[source], source
    font = instantiateVariableFont(TTFont(io.BytesIO(raw), recalcTimestamp=False), {"wght": weight, "opsz": size})
    options = Options(hinting=False, name_IDs=[1, 2, 4, 6, 13, 14], notdef_outline=True)
    options.layout_features += ["tnum"]
    subsetter = Subsetter(options)
    subsetter.populate(unicodes=[c for a, b in RANGES for c in range(a, b + 1)])
    subsetter.subset(font)
    # A family of its own, so that neither an installed Inter nor another face of ours stands in for it.
    family = f"Gelabber {name.replace('-', ' ').title()}"
    for r in font["name"].names:
        if r.nameID in (1, 4): r.string = family
        if r.nameID == 2: r.string = "Regular"
        if r.nameID == 6: r.string = family.replace(" ", "")
    # Where our face lacks a character, the toolkit looks for one of the same weight.
    font["OS/2"].usWeightClass = weight
    out = root / f"host/faces/c/{name}.ttf.inc"
    font.save(out)
    print(out.name, out.stat().st_size, len(font.getBestCmap()))
