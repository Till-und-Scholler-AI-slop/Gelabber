// The emoji picker (composer and reactions). The emoji's own names and
// search words come from CLDR (src/messages/emoji-data.json, and
// emoji-names.en.json in English), not from here.
import { defineCatalog } from "../catalog.ts";

export const emoji = defineCatalog(
  "emoji",
  {
    "picker.search": "Emoji suchen",
    "picker.groups": "Kategorien",
    "picker.tone": "Hautfarbe",
    "tone.default": "Standard",
    "tone.light": "Hell",
    "tone.mediumLight": "Mittelhell",
    "tone.medium": "Mittel",
    "tone.mediumDark": "Mitteldunkel",
    "tone.dark": "Dunkel",
    "picker.found": {
      one: "{count} Emojis gefunden",
      other: "{count} Emojis gefunden",
    },
    "picker.gridLabel": "Emoji-Auswahl",
    "picker.server": "Emojis dieses Servers",
    "picker.frequent": "Häufig verwendet",
    "picker.licence": "Unicode {version} / CLDR {cldr} – Lizenz",
    "picker.loading": "Emoji-Auswahl wird geladen…",
    "picker.loadFailed": "Die Emoji-Auswahl konnte nicht geladen werden.",
  },
  {
    "picker.search": "Search emoji",
    "picker.groups": "Categories",
    "picker.tone": "Skin tone",
    "tone.default": "Default",
    "tone.light": "Light",
    "tone.mediumLight": "Medium-light",
    "tone.medium": "Medium",
    "tone.mediumDark": "Medium-dark",
    "tone.dark": "Dark",
    "picker.found": {
      one: "{count} emoji found",
      other: "{count} emoji found",
    },
    "picker.gridLabel": "Emoji picker",
    "picker.server": "This server’s emoji",
    "picker.frequent": "Frequently used",
    "picker.licence": "Unicode {version} / CLDR {cldr} – licence",
    "picker.loading": "Loading emoji picker…",
    "picker.loadFailed": "Couldn’t load the emoji picker.",
  },
);
