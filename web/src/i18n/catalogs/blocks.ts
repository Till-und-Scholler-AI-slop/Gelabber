// Blocking people (#565): the button and its question, the "Blockiert"
// settings area, the composer of a DM the user blocks and folded messages
// on servers.
import { defineCatalog } from "../catalog.ts";

export const blocks = defineCatalog(
  "blocks",
  {
    "action.block": "Blockieren",
    "action.unblock": "Blockierung aufheben",
    "confirm.title": "{name} blockieren?",
    "confirm.message":
      "Ihr könnt euch nicht mehr schreiben. Eure Freundschaft endet.",
    "block.done": "{name} blockiert.",
    "block.failed": "Nicht blockiert.",
    "unblock.failed": "Blockierung nicht aufgehoben.",
    "area.empty":
      "Niemand blockiert. Blockieren kannst du im Profil einer Person.",
    "area.loadFailed": "Liste nicht geladen.",
    "area.since": "Seit {date}",
    "composer.blocked": "Du hast {name} blockiert.",
    folded: {
      one: "Blockierte Nachricht",
      other: "{count} blockierte Nachrichten",
    },
    "folded.show": "Anzeigen",
    "quote.folded": "Antwort auf eine blockierte Nachricht",
  },
  {
    "action.block": "Block",
    "action.unblock": "Unblock",
    "confirm.title": "Block {name}?",
    "confirm.message":
      "You can no longer message each other. Your friendship ends.",
    "block.done": "{name} blocked.",
    "block.failed": "Not blocked.",
    "unblock.failed": "Not unblocked.",
    "area.empty": "Nobody blocked. You can block someone from their profile.",
    "area.loadFailed": "List not loaded.",
    "area.since": "Since {date}",
    "composer.blocked": "You blocked {name}.",
    folded: {
      one: "Blocked message",
      other: "{count} blocked messages",
    },
    "folded.show": "Show",
    "quote.folded": "Reply to a blocked message",
  },
);
