//! Direct messages (web/src/i18n/catalogs/dms.ts): their sidebar, the list
//! page and the "Neue Nachricht" dialog.

use crate::{Locale, get};

crate::strings! {
    sidebar_label = "Direktnachrichten" | "Direct messages";
    sidebar_title = "Direktnachrichten" | "Direct messages";
    sidebar_empty = "Noch keine Direktnachrichten." | "No direct messages yet.";
    list_label = "Unterhaltungen" | "Conversations";
    new_message = "Neue Nachricht" | "New message";
    new_message_person = "Person" | "Person";
    new_message_placeholder = "Name suchen" | "Search for a name";
    new_message_continue = "Unterhaltung fortsetzen" | "Continue conversation";
    new_message_nobody = "Keine Personen. Schreiben kannst du Freunden und Mitgliedern deiner Server."
        | "Nobody here. You can message friends and members of your servers.";
    new_message_friend_code = "Freundescode eingeben" | "Enter a friend code";
    new_message_discover = "Server entdecken" | "Discover servers";
    open_failed = "Unterhaltung nicht geöffnet." | "Conversation not opened.";
    conversation_gone = "Diese Unterhaltung gibt es nicht mehr, etwa weil das andere Konto gelöscht wurde."
        | "This conversation no longer exists, for example because the other account was deleted.";
    index_load_failed = "Die Direktnachrichten konnten nicht geladen werden."
        | "Couldn’t load your direct messages.";
    index_pick = "Wähle eine Unterhaltung." | "Pick a conversation.";
    index_empty = "Keine Direktnachrichten" | "No direct messages";
    index_empty_hint = "Schreiben kannst du Freunden und Mitgliedern deiner Server."
        | "You can message friends and members of your servers.";
}

/// "Niemand gefunden für „{query}“."
pub fn new_message_not_found(query: &str) -> String {
    match get() {
        Locale::De => format!("Niemand gefunden für „{query}“."),
        Locale::En => format!("Nobody found for “{query}”."),
    }
}
