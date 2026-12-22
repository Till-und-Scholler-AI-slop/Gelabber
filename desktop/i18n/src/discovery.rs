//! The server directory "Entdecken" (web/src/i18n/catalogs/discovery.ts):
//! the page, its sidebar, the rows and their actions, the request dialog
//! and the toast of an accepted request. The report dialog, which also
//! reports a message or a person (GEL-131), keeps its texts here too
//! (web/src/i18n/catalogs/reports.ts), as do the flag to a server's
//! moderators and the notices of handled reports (GEL-136). Language names
//! are the API's endonyms, not catalog strings.

use crate::{Locale, get, plural};

crate::strings! {
    page_title = "Entdecken" | "Discover";
    page_lead = "Server, die ihre Inhaber ins Verzeichnis gestellt haben. Alle anderen bleiben unsichtbar."
        | "Servers their owners have put in the directory. All others stay invisible.";
    page_search = "Nach Name oder Beschreibung suchen" | "Search by name or description";
    page_empty = "Keine Server gefunden." | "No servers found.";
    page_more = "Mehr laden" | "Load more";
    page_load_failed = "Das Verzeichnis konnte nicht geladen werden."
        | "The directory could not be loaded.";
    page_list_label = "Server im Verzeichnis" | "Servers in the directory";
    sidebar_label = "Entdecken" | "Discover";
    sidebar_language = "Sprache" | "Language";
    sidebar_topic = "Thema" | "Topic";
    sidebar_all = "Alle" | "All";
    topic_gaming = "Gaming" | "Gaming";
    topic_music = "Musik" | "Music";
    topic_art = "Kunst" | "Art";
    topic_tech = "Technik" | "Tech";
    topic_study = "Lernen" | "Study";
    topic_community = "Community" | "Community";
    topic_other = "Sonstiges" | "Other";
    /// What members see of their own server (GEL-168).
    listed_open = "In Entdecken gelistet · Beitritt offen"
        | "Listed in Discover · Open to join";
    listed_request = "In Entdecken gelistet · Beitritt auf Anfrage"
        | "Listed in Discover · Join by request";
    /// The listing behind a server tag (GEL-98).
    card_title = "Server im Verzeichnis" | "Server in the directory";
    card_unavailable = "Dieser Server ist nicht verfügbar." | "This server is not available.";
    card_load_failed = "Der Eintrag konnte nicht geladen werden."
        | "The listing couldn’t be loaded.";
    actions_join = "Beitreten" | "Join";
    actions_joining = "Tritt bei…" | "Joining…";
    actions_request = "Beitritt anfragen" | "Request to join";
    actions_requested = "Angefragt" | "Requested";
    actions_declined = "Nicht angenommen" | "Not accepted";
    actions_open = "Öffnen" | "Open";
    request_title = "Beitritt anfragen" | "Request to join";
    request_moderators = "Bis zur Entscheidung können die Moderatoren des Servers dein Profil sehen und dir schreiben."
        | "Until they decide, the server’s moderators can see your profile and message you.";
    request_message = "Nachricht (optional)" | "Message (optional)";
    request_message_required = "Nachricht" | "Message";
    request_message_hint = "Bis zu 300 Zeichen." | "Up to 300 characters.";
    /// Under the server's own question, which does not say that an answer
    /// is optional (GEL-150).
    request_answer_hint = "Optional, bis zu 300 Zeichen." | "Optional, up to 300 characters.";
    request_submit = "Anfrage senden" | "Send request";
    request_sending = "Wird gesendet…" | "Sending…";
    actions_report = "Melden" | "Report";
    actions_withdraw = "Anfrage zurückziehen" | "Withdraw request";
    report_title = "Server melden" | "Report server";
    report_reason = "Grund" | "Reason";
    report_reason_required = "Bitte einen Grund wählen." | "Please choose a reason.";
    report_reasons_spam = "Spam" | "Spam";
    report_reasons_harassment = "Belästigung" | "Harassment";
    report_reasons_sexual = "Sexuelle Inhalte" | "Sexual content";
    report_reasons_illegal = "Rechtswidrige Inhalte" | "Illegal content";
    report_reasons_other = "Sonstiges" | "Other";
    report_details = "Details" | "Details";
    report_details_hint = "Bei „Sonstiges“ nötig. Bis zu 1000 Zeichen."
        | "Required for “Other”. Up to 1,000 characters.";
    report_details_required = "Bei „Sonstiges“ bitte kurz beschreiben, worum es geht."
        | "For “Other”, please describe briefly what it is about.";
    report_submit = "Melden" | "Report";
    report_sending = "Wird gesendet…" | "Sending…";
    report_sent = "Danke, die Meldung ist beim Betreiber."
        | "Thank you, the report has reached the operator.";
    report_title_message = "Nachricht melden" | "Report message";
    report_thanks = "Danke, der Betreiber sieht es sich an."
        | "Thanks, the operator will look at it.";
    flag_title = "An Moderation melden" | "Flag to moderators";
    flag_lead = "Die Moderation dieses Servers sieht die Meldung, nicht der Betreiber."
        | "This server's moderators see this, not the operator.";
    flag_sent = "Danke, die Moderation sieht es sich an."
        | "Thanks, the moderators will look at it.";
    notices_title = "Hinweise" | "Notices";
    notices_dismiss = "Ausblenden" | "Dismiss";
    /// The account's own request to join was declined (GEL-150).
    decline_notice_title = "Deine Beitrittsanfrage wurde nicht angenommen"
        | "Your request to join was not accepted";
    /// The page of the account's own requests (GEL-150).
    own_title = "Deine Anfragen" | "Your requests";
    own_lead = "Server, denen du beitreten möchtest. Eine abgelehnte Anfrage steht hier, bis du wieder anfragen kannst."
        | "Servers you want to join. A declined request stays here until you can ask again.";
    own_list_label = "Deine Beitrittsanfragen" | "Your requests to join";
    own_load_failed = "Deine Anfragen konnten nicht geladen werden."
        | "Your requests couldn’t be loaded.";
    own_empty = "Du hast keine Beitrittsanfragen." | "You have no requests to join.";
    own_withdraw = "Zurückziehen" | "Withdraw";
}

/// The topics of a listing (GEL-168), in the order of the backend's fixed
/// list (`directory/topics.rs`).
pub const TOPICS: [&str; 7] = [
    "gaming",
    "music",
    "art",
    "tech",
    "study",
    "community",
    "other",
];

/// "Musik" for `music`; `None` for a key this app does not know.
pub fn topic(key: &str) -> Option<&'static str> {
    Some(match key {
        "gaming" => topic_gaming(),
        "music" => topic_music(),
        "art" => topic_art(),
        "tech" => topic_tech(),
        "study" => topic_study(),
        "community" => topic_community(),
        "other" => topic_other(),
        _ => return None,
    })
}

/// "Deutsch · Musik · 48 Mitglieder", without what is empty; `members` is
/// [`row_members`].
pub fn row_meta(language: &str, topic: &str, members: &str) -> String {
    let parts = [language, topic, members].into_iter();
    let shown: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    shown.join(" · ")
}

/// `row.members`.
pub fn row_members(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} {}", plural(count, "Mitglied", "Mitglieder")),
        Locale::En => format!("{n} {}", plural(count, "member", "members")),
    }
}

/// `actions.declinedUntil`: the title of "Nicht angenommen"; `date` is
/// formatted already.
pub fn actions_declined_until(date: &str) -> String {
    match get() {
        Locale::De => format!("Du kannst ab dem {date} wieder anfragen."),
        Locale::En => format!("You can ask again from {date}."),
    }
}

/// `own.requestedOn`; `date` is formatted already.
pub fn own_requested_on(date: &str) -> String {
    match get() {
        Locale::De => format!("Angefragt am {date}"),
        Locale::En => format!("Requested on {date}"),
    }
}

/// `request.lead`.
pub fn request_lead(name: &str) -> String {
    match get() {
        Locale::De => format!("Anfrage an {name}"),
        Locale::En => format!("Request to {name}"),
    }
}

/// `actions.more`: the row menu's label.
pub fn actions_more(name: &str) -> String {
    match get() {
        Locale::De => format!("Mehr zu {name}"),
        Locale::En => format!("More about {name}"),
    }
}

/// `report.lead`.
pub fn report_lead(name: &str) -> String {
    match get() {
        Locale::De => format!("Meldung zu {name}. Sie geht an den Betreiber."),
        Locale::En => format!("Report about {name}. It goes to the operator."),
    }
}

/// `title.account`: the person `name`.
pub fn report_title_account(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} melden"),
        Locale::En => format!("Report {name}"),
    }
}

/// `lead.message`: a message of `name`.
pub fn report_lead_message(name: &str) -> String {
    match get() {
        Locale::De => format!(
            "Meldung zur Nachricht von {name}. Sie geht an den Betreiber. Er sieht die Nachricht so, wie sie jetzt ist, auch wenn sie später geändert oder gelöscht wird."
        ),
        Locale::En => format!(
            "Report about a message from {name}. It goes to the operator, who sees the message as it is now, even if it is edited or deleted later."
        ),
    }
}

/// `lead.account`: the person `name`.
pub fn report_lead_account(name: &str) -> String {
    match get() {
        Locale::De => format!(
            "Meldung zu {name}. Sie geht an den Betreiber. Er sieht das Profil so, wie es jetzt ist."
        ),
        Locale::En => {
            format!(
                "Report about {name}. It goes to the operator, who sees the profile as it is now."
            )
        }
    }
}

/// `report.block`: after a report of a message or a person.
pub fn report_block(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} blockieren"),
        Locale::En => format!("Block {name}"),
    }
}

/// `notice.server` and `notice.account`: a report about the server or
/// person `name` was handled (GEL-136).
pub fn notice_named(name: &str) -> String {
    match get() {
        Locale::De => format!("Deine Meldung zu {name} wurde bearbeitet."),
        Locale::En => format!("Your report about {name} was handled."),
    }
}

/// `notice.message`: a report about a message of `name` was handled.
pub fn notice_message(name: &str) -> String {
    match get() {
        Locale::De => format!("Deine Meldung zur Nachricht von {name} wurde bearbeitet."),
        Locale::En => format!("Your report about the message from {name} was handled."),
    }
}

/// `toasts.joined`: a request to join was accepted.
pub fn toasts_joined(name: &str) -> String {
    match get() {
        Locale::De => format!("Du bist jetzt Mitglied von {name}."),
        Locale::En => format!("You are now a member of {name}."),
    }
}

/// `joinNotice.one`: a new request to join, for who answers it (GEL-146).
pub fn join_notice_one(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} möchte beitreten"),
        Locale::En => format!("{name} wants to join"),
    }
}

/// `joinNotice.many`.
pub fn join_notice_many(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} neue Beitrittsanfrage"),
            format!("{count} neue Beitrittsanfragen"),
        ),
        Locale::En => plural(
            count,
            format!("{count} new request to join"),
            format!("{count} new requests to join"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::on_this_thread;

    #[test]
    fn texts_with_names_and_counts_speak_both_languages() {
        let _de = on_this_thread(Locale::De);
        assert_eq!(
            toasts_joined("Filmclub"),
            "Du bist jetzt Mitglied von Filmclub."
        );
        assert_eq!(
            row_meta("Deutsch", topic_music(), &row_members(48)),
            "Deutsch · Musik · 48 Mitglieder"
        );
        assert_eq!(row_meta("", "", &row_members(48)), "48 Mitglieder");
        assert!(TOPICS.iter().all(|key| topic(key).is_some()));
        assert_eq!(topic("sports"), None);
        assert_eq!(row_members(1), "1 Mitglied");
        assert_eq!(report_block("Jonas"), "Jonas blockieren");
        assert_eq!(
            notice_named("Filmclub"),
            "Deine Meldung zu Filmclub wurde bearbeitet."
        );
        drop(_de);
        let _en = on_this_thread(Locale::En);
        assert_eq!(
            toasts_joined("Filmclub"),
            "You are now a member of Filmclub."
        );
        assert_eq!(row_members(1_234), "1,234 members");
        assert_eq!(report_title_account("Jonas"), "Report Jonas");
        assert_eq!(
            notice_message("Jonas"),
            "Your report about the message from Jonas was handled."
        );
    }
}
