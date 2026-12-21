//! Friends, friend codes and message requests (#563,
//! web/src/i18n/catalogs/friends.ts): the friend list, the requests page,
//! the friend code, the profile card's button and a request's bar in a
//! conversation.

use crate::{Locale, get};

crate::strings! {
    nav_friends = "Freunde" | "Friends";
    nav_requests = "Anfragen" | "Requests";
    page_title = "Freunde" | "Friends";
    tab_online = "Online" | "Online";
    tab_all = "Alle" | "All";
    tab_pending = "Ausstehend" | "Pending";
    tab_add = "Hinzufügen" | "Add";
    list_empty = "Noch keine Freunde. Schick eine Anfrage per Benutzername, Freundescode oder über das Profil von jemandem."
        | "No friends yet. Send a request by username, friend code or from someone’s profile.";
    list_load_failed = "Die Freundesliste konnte nicht geladen werden."
        | "Couldn’t load your friends.";
    active_title = "Gerade aktiv" | "Active now";
    active_all = "Alle anzeigen" | "Show all";
    active_fewer = "Weniger anzeigen" | "Show fewer";
    active_to_call = "Zum Anruf" | "Go to call";
    active_ended = "Beendet" | "Ended";
    status_online = "Online" | "Online";
    status_idle = "Abwesend" | "Away";
    status_dnd = "Nicht stören" | "Do not disturb";
    search_label = "Freunde suchen" | "Search friends";
    online_empty = "Gerade ist niemand online." | "Nobody is online right now.";
    blocked_link = "Blockierte Personen" | "Blocked people";
    pending_empty = "Keine offenen Anfragen." | "No open requests.";
    pending_incoming = "Eingegangen" | "Received";
    pending_outgoing = "Gesendet" | "Sent";
    action_message = "Nachricht" | "Message";
    action_remove = "Entfernen" | "Remove";
    action_remove_hint = "Eure Unterhaltung bleibt erhalten. Ihr könnt euch weiter schreiben."
        | "Your conversation stays. You can keep writing to each other.";
    action_accept = "Annehmen" | "Accept";
    action_decline = "Ablehnen" | "Decline";
    action_withdraw = "Zurückziehen" | "Withdraw";
    action_failed = "Das hat nicht geklappt." | "That didn’t work.";
    add_open = "Freund hinzufügen" | "Add a friend";
    add_title = "Freund hinzufügen" | "Add a friend";
    add_hint = "Gib den Benutzernamen oder Freundescode einer Person ein, etwa @lena oder K7QX-M2PD. Sie sieht deine Anfrage unter „Freunde“."
        | "Enter someone’s username or friend code, like @lena or K7QX-M2PD. They see your request under “Friends”.";
    add_label = "Benutzername oder Freundescode" | "Username or friend code";
    add_submit = "Anfrage senden" | "Send request";
    send_failed = "Die Anfrage wurde nicht gesendet." | "The request wasn’t sent.";
    code_title = "Dein Freundescode" | "Your friend code";
    code_hint = "Wer diesen Code hat, kann dir eine Freundschaftsanfrage schicken."
        | "Anyone with this code can send you a friend request.";
    code_copy = "Kopieren" | "Copy";
    code_copied = "Freundescode kopiert." | "Friend code copied.";
    code_copy_link = "Link kopieren" | "Copy link";
    code_link_copied = "Link kopiert." | "Link copied.";
    code_qr = "QR-Code" | "QR code";
    code_qr_label = "QR-Code mit dem Link zu deinem Freundescode"
        | "QR code with the link to your friend code";
    code_regenerate_note = "Ein neuer Code macht alte Links und QR-Codes ungültig."
        | "A new code makes old links and QR codes stop working.";
    code_regenerate = "Neuen Code erstellen" | "Create a new code";
    code_regenerate_confirm = "Neuen Freundescode erstellen?" | "Create a new friend code?";
    code_regenerate_hint = "Der alte Code funktioniert danach nicht mehr. Schon gesendete Anfragen bleiben."
        | "The old code stops working. Requests already sent stay.";
    code_regenerate_failed = "Kein neuer Code erstellt." | "No new code created.";
    code_loading = "Code wird geladen …" | "Loading code …";
    card_add = "Freund hinzufügen" | "Add friend";
    card_pending = "Anfrage gesendet" | "Request sent";
    card_incoming = "Anfrage annehmen" | "Accept request";
    card_friends = "Befreundet" | "Friends";
    requests_title = "Nachrichtenanfragen" | "Message requests";
    requests_hint = "Leute von deinen Servern, die dir schreiben möchten. Erst wenn du annimmst, landen sie bei deinen Direktnachrichten."
        | "People from your servers who want to message you. They join your direct messages only once you accept.";
    requests_empty = "Keine Nachrichtenanfragen." | "No message requests.";
    requests_load_failed = "Die Anfragen konnten nicht geladen werden."
        | "Couldn’t load the requests.";
    requests_open = "Ansehen" | "View";
    /// The toast after declining a request in its conversation (GEL-318).
    requests_declined = "Anfrage abgelehnt." | "Request declined.";
    new_message_friend = "Freund" | "Friend";
    /// Above the sender in the popup of a friend request (GEL-242).
    toast_label = "Freundschaftsanfrage" | "Friend request";
    /// The person menu's and the profile's way to end a friendship
    /// (GEL-313).
    action_unfriend = "Freund entfernen" | "Remove friend";
    /// A nickname only the account sees (GEL-313).
    nickname_set = "Spitzname festlegen" | "Set nickname";
    nickname_remove = "Spitzname entfernen" | "Remove nickname";
    nickname_label = "Spitzname" | "Nickname";
    nickname_hint = "Nur du siehst diesen Namen. Andere sehen weiter den Namen des Kontos."
        | "Only you see this name. Others keep seeing the account’s name.";
    nickname_failed = "Der Spitzname wurde nicht gespeichert." | "The nickname wasn’t saved.";
}

/// The title of the nickname dialog (GEL-313).
pub fn nickname_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Spitzname für {name}"),
        Locale::En => format!("Nickname for {name}"),
    }
}

/// "über Atelier, Club und 2 weitere" (GEL-318): the servers someone who
/// asks to write shares with the user, `names` of `count` in all.
pub fn requests_via<S: AsRef<str>>(names: &[S], count: usize) -> String {
    let more = count.saturating_sub(names.len()) as u64;
    let mut items: Vec<String> = names.iter().map(|n| n.as_ref().to_owned()).collect();
    if more > 0 {
        items.push(match get() {
            Locale::De => crate::plural(more, "einen weiteren".into(), format!("{more} weitere")),
            Locale::En => format!("{more} more"),
        });
    }
    let list = crate::intl::and_list(&items);
    match get() {
        Locale::De => format!("über {list}"),
        Locale::En => format!("via {list}"),
    }
}

/// The popup and the notification of a new friend request (GEL-242).
pub fn toast_incoming(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} hat dir eine Freundschaftsanfrage geschickt"),
        Locale::En => format!("{name} sent you a friend request"),
    }
}

/// The popup and the notification once someone accepted the account's
/// friend request (GEL-242).
pub fn toast_accepted(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} hat deine Freundschaftsanfrage angenommen"),
        Locale::En => format!("{name} accepted your friend request"),
    }
}

/// What a screen reader hears of the requests in the DM button's count
/// (GEL-242).
pub fn pending_label(count: u64) -> String {
    match get() {
        Locale::De => crate::plural(
            count,
            format!("{count} offene Anfrage"),
            format!("{count} offene Anfragen"),
        ),
        Locale::En => crate::plural(
            count,
            format!("{count} open request"),
            format!("{count} open requests"),
        ),
    }
}

/// Where a search of the friend list finds nobody (GEL-285).
pub fn search_empty(query: &str) -> String {
    match get() {
        Locale::De => format!("Niemand passt zu „{query}“."),
        Locale::En => format!("Nobody matches “{query}”."),
    }
}

/// "{name} aus deinen Freunden entfernen?"
pub fn action_remove_confirm(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} aus deinen Freunden entfernen?"),
        Locale::En => format!("Remove {name} from your friends?"),
    }
}

/// "Anfrage an {name} gesendet."
pub fn add_sent(name: &str) -> String {
    match get() {
        Locale::De => format!("Anfrage an {name} gesendet."),
        Locale::En => format!("Request sent to {name}."),
    }
}

/// "Du und {name} seid jetzt befreundet."
pub fn add_friends(name: &str) -> String {
    match get() {
        Locale::De => format!("Du und {name} seid jetzt befreundet."),
        Locale::En => format!("You and {name} are friends now."),
    }
}

/// The bar instead of the composer while someone's request waits.
pub fn bar_incoming(name: &str) -> String {
    match get() {
        Locale::De => format!(
            "{name} möchte dir schreiben. Wenn du annimmst, könnt ihr euch frei schreiben. Befreundet seid ihr dadurch nicht."
        ),
        Locale::En => format!(
            "{name} wants to message you. If you accept, you can write freely. It doesn’t make you friends."
        ),
    }
}

/// The note above the composer while the user's own request waits.
pub fn bar_outgoing(name: &str, count: i64) -> String {
    match (get(), count == 1) {
        (Locale::De, true) => format!(
            "Nachrichtenanfrage: Bis {name} annimmt, geht noch {count} Nachricht, nur Text ohne Links."
        ),
        (Locale::De, false) => format!(
            "Nachrichtenanfrage: Bis {name} annimmt, gehen noch {count} Nachrichten, nur Text ohne Links."
        ),
        (Locale::En, true) => format!(
            "Message request: until {name} accepts, {count} more message can go, text only without links."
        ),
        (Locale::En, false) => format!(
            "Message request: until {name} accepts, {count} more messages can go, text only without links."
        ),
    }
}

/// The note once the user's request has used up its messages.
pub fn bar_outgoing_full(name: &str) -> String {
    match get() {
        Locale::De => {
            format!(
                "Nachrichtenanfrage: Warte, bis {name} annimmt. Mehr Nachrichten gehen erst danach."
            )
        }
        Locale::En => {
            format!("Message request: wait until {name} accepts. More messages can go after that.")
        }
    }
}

/// "Nachrichtenanfrage · {servers}" in the new-message dialog.
pub fn new_message_request(servers: &str) -> String {
    match get() {
        Locale::De => format!("Nachrichtenanfrage · {servers}"),
        Locale::En => format!("Message request · {servers}"),
    }
}

/// "Bis zur Annahme {count} Nachrichten, nur Text ohne Links": the line
/// under a message request in the new-message dialog (GEL-261).
pub fn new_message_request_rule(count: i64) -> String {
    match get() {
        Locale::De => format!("Bis zur Annahme {count} Nachrichten, nur Text ohne Links"),
        Locale::En => format!("{count} messages until they accept, text only without links"),
    }
}
