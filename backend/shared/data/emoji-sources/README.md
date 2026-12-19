# Pinned emoji data

The server validates against the same canonical fully-qualified emoji set as
the lazy-loaded web picker. Display names and search terms use German CLDR;
the English ones (`emoji-names.en.json` for the web picker and the native app,
read when the interface is in English) use English CLDR.

- Unicode Emoji 18.0: https://unicode.org/Public/18.0.0/emoji/emoji-test.txt
- CLDR 48.2.3 German and English annotations: https://github.com/unicode-org/cldr-json/tree/48.2.3
  (`cldr-annotations-full` and `cldr-annotations-derived-full`, `de` and `en`)
- License: `LICENSE.txt` (Unicode License v3).

Run `python3 web/scripts/generate-emoji-data.py` from any directory to reproduce
`backend/shared/data/emoji-18.0.json`. It also writes `emoji-codes.json` for both
clients: the common short codes and emoticons, which the script lists itself. The source corpus is data, not executable code.
A server's own emoji are pictures people upload (GEL-349) and are not in this data.

Use `--check` for a read-only parity/hash check (also run in CI).
