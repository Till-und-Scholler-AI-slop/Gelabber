// Direct messages: their sidebar, the list page, a conversation's page and
// the "Neue Nachricht" dialog.
import { defineCatalog } from "../catalog.ts";

export const dms = defineCatalog(
  "dms",
  {
    "sidebar.label": "Direktnachrichten",
    "sidebar.title": "Direktnachrichten",
    "sidebar.empty": "Noch keine Direktnachrichten.",
    "list.label": "Unterhaltungen",
    newMessage: "Neue Nachricht",
    "newMessage.person": "Person",
    "newMessage.placeholder": "Name suchen",
    "newMessage.continue": "Unterhaltung fortsetzen",
    "newMessage.nobody":
      "Keine Personen. Schreiben kannst du Freunden und Mitgliedern deiner Server.",
    "newMessage.notFound": "Niemand gefunden für „{query}“.",
    "newMessage.friendCode": "Freundescode eingeben",
    "newMessage.discover": "Server entdecken",
    "open.failed": "Unterhaltung nicht geöffnet.",
    "conversation.loadFailed":
      "Diese Unterhaltung konnte nicht geladen werden.",
    "conversation.profileOf": "Profil von {name}",
    "conversation.gone":
      "Diese Unterhaltung gibt es nicht mehr, etwa weil das andere Konto gelöscht wurde.",
    "index.loadFailed": "Die Direktnachrichten konnten nicht geladen werden.",
    "index.pick": "Wähle eine Unterhaltung.",
    "index.empty": "Keine Direktnachrichten",
    "index.emptyHint":
      "Schreiben kannst du Freunden und Mitgliedern deiner Server.",
  },
  {
    "sidebar.label": "Direct messages",
    "sidebar.title": "Direct messages",
    "sidebar.empty": "No direct messages yet.",
    "list.label": "Conversations",
    newMessage: "New message",
    "newMessage.person": "Person",
    "newMessage.placeholder": "Search for a name",
    "newMessage.continue": "Continue conversation",
    "newMessage.nobody":
      "Nobody here. You can message friends and members of your servers.",
    "newMessage.notFound": "Nobody found for “{query}”.",
    "newMessage.friendCode": "Enter a friend code",
    "newMessage.discover": "Discover servers",
    "open.failed": "Conversation not opened.",
    "conversation.loadFailed": "Couldn’t load this conversation.",
    "conversation.profileOf": "{name}’s profile",
    "conversation.gone":
      "This conversation no longer exists, for example because the other account was deleted.",
    "index.loadFailed": "Couldn’t load your direct messages.",
    "index.pick": "Pick a conversation.",
    "index.empty": "No direct messages",
    "index.emptyHint": "You can message friends and members of your servers.",
  },
);
