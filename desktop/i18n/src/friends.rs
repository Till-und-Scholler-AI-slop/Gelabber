//! Friends, friend codes and message requests (#563,
//! web/src/i18n/catalogs/friends.ts): the friend list, the requests page,
//! the friend code, the profile card's button and a request's bar in a
//! conversation.

use crate::{Locale, get};

crate::strings! {
    /// The page of friends and requests, and its row over the direct
    /// messages.
    people = "Leute" | "People";
    group_requests = "Offene Anfragen" | "Open requests";
    group_calls = "Im Anruf" | "In a call";
    group_offline = "Offline" | "Offline";
    /// Under the name of someone who sent a friend request.
    wants_friend = "möchte befreundet sein" | "wants to be friends";
    sent_title = "Gesendete Anfragen" | "Sent requests";
    sent_empty = "Keine gesendeten Anfragen." | "No sent requests.";
    list_empty = "Noch keine Freunde." | "No friends yet.";
    list_load_failed = "Freundesliste nicht geladen." | "Friends not loaded.";
    active_all = "Alle anzeigen" | "Show all";
    active_fewer = "Weniger anzeigen" | "Show fewer";
    active_to_call = "Zum Anruf" | "Go to call";
    active_ended = "Beendet" | "Ended";
    status_online = "Online" | "Online";
    status_idle = "Abwesend" | "Away";
    status_dnd = "Nicht stören" | "Do not disturb";
    search_label = "Freunde suchen" | "Search friends";
    blocked_link = "Blockierte Personen" | "Blocked people";
    action_message = "Nachricht" | "Message";
    /// Prevents: fearing that the messages go.
    action_remove_hint = "Eure Unterhaltung bleibt." | "Your conversation stays.";
    action_remove = "Entfernen" | "Remove";
    action_accept = "Annehmen" | "Accept";
    action_decline = "Ablehnen" | "Decline";
    action_withdraw = "Zurückziehen" | "Withdraw";
    action_failed = "Das hat nicht geklappt." | "That didn’t work.";
    add_open = "Freund hinzufügen" | "Add a friend";
    add_title = "Freund hinzufügen" | "Add a friend";
    /// Prevents: typing the display name.
    add_hint = "Zum Beispiel @lena oder K7QX-M2PD" | "For example @lena or K7QX-M2PD";
    add_label = "Benutzername oder Freundescode" | "Username or friend code";
    add_submit = "Anfrage senden" | "Send request";
    send_failed = "Anfrage nicht gesendet." | "Request not sent.";
    code_title = "Dein Freundescode" | "Your friend code";
    code_copy_link = "Link kopieren" | "Copy link";
    code_qr_label = "QR-Code zu deinem Freundescode" | "QR code for your friend code";
    code_regenerate = "Neuen Code erstellen" | "Create a new code";
    code_regenerate_confirm = "Neuen Freundescode erstellen?" | "Create a new friend code?";
    /// Prevents: cutting off links that are still in use.
    code_regenerate_hint = "Alter Code und alte Links gelten nicht mehr." | "The old code and its links stop working.";
    code_regenerate_failed = "Kein neuer Code erstellt." | "No new code created.";
    code_loading = "Code wird geladen …" | "Loading code…";
    card_add = "Freund hinzufügen" | "Add friend";
    card_incoming = "Anfrage annehmen" | "Accept request";
    requests_open = "Ansehen" | "View";
    requests_load_failed = "Anfragen nicht geladen." | "Requests not loaded.";
    /// The toast after declining a request (GEL-318).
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
    /// Prevents: holding back for fear that it is seen.
    nickname_hint = "Nur du siehst ihn." | "Only you see it.";
    nickname_failed = "Spitzname nicht gespeichert." | "Nickname not saved.";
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
        Locale::De => format!("{name} möchte dir schreiben."),
        Locale::En => format!("{name} wants to message you."),
    }
}

/// The note above the composer while the user's own request waits.
pub fn bar_outgoing(name: &str, count: i64) -> String {
    match get() {
        Locale::De => format!(
            "Bis {name} annimmt: noch {count} {}, nur Text.",
            crate::plural(count.unsigned_abs(), "Nachricht", "Nachrichten")
        ),
        Locale::En => format!(
            "Until {name} accepts: {count} more {}, text only.",
            crate::plural(count.unsigned_abs(), "message", "messages")
        ),
    }
}

/// The note once the user's request has used up its messages.
pub fn bar_outgoing_full(name: &str) -> String {
    match get() {
        Locale::De => format!("Warte, bis {name} annimmt."),
        Locale::En => format!("Wait until {name} accepts."),
    }
}

/// "Bis zur Annahme {count} Nachrichten, nur Text ohne Links.": the line
/// under a message request in the new-message dialog (GEL-261).
/// Prevents: sending more than arrives.
pub fn new_message_request_rule(count: i64) -> String {
    match get() {
        Locale::De => format!("Bis zur Annahme {count} Nachrichten, nur Text ohne Links."),
        Locale::En => format!("{count} messages until they accept, text only without links."),
    }
}
