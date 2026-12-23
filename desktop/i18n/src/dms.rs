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
    group_alone = "Nur du" | "Only you";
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

    // Groups of friends (GEL-311): "Neue Nachricht" picks up to nine,
    // a group's header and its row menu.
    new_message_people = "Personen" | "People";
    new_message_write = "Nachricht schreiben" | "Write message";
    new_message_group_hint = "Wähle bis zu neun Freunde. Mit zwei oder mehr entsteht eine Gruppe."
        | "Pick up to nine friends. Two or more make a group.";
    new_message_limit = "Höchstens neun Personen." | "Nine people at most.";
    group_create = "Gruppe erstellen" | "Create group";
    /// The first line of a group's history.
    group_start = "Anfang der Gruppe." | "Start of the group.";
    /// The header's button that opens the group's name and members.
    group_details = "Gruppe: Name und Mitglieder" | "Group: name and members";
    group_name = "Gruppenname (optional)" | "Group name (optional)";
    group_name_placeholder = "Ohne Namen zeigt die Gruppe ihre Mitglieder." | "Without a name the group shows its members.";
    group_not_created = "Gruppe nicht erstellt." | "Group not created.";
    group_rename = "Gruppe umbenennen" | "Rename group";
    group_not_renamed = "Gruppe nicht umbenannt." | "Group not renamed.";
    group_members = "Mitglieder" | "Members";
    group_add = "Freunde hinzufügen" | "Add friends";
    group_add_none = "Keine Freunde, die noch nicht in der Gruppe sind." | "No friends who aren't in the group yet.";
    group_add_confirm = "Hinzufügen" | "Add";
    group_not_added = "Niemand hinzugefügt." | "Nobody added.";
    group_full = "Eine Gruppe hat höchstens zehn Mitglieder." | "A group has ten members at most.";
    group_leave = "Gruppe verlassen" | "Leave group";
    group_leave_note = "Du bekommst keine Nachrichten mehr aus der Gruppe. Deine Nachrichten bleiben dort."
        | "You won't get messages from the group any more. Your messages stay there.";
    group_left = "Gruppe verlassen." | "Group left.";
    group_not_left = "Gruppe nicht verlassen." | "Group not left.";

    // The peer's profile beside a DM (GEL-324): the header's toggle, its
    // tooltip and the column's heading.
    profile_panel = "Profilspalte" | "Profile panel";
    profile_show = "Profil einblenden" | "Show profile";
    profile_hide = "Profil ausblenden" | "Hide profile";
    profile_heading = "Profil" | "Profile";
}

/// "{n} Mitglieder" (GEL-311): a group's size in its row and header.
pub fn group_member_count(count: usize) -> String {
    match get() {
        Locale::De => format!(
            "{count} {}",
            crate::plural(count as u64, "Mitglied", "Mitglieder")
        ),
        Locale::En => format!(
            "{count} {}",
            crate::plural(count as u64, "member", "members")
        ),
    }
}

/// "„{name}“ verlassen?": the question before leaving a group.
pub fn group_leave_title(name: &str) -> String {
    match get() {
        Locale::De => format!("„{name}“ verlassen?"),
        Locale::En => format!("Leave “{name}”?"),
    }
}

/// Hours and minutes; seconds only for a call shorter than a minute.
fn call_length(seconds: u64) -> String {
    let [h, min, s] = match get() {
        Locale::De => ["Std.", "Min.", "Sek."],
        Locale::En => ["h", "min", "s"],
    };
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => format!("{seconds} {s}"),
        (0, minutes) => format!("{minutes} {min}"),
        (hours, 0) => format!("{hours} {h}"),
        (hours, minutes) => format!("{hours} {h} {minutes} {min}"),
    }
}

/// The line of a call (GEL-322) that `by` started, `None` being the
/// reader; `seconds` is how long it lasted, `None` when nobody took it.
pub fn system_call(by: Option<&str>, seconds: Option<u64>) -> String {
    let Some(seconds) = seconds else {
        return match (get(), by) {
            (Locale::De, Some(by)) => format!("Verpasster Anruf von {by}"),
            (Locale::En, Some(by)) => format!("Missed call from {by}"),
            (Locale::De, None) => "Du hast angerufen · keine Antwort".into(),
            (Locale::En, None) => "You called · no answer".into(),
        };
    };
    let lasted = call_length(seconds);
    match (get(), by) {
        (Locale::De, Some(by)) => format!("Anruf von {by} · {lasted}"),
        (Locale::En, Some(by)) => format!("Call from {by} · {lasted}"),
        (Locale::De, None) => format!("Du hast angerufen · {lasted}"),
        (Locale::En, None) => format!("You called · {lasted}"),
    }
}

/// The line `group_renamed` (GEL-311); `name` `None` removed the name.
pub fn system_group_renamed(by: &str, name: Option<&str>) -> String {
    match (get(), name) {
        (Locale::De, Some(name)) => format!("{by} hat die Gruppe in „{name}“ umbenannt."),
        (Locale::En, Some(name)) => format!("{by} renamed the group to “{name}”."),
        (Locale::De, None) => format!("{by} hat den Gruppennamen entfernt."),
        (Locale::En, None) => format!("{by} removed the group name."),
    }
}

/// The line `group_added` (GEL-311).
pub fn system_group_added(by: &str, users: &[&str]) -> String {
    let users = crate::intl::and_list(users);
    match get() {
        Locale::De => format!("{by} hat {users} hinzugefügt."),
        Locale::En => format!("{by} added {users}."),
    }
}

/// The line `group_left` (GEL-311).
pub fn system_group_left(user: &str) -> String {
    match get() {
        Locale::De => format!("{user} hat die Gruppe verlassen."),
        Locale::En => format!("{user} left the group."),
    }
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
