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
      "Die Person kann dir nicht mehr schreiben und keine Freundschaftsanfrage schicken. Du bekommst keine Benachrichtigungen mehr von ihr, und ihre Nachrichten auf gemeinsamen Servern werden eingeklappt. Eine bestehende Freundschaft endet und kommt nicht von selbst zurück. Die Person bekommt keine Nachricht darüber. Sie kann aber merken, dass du für sie offline bist und dein Profil fast leer ist.",
    "block.done": "{name} blockiert.",
    "block.failed": "Nicht blockiert.",
    "unblock.failed": "Blockierung nicht aufgehoben.",
    "area.hint":
      "Wen du blockierst, kann dir nicht schreiben und keine Freundschaftsanfrage schicken. Die Person bekommt keine Nachricht darüber. Sie kann aber merken, dass du für sie offline bist und dein Profil fast leer ist.",
    "area.empty": "Du blockierst niemanden.",
    "area.loadFailed": "Die Liste konnte nicht geladen werden.",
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
      "They can’t message you or send friend requests. You’ll stop getting their notifications, and their messages on shared servers are collapsed. An existing friendship ends and doesn’t come back on its own. They get no message about it. They may notice, though, that you appear offline to them and your profile is almost empty.",
    "block.done": "{name} blocked.",
    "block.failed": "Not blocked.",
    "unblock.failed": "Not unblocked.",
    "area.hint":
      "People you block can’t message you or send friend requests. They get no message about it. They may notice, though, that you appear offline to them and your profile is almost empty.",
    "area.empty": "You don’t block anyone.",
    "area.loadFailed": "Couldn’t load the list.",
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
