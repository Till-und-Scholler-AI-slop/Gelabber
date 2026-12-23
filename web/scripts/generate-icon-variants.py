"""Recolour the app icon into its one-colour variants (GEL-214), for the web
app and the desktop app: python3 web/scripts/generate-icon-variants.py
"""
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WEB = ROOT / "web/public/icons"
DESKTOP = ROOT / "desktop/ui/assets/images"

# The icon's three colours: background, back bubble, front bubble.
AMBER = ((0x17, 0x19, 0x1A), (0xE8, 0x9B, 0x5A), (0xF8, 0xF5, 0xF0))
VARIANTS = {
    "light": ((0xF8, 0xF5, 0xF0), (0x8D, 0x91, 0x8E), (0x17, 0x19, 0x1A)),
    "dark": ((0x17, 0x19, 0x1A), (0x8D, 0x91, 0x8E), (0xF8, 0xF5, 0xF0)),
}


def read_png(path):
    """Width and rows of RGB bytes of an 8-bit RGB PNG without interlacing."""
    data = path.read_bytes()
    at, packed = 8, b""
    while at < len(data):
        (length,), kind = struct.unpack(">I", data[at : at + 4]), data[at + 4 : at + 8]
        body = data[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            width, height, *form = struct.unpack(">IIBBBBB", body)
            if form != [8, 2, 0, 0, 0]:
                raise SystemExit(f"{path}: not an 8-bit RGB PNG")
        elif kind == b"IDAT":
            packed += body
        at += 12 + length
    raw, stride = zlib.decompress(packed), width * 3
    rows, above = [], bytes(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind, row = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for x in range(stride):
            left = row[x - 3] if x >= 3 else 0
            corner = above[x - 3] if x >= 3 else 0
            up = above[x]
            nearest = min((left, up, corner), key=lambda v: abs(left + up - corner - v))
            row[x] = (row[x] + (0, left, up, (left + up) // 2, nearest)[kind]) & 0xFF
        rows.append(row)
        above = row
    return width, rows


def write_png(path, width, rows):
    def chunk(kind, body):
        check = zlib.crc32(kind + body)
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", check)

    head = struct.pack(">IIBBBBB", width, len(rows), 8, 2, 0, 0, 0)
    body = zlib.compress(b"".join(b"\0" + bytes(row) for row in rows), 9)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", head)
        + chunk(b"IDAT", body)
        + chunk(b"IEND", b"")
    )


def shares(pixel):
    """How much of the back and the front bubble is in an amber icon's pixel."""
    ground, back, front = AMBER
    p, b, f = ([c - g for c, g in zip(v, ground)] for v in (pixel, back, front))
    dot = lambda u, v: sum(i * j for i, j in zip(u, v))
    bb, bf, ff, pb, pf = dot(b, b), dot(b, f), dot(f, f), dot(p, b), dot(p, f)
    scale = bb * ff - bf * bf
    in_back = max(0.0, (pb * ff - pf * bf) / scale)
    in_front = max(0.0, (pf * bb - pb * bf) / scale)
    over = max(1.0, in_back + in_front)
    return in_back / over, in_front / over


def recolour(rows, colours):
    known = {}
    out = []
    for row in rows:
        new = bytearray()
        for x in range(0, len(row), 3):
            pixel = bytes(row[x : x + 3])
            if pixel not in known:
                b, f = shares(pixel)
                known[pixel] = bytes(
                    round(g * (1 - b - f) + back * b + front * f)
                    for g, back, front in zip(*colours)
                )
            new += known[pixel]
        out.append(new)
    return out


width, rows = read_png(WEB / "icon-192.png")
for name, colours in VARIANTS.items():
    recoloured = recolour(rows, colours)
    for folder in (WEB, DESKTOP):
        write_png(folder / f"icon-{name}-192.png", width, recoloured)
