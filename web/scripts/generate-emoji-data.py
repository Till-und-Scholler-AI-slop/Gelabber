"""Generate the shared picker/validation data from pinned Unicode sources."""
import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "backend/shared/data/emoji-sources"
EXPECTED = {
    "emoji-test-18.0.txt": "8f3735cda1f92a779d78af67cf86066bb1f07143dc22f2ac29394d9bc57ab21a",
    "annotations-de-48.2.3.json": "bfd22f5226d874843a28b6efec01db7e47dfae4ed802eceab8b416550f09e3c2",
    "annotations-derived-de-48.2.3.json": "486a878923ef6d8303fd9b8f4472486c60575cb64a811a7dbef451bf064c4496",
    "annotations-en-48.2.3.json": "f22083cb86dffb63a643d5bacb5d9899f82d2fa5d388ad4f3aed72184acef505",
    "annotations-derived-en-48.2.3.json": "15c9457afa703a32dcc78d54626418a91e820fe0ddd67b7d491c4c4d9f5846ab",
    "LICENSE.txt": "e7a93b009565cfce55919a381437ac4db883e9da2126fa28b91d12732bc53d96",
}
for name, digest in EXPECTED.items():
    if hashlib.sha256((SOURCE / name).read_bytes()).hexdigest() != digest:
        raise SystemExit(f"Pinned source hash mismatch: {name}")

def load_annotations(language):
    merged = {}
    for name, key in [(f"annotations-{language}-48.2.3.json", "annotations"), (f"annotations-derived-{language}-48.2.3.json", "annotationsDerived")]:
        merged.update(json.loads((SOURCE / name).read_text())[key]["annotations"])
    return merged


def note_of(annotations, emoji):
    return annotations.get(emoji) or annotations.get(emoji.replace("\ufe0f", "")) or {}


annotations = load_annotations("de")
annotations_en = load_annotations("en")

groups = {
    "Smileys & Emotion": "Gesichter und Gefühle", "People & Body": "Menschen und Körper",
    "Animals & Nature": "Tiere und Natur", "Food & Drink": "Essen und Trinken",
    "Travel & Places": "Reisen und Orte", "Activities": "Aktivitäten", "Objects": "Dinge",
    "Symbols": "Symbole", "Flags": "Flaggen", "Component": "Bestandteile",
}
entries = []
# English names for the picker in English (v0.10, #515): emoji -> [label, keywords].
names_en = {}
group = ""
for line in (SOURCE / "emoji-test-18.0.txt").read_text().splitlines():
    if line.startswith("# group:"):
        group = groups[line.split(":", 1)[1].strip()]
    if "; fully-qualified" not in line:
        continue
    codepoints = line.split(";", 1)[0].split()
    emoji = "".join(chr(int(point, 16)) for point in codepoints)
    note = note_of(annotations, emoji)
    fallback = line.split("#", 1)[1].strip().split(" ", 2)[2]
    entries.append({"emoji": emoji, "label": note.get("tts", [fallback])[0], "keywords": note.get("default", []), "group": group})
    note_en = note_of(annotations_en, emoji)
    names_en[emoji] = [note_en.get("tts", [fallback])[0], note_en.get("default", [])]

# Codes people know from other chat apps (GEL-344), for emoji whose CLDR name
# is another one: ":fire:" needs no entry, ":tada:" does.
CODES = {
    "smile": "😄", "smiley": "😃", "grin": "😁", "laughing": "😆", "satisfied": "😆",
    "sweat_smile": "😅", "rofl": "🤣", "joy": "😂", "slight_smile": "🙂", "upside_down": "🙃",
    "wink": "😉", "blush": "😊", "innocent": "😇", "heart_eyes": "😍", "kissing_heart": "😘",
    "yum": "😋", "stuck_out_tongue": "😛", "stuck_out_tongue_winking_eye": "😜", "zany": "🤪",
    "hugging": "🤗", "hug": "🤗", "shushing": "🤫", "thinking": "🤔", "expressionless": "😑",
    "smirk": "😏", "unamused": "😒", "rolling_eyes": "🙄", "relieved": "😌", "pensive": "😔",
    "sleepy": "😪", "sleeping": "😴", "mask": "😷", "nauseated": "🤢", "hot": "🥵", "cold": "🥶",
    "mind_blown": "🤯", "party": "🥳", "nerd": "🤓", "confused": "😕", "worried": "😟",
    "slight_frown": "🙁", "frowning": "😦", "open_mouth": "😮", "flushed": "😳", "pleading": "🥺",
    "cry": "😢", "sob": "😭", "scream": "😱", "disappointed": "😞", "sweat": "😓", "weary": "😩",
    "triumph": "😤", "rage": "😡", "angry": "😠", "cursing": "🤬", "smiling_imp": "😈", "imp": "👿",
    "poop": "💩", "clown": "🤡", "see_no_evil": "🙈", "hear_no_evil": "🙉", "speak_no_evil": "🙊",
    "heart": "❤️", "heartpulse": "💗", "100": "💯", "boom": "💥", "wave": "👋",
    "v": "✌️", "metal": "🤘", "call_me": "🤙", "point_left": "👈", "point_right": "👉",
    "point_up": "☝️", "point_down": "👇", "+1": "👍", "thumbsup": "👍", "-1": "👎",
    "thumbsdown": "👎", "fist": "✊", "punch": "👊", "clap": "👏", "raised_hands": "🙌",
    "pray": "🙏", "muscle": "💪", "facepalm": "🤦", "shrug": "🤷", "salute": "🫡",
    "tada": "🎉", "gift": "🎁", "birthday": "🎂", "cake": "🍰", "first_place": "🥇", "soccer": "⚽",
    "dart": "🎯", "star2": "🌟", "sunny": "☀️", "zap": "⚡", "beer": "🍺", "beers": "🍻",
    "coffee": "☕", "champagne": "🍾", "bulb": "💡", "computer": "💻", "phone": "📞", "lock": "🔒",
    "mag": "🔍", "white_check_mark": "✅", "check": "✔️", "x": "❌", "question": "❓",
    "exclamation": "❗", "recycle": "♻️",
}
# Converted on send where the setting is on.
EMOTICONS = {":)": "🙂", ":D": "😄", ";)": "😉", ":(": "🙁", "<3": "❤️"}


def short_name(label):
    """The name between the colons, as the clients build it (`shortName`)."""
    return "_".join(re.findall(r"[^\W_]+", label.lower()))


# A code names one emoji: no label may name another one by it.
known = {entry["emoji"] for entry in entries}
named = {}
for emoji, label in [(e["emoji"], e["label"]) for e in entries] + [(e, pair[0]) for e, pair in names_en.items()]:
    named.setdefault(short_name(label), set()).add(emoji)
for code, emoji in [*CODES.items(), *EMOTICONS.items()]:
    if emoji not in known:
        raise SystemExit(f"{code} names no fully-qualified emoji")
    if code in named:
        raise SystemExit(f"{code} is already the name of {' '.join(named[code])}")

TONE = re.compile("[\U0001F3FB-\U0001F3FF]")
# Emoji whose variants in two tones spell out the people or hands that the
# one without a tone draws as one character, all without tone and U+FE0F.
SPELLED_OUT = {
    "🫱‍🫲": "🤝", "👩‍🤝‍👩": "👭", "👩‍🤝‍👨": "👫", "👨‍🤝‍👨": "👬",
    "🧑‍❤‍💋‍🧑": "💏", "🧑‍❤‍🧑": "💑",
    "🧑‍🐰‍🧑": "👯", "👨‍🐰‍👨": "👯‍♂️", "👩‍🐰‍👩": "👯‍♀️",
    "🧑‍🫯‍🧑": "🤼", "👨‍🫯‍👨": "🤼‍♂️", "👩‍🫯‍👩": "🤼‍♀️",
}


def without_tone(emoji):
    return TONE.sub("", emoji).replace("\ufe0f", "")


def with_skins(entries):
    """One entry per emoji, for the clients: its five skin tones, light to
    dark, in `skins`, and its variants in two tones in `mixed`."""
    bases = {without_tone(e["emoji"]): dict(e) for e in entries if not TONE.search(e["emoji"])}
    for entry in entries:
        tones = TONE.findall(entry["emoji"])
        if not tones:
            continue
        plain = without_tone(entry["emoji"])
        base = bases.get(without_tone(SPELLED_OUT.get(plain, plain)))
        if base is None:
            raise SystemExit(f"{entry['emoji']} has no emoji without a skin tone")
        kind = "skins" if len(set(tones)) == 1 else "mixed"
        base.setdefault(kind, []).append({"emoji": entry["emoji"], "label": entry["label"]})
    for base in bases.values():
        skins = [TONE.search(skin["emoji"]).group() for skin in base.get("skins", [])]
        if skins != ([chr(tone) for tone in range(0x1F3FB, 0x1F400)] if "skins" in base or "mixed" in base else []):
            raise SystemExit(f"{base['emoji']} does not have all five skin tones, light to dark")
    return list(bases.values())


def compact(value):
    return (json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n").encode("utf-8")


# The server checks a reaction against every emoji, the toned ones too.
encoded = compact({"version": "18.0", "cldr": "48.2.3", "emoji": entries})
encoded_clients = compact({"version": "18.0", "cldr": "48.2.3", "emoji": with_skins(entries)})
# A toned emoji is searched by its own name and the words of its base.
names_en = {emoji: [label, [] if TONE.search(emoji) else keywords] for emoji, [label, keywords] in names_en.items()}
# The German group names in emoji-data.json, named in English.
output_en = {"cldr": "48.2.3", "groups": {german: english for english, german in groups.items()}, "emoji": names_en}
encoded_en = compact(output_en)
encoded_codes = json.dumps({"codes": CODES, "emoticons": EMOTICONS}, ensure_ascii=False, indent=2) + "\n"
outputs = {
    ROOT / "backend/shared/data/emoji-18.0.json": encoded,
    ROOT / "web/src/messages/emoji-data.json": encoded_clients,
    ROOT / "desktop/ui/assets/emoji/emoji-data.json": encoded_clients,
    ROOT / "web/public/emoji-license.txt": (SOURCE / "LICENSE.txt").read_bytes(),
    ROOT / "web/src/messages/emoji-names.en.json": encoded_en,
    ROOT / "desktop/ui/assets/emoji/emoji-names.en.json": encoded_en,
    ROOT / "web/src/messages/emoji-codes.json": encoded_codes.encode("utf-8"),
    ROOT / "desktop/ui/assets/emoji/emoji-codes.json": encoded_codes.encode("utf-8"),
}
if "--check" in sys.argv:
    for path, expected in outputs.items():
        if not path.exists() or path.read_bytes() != expected:
            raise SystemExit(f"Generated data drift: {path.relative_to(ROOT)}")
else:
    for path, expected in outputs.items():
        path.write_bytes(expected)
print(f"Verified {len(entries)} canonical Unicode emoji" if "--check" in sys.argv else f"Generated {len(entries)} canonical Unicode emoji")
