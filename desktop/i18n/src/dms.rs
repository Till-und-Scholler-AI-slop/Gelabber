//! Direct messages (web/src/i18n/catalogs/dms.ts): their sidebar, the list
//! page and the "Neue Nachricht" dialog.

use crate::{Locale, get};

crate::strings! {
    sidebar_label = "Direktnachrichten" | "Direct messages";
    sidebar_title = "Direktnachrichten" | "Direct messages";
    sidebar_empty = "Noch keine Direktnachrichten." | "No direct messages yet.";
    /// In place of the composer when the other person deleted their
    /// account (GEL-291).
    composer_peer_deleted = "Dieses Konto wurde gelöscht. Du kannst die Unterhaltung lesen, aber nicht mehr schreiben."
        | "This account was deleted. You can read the conversation but not write here any more.";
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

    // The official messages from the operators (GEL-191): their entry at
    // the top of the list and their read-only conversation.
    operator_official = "Offiziell" | "Official";
    /// After the instance's name: "{instance} (Operator)".
    operator_suffix = "(Operator)" | "(Operator)";
    operator_note = "Nachrichten der Betreiber dieser Instanz. Antworten ist hier nicht möglich."
        | "Messages from the operators of this instance. Replies are not possible here.";
    operator_reply_mail = "Per E-Mail antworten" | "Reply by email";
    operator_contact = "Betreiber kontaktieren" | "Contact the operators";
    operator_empty = "Noch keine offiziellen Nachrichten." | "No official messages yet.";
    /// Where a new one pops up from, above its sender in the popup.
    operator_toast_label = "Offizielle Nachricht" | "Official message";
    /// Above the sender in the popup of a message request (GEL-242).
    request_toast_label = "Nachrichtenanfrage" | "Message request";

    // A row's second line (GEL-279): what the last message is where it
    // has no text.
    preview_image = "Bild" | "Image";
    preview_file = "Datei" | "File";
    preview_gif = "GIF" | "GIF";
    preview_voice = "Sprachnachricht" | "Voice message";
    preview_poll = "Umfrage" | "Poll";
    preview_forward = "Weitergeleitete Nachricht" | "Forwarded message";

    // A conversation's row (GEL-282): the mark of a pinned one, its
    // menu's entries, the toast once closed (with "Rückgängig") and what a
    // failure says.
    row_pinned = "Angeheftet" | "Pinned";
    row_pin = "Anheften" | "Pin";
    row_unpin = "Lösen" | "Unpin";
    row_close = "Unterhaltung schließen" | "Close conversation";
    row_closed = "Unterhaltung geschlossen." | "Conversation closed.";
    row_not_closed = "Unterhaltung nicht geschlossen." | "Conversation not closed.";
    row_not_pinned = "Unterhaltung nicht angeheftet." | "Conversation not pinned.";
    row_not_unpinned = "Unterhaltung nicht gelöst." | "Conversation not unpinned.";
}

/// A row's second line for the user's own last message (GEL-279):
/// "Du: {text}".
pub fn preview_own(text: &str) -> String {
    match get() {
        Locale::De => format!("Du: {text}"),
        Locale::En => format!("You: {text}"),
    }
}

/// The popup and the notification of a new message request (GEL-242).
pub fn request_incoming(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} hat dir eine Nachrichtenanfrage geschickt"),
        Locale::En => format!("{name} sent you a message request"),
    }
}

/// The popup and the notification once someone accepted the account's
/// message request (GEL-242).
pub fn request_accepted(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} hat deine Nachrichtenanfrage angenommen"),
        Locale::En => format!("{name} accepted your message request"),
    }
}

/// "{instance} (Operator)": the conversation of the official messages
/// (GEL-191), its sender and its notification's title.
pub fn operator_title(instance: &str) -> String {
    format!("{instance} {}", operator_suffix())
}

/// "Niemand gefunden für „{query}“."
pub fn new_message_not_found(query: &str) -> String {
    match get() {
        Locale::De => format!("Niemand gefunden für „{query}“."),
        Locale::En => format!("Nobody found for “{query}”."),
    }
}
