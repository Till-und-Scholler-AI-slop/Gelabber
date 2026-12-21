// Direct messages: their sidebar, the list page, a conversation's page,
// the "Neue Nachricht" dialog and the operators' official messages
// (GEL-191).
import { defineCatalog } from "../catalog.ts";

export const dms = defineCatalog(
  "dms",
  {
    "sidebar.label": "Direktnachrichten",
    "sidebar.title": "Direktnachrichten",
    "sidebar.empty": "Noch keine Direktnachrichten.",
    "list.label": "Unterhaltungen",
    "preview.own": "Du: {text}",
    "preview.image": "Bild",
    "preview.file": "Datei",
    "preview.gif": "GIF",
    "preview.voice": "Sprachnachricht",
    "preview.poll": "Umfrage",
    "preview.forward": "Weitergeleitete Nachricht",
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
    "conversation.peerDeleted":
      "Dieses Konto wurde gelöscht. Du kannst die Unterhaltung weiter lesen, aber nichts mehr schreiben.",
    "index.loadFailed": "Die Direktnachrichten konnten nicht geladen werden.",
    "index.pick": "Wähle eine Unterhaltung.",
    "index.empty": "Keine Direktnachrichten",
    "index.emptyHint":
      "Schreiben kannst du Freunden und Mitgliedern deiner Server.",
    "operator.title": "{instance} (Operator)",
    "operator.official": "Offiziell",
    "operator.note":
      "Nachrichten der Betreiber dieser Instanz. Antworten ist hier nicht möglich.",
    "operator.messages": "Nachrichten der Betreiber",
    "operator.empty": "Noch keine Nachrichten.",
    "operator.loadFailed":
      "Die Nachrichten der Betreiber konnten nicht geladen werden.",
    "operator.replyByEmail": "Per E-Mail antworten",
    "operator.contact": "Betreiber kontaktieren",
    "operator.hiddenBody": "Neue offizielle Nachricht",
  },
  {
    "sidebar.label": "Direct messages",
    "sidebar.title": "Direct messages",
    "sidebar.empty": "No direct messages yet.",
    "list.label": "Conversations",
    "preview.own": "You: {text}",
    "preview.image": "Image",
    "preview.file": "File",
    "preview.gif": "GIF",
    "preview.voice": "Voice message",
    "preview.poll": "Poll",
    "preview.forward": "Forwarded message",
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
    "conversation.peerDeleted":
      "This account was deleted. You can still read the conversation but not write in it.",
    "index.loadFailed": "Couldn’t load your direct messages.",
    "index.pick": "Pick a conversation.",
    "index.empty": "No direct messages",
    "index.emptyHint": "You can message friends and members of your servers.",
    "operator.title": "{instance} (Operator)",
    "operator.official": "Official",
    "operator.note":
      "Messages from the operators of this instance. Replies are not possible here.",
    "operator.messages": "Messages from the operators",
    "operator.empty": "No messages yet.",
    "operator.loadFailed": "Couldn’t load the messages from the operators.",
    "operator.replyByEmail": "Reply by email",
    "operator.contact": "Contact the operators",
    "operator.hiddenBody": "New official message",
  },
);
