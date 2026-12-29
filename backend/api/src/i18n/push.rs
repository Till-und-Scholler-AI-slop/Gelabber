//! Push titles and bodies (issue #314), in the recipient's [`Locale`].
//!
//! The pages carry the same words (`web/src/messages/notificationPrivacy.ts`,
//! `web/src/messages/mentions.ts`, `web/public/sw.js`).

use chrono::{DateTime, Utc};

use super::{Locale, TimeFormat};
use crate::gateway::protocol::EventNews;

/// Title of a hidden notification (#268): who wrote, nothing else.
pub fn new_message_from(locale: Locale, author: &str) -> String {
    match locale {
        Locale::De => format!("Neue Nachricht von {author}"),
        Locale::En => format!("New message from {author}"),
    }
}

/// That title once the notification stands for several messages: what the
/// worker shows from the second on (`data.many`).
pub fn new_messages_from(locale: Locale, author: &str) -> String {
    match locale {
        Locale::De => format!("Neue Nachrichten von {author}"),
        Locale::En => format!("New messages from {author}"),
    }
}

/// Title of a message behind a content notice the reader has not confirmed
/// (GEL-264): where, neither who nor what. The pages say
/// `notify.newMessageIn`.
pub fn new_message_in(locale: Locale, place: &str) -> String {
    match locale {
        Locale::De => format!("Neue Nachricht in {place}"),
        Locale::En => format!("New message in {place}"),
    }
}

/// That title once the notification stands for several messages
/// (`data.many`).
pub fn new_messages_in(locale: Locale, place: &str) -> String {
    match locale {
        Locale::De => format!("Neue Nachrichten in {place}"),
        Locale::En => format!("New messages in {place}"),
    }
}

/// Title of a mention (GEL-514, F12): the person only; the place is the
/// first line of the text. The pages say `notify.mentionedTitle`.
pub fn mentioned_you(locale: Locale, author: &str) -> String {
    match locale {
        Locale::De => format!("{author} hat dich erwähnt"),
        Locale::En => format!("{author} mentioned you"),
    }
}

/// The text of a channel's notification once it stands for several
/// messages, under the place (GEL-514, F13): who wrote the latest. The
/// pages say `notify.byAuthor`.
pub fn by_author(author: &str, preview: &str) -> String {
    format!("{author}: {preview}")
}

/// A message request (#563): who, never what.
pub fn message_request_from(locale: Locale, sender: &str) -> String {
    match locale {
        Locale::De => format!("{sender} möchte dir schreiben"),
        Locale::En => format!("{sender} wants to message you"),
    }
}

/// A friend request (#563).
pub fn friend_request_from(locale: Locale, sender: &str) -> String {
    match locale {
        Locale::De => format!("{sender} hat dir eine Freundschaftsanfrage geschickt"),
        Locale::En => format!("{sender} sent you a friend request"),
    }
}

/// The recipient accepted the account's friend request (GEL-242).
pub fn friend_request_accepted(locale: Locale, recipient: &str) -> String {
    match locale {
        Locale::De => format!("{recipient} hat deine Freundschaftsanfrage angenommen"),
        Locale::En => format!("{recipient} accepted your friend request"),
    }
}

/// The recipient accepted the account's message request (GEL-242).
pub fn message_request_accepted(locale: Locale, recipient: &str) -> String {
    match locale {
        Locale::De => format!("{recipient} hat deine Nachrichtenanfrage angenommen"),
        Locale::En => format!("{recipient} accepted your message request"),
    }
}

/// Someone asked to join a server the reader answers for (GEL-146): who,
/// never what they wrote. The server is the text, left out with the content
/// of notifications hidden (#268). The pages say `joinNotice.one`
/// (web/src/i18n/catalogs/discovery.ts).
pub fn wants_to_join(locale: Locale, who: &str) -> String {
    match locale {
        Locale::De => format!("{who} möchte beitreten"),
        Locale::En => format!("{who} wants to join"),
    }
}

/// The same for several new requests: how many. The pages say
/// `joinNotice.many`.
pub fn new_join_requests(locale: Locale, count: i64) -> String {
    match (locale, count) {
        (Locale::De, 1) => "1 neue Beitrittsanfrage".to_owned(),
        (Locale::De, n) => format!("{n} neue Beitrittsanfragen"),
        (Locale::En, 1) => "1 new request to join".to_owned(),
        (Locale::En, n) => format!("{n} new requests to join"),
    }
}

/// The reader's request to join a server was declined (GEL-150). The text is
/// [`join_request_retry`]. The pages say `declineNotice.title`
/// (web/src/i18n/catalogs/discovery.ts).
pub fn join_request_declined(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Deine Beitrittsanfrage wurde nicht angenommen",
        Locale::En => "Your request to join was not accepted",
    }
}

/// Which server declined, and the day (UTC, as in the mails) from which the
/// reader may ask it again; left out with the content of notifications hidden
/// (#268). The pages say `declineNotice.body`, in the device's time zone.
pub fn join_request_retry(locale: Locale, server: &str, retry_at: DateTime<Utc>) -> String {
    match locale {
        Locale::De => format!(
            "{server}: Du kannst ab dem {} wieder anfragen.",
            retry_at.format("%d.%m.%Y")
        ),
        Locale::En => format!(
            "{server}: You can ask again from {}.",
            retry_at.format("%d/%m/%Y")
        ),
    }
}

/// Title of an official operator message (GEL-191), and the name of its
/// conversation in both clients: "{instance} (Operator)" in every language.
pub fn operator_title(instance: &str) -> String {
    format!("{instance} (Operator)")
}

/// The text of an official operator message's push for an account that
/// hides the content of its notifications (#268).
pub fn new_operator_message(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Neue offizielle Nachricht",
        Locale::En => "New official message",
    }
}

/// Someone reacted to one of the reader's messages (GEL-231): the title of
/// the push, and what the pages and the desktop app say. `others` more
/// people have a reaction on it: the notice stands for them too.
pub fn reacted(locale: Locale, who: &str, emoji: &str, others: i64) -> String {
    match (locale, others) {
        (Locale::De, 0) => format!("{who} hat mit {emoji} auf deine Nachricht reagiert"),
        (Locale::De, 1) => {
            format!("{who} und 1 weitere Person haben mit {emoji} auf deine Nachricht reagiert")
        }
        (Locale::De, n) => {
            format!("{who} und {n} weitere haben mit {emoji} auf deine Nachricht reagiert")
        }
        (Locale::En, 0) => format!("{who} reacted with {emoji} to your message"),
        (Locale::En, 1) => format!("{who} and 1 other reacted with {emoji} to your message"),
        (Locale::En, n) => format!("{who} and {n} others reacted with {emoji} to your message"),
    }
}

/// A due reminder of a saved message (GEL-120), by who wrote it. The pages
/// and the desktop app say the same.
pub fn reminder_of(locale: Locale, author: &str) -> String {
    match locale {
        Locale::De => format!("Erinnerung: Nachricht von {author}"),
        Locale::En => format!("Reminder: message from {author}"),
    }
}

/// The same for an account that hides the content of its notifications
/// (#268).
pub fn reminder_due(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Erinnerung an eine gespeicherte Nachricht",
        Locale::En => "Reminder of a saved message",
    }
}

/// News of a server event someone is going to (GEL-280), by its title. The
/// pages and the desktop app say the same.
pub fn event_news(locale: Locale, news: EventNews, title: &str) -> String {
    match (locale, news) {
        (Locale::De, EventNews::Started) => format!("{title} beginnt"),
        (Locale::En, EventNews::Started) => format!("{title} is starting"),
        (Locale::De, EventNews::Moved) => format!("{title} wurde verschoben"),
        (Locale::En, EventNews::Moved) => format!("{title} was moved"),
        (Locale::De, EventNews::Cancelled) => format!("{title} wurde abgesagt"),
        (Locale::En, EventNews::Cancelled) => format!("{title} was cancelled"),
    }
}

/// The line under it. The server does not know the reader's time zone, so a
/// moved event's push says where the new time is, not when.
pub fn event_news_place(locale: Locale, news: EventNews, voice: &str, server: &str) -> String {
    match (locale, news) {
        (_, EventNews::Started) => format!("{voice} · {server}"),
        (Locale::De, EventNews::Moved) => {
            format!("Die neue Zeit steht in der Übersicht von {server}.")
        }
        (Locale::En, EventNews::Moved) => format!("The new time is in the overview of {server}."),
        (_, EventNews::Cancelled) => server.to_owned(),
    }
}

/// The same for an account that hides the content of its notifications
/// (#268).
pub fn some_event(locale: Locale, news: EventNews) -> &'static str {
    match (locale, news) {
        (Locale::De, EventNews::Started) => "Ein Event beginnt",
        (Locale::En, EventNews::Started) => "An event is starting",
        (Locale::De, EventNews::Moved) => "Ein Event wurde verschoben",
        (Locale::En, EventNews::Moved) => "An event was moved",
        (Locale::De, EventNews::Cancelled) => "Ein Event wurde abgesagt",
        (Locale::En, EventNews::Cancelled) => "An event was cancelled",
    }
}

/// A poll as a push previews it (GEL-90): as `row.poll` in both clients.
pub fn poll(locale: Locale, question: &str) -> String {
    match locale {
        Locale::De => format!("Umfrage: {question}"),
        Locale::En => format!("Poll: {question}"),
    }
}

/// What a recalled push says instead of the deleted message (#277).
pub fn message_deleted(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Nachricht gelöscht",
        Locale::En => "Message deleted",
    }
}

/// What a push that withdraws a notification says (GEL-239). The worker
/// closes the notification instead; only a browser that shows the declarative
/// push itself (the worker is gone or failed) shows this.
pub fn read_elsewhere(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Auf einem anderen Gerät gelesen",
        Locale::En => "Read on another device",
    }
}

/// The action of a message's notification that marks its conversation
/// read (GEL-239), as the pages say `pane.markRead` (web/src/i18n/catalogs/chat.ts).
pub fn mark_as_read(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Als gelesen markieren",
        Locale::En => "Mark as read",
    }
}

/// Title of the notice that this device's pushes are about to end with its
/// session (#616).
pub fn last_call_title(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Benachrichtigungen enden bald",
        Locale::En => "Notifications are about to stop",
    }
}

/// What to do about it. `last`: the session reached the end of its life, so
/// only a new sign-in helps; otherwise opening the app does.
pub fn last_call_body(locale: Locale, last: bool) -> &'static str {
    match (locale, last) {
        (Locale::De, false) => {
            "Du warst länger nicht hier. Öffne Gelabber, damit Benachrichtigungen auf diesem Gerät weiter ankommen."
        }
        (Locale::De, true) => {
            "Die Anmeldung auf diesem Gerät läuft bald ab. Melde dich neu an, damit Benachrichtigungen weiter ankommen."
        }
        (Locale::En, false) => {
            "You have not been here for a while. Open Gelabber to keep notifications coming on this device."
        }
        (Locale::En, true) => {
            "The sign-in on this device ends soon. Sign in again to keep notifications coming."
        }
    }
}

/// What a notification's text ends with when it replaces an older one of
/// its conversation (GEL-201, GEL-514). The service worker puts the number in
/// (`counted` in web/public/sw.js); the pages say the same
/// (`notify.newCount`).
pub fn new_messages(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "{count} neue Nachrichten",
        Locale::En => "{count} new messages",
    }
}

/// Where a message in a voice channel's chat was written (GEL-511): the
/// pages say `toast.voiceChat` (web/src/i18n/catalogs/chat.ts), the
/// desktop app `toast_voice_chat`.
pub fn voice_chat(locale: Locale, voice: &str) -> String {
    match locale {
        Locale::De | Locale::En => format!("Chat in {voice}"),
    }
}

/// A channel whose name could not be read any more.
pub fn unnamed_channel(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Kanal",
        Locale::En => "Channel",
    }
}

/// A mention of somebody no longer around, without the `@`.
pub fn unknown_user(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Unbekannt",
        Locale::En => "Unknown",
    }
}

/// A mention of a role not of the server (GEL-107), without the `@`.
pub fn unknown_role(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "unbekannte Rolle",
        Locale::En => "unknown role",
    }
}

/// A linked channel that not everyone in the conversation sees (GEL-338),
/// without the `#`.
pub fn unknown_channel(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "unbekannter Kanal",
        Locale::En => "unknown channel",
    }
}

/// A time written in a message (GEL-338), on the reader's clock (GEL-260).
pub fn time(locale: Locale, clock: TimeFormat, at: DateTime<Utc>) -> String {
    let format = match (locale, clock) {
        (Locale::De, TimeFormat::H12) => "%d.%m.%Y, %-I:%M %p UTC",
        (Locale::De, _) => "%d.%m.%Y, %H:%M UTC",
        (Locale::En, TimeFormat::H12) => "%d/%m/%Y, %-I:%M %P UTC",
        (Locale::En, _) => "%d/%m/%Y, %H:%M UTC",
    };
    at.format(format).to_string()
}

/// A message that is only a GIF.
pub fn gif(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "GIF",
        Locale::En => "GIF",
    }
}

/// A message that is only files.
pub fn file(locale: Locale) -> &'static str {
    match locale {
        Locale::De => "Datei",
        Locale::En => "File",
    }
}

/// A message that is only files, one of them a spoiler (GEL-112): as
/// `attachment.spoiler` in web/src/i18n/catalogs/chat.ts.
pub fn spoiler(locale: Locale) -> &'static str {
    match locale {
        Locale::De | Locale::En => "Spoiler",
    }
}

/// A voice message (GEL-309) with its length, as the pages say it
/// (`voiceMessage.excerpt` in web/src/i18n/catalogs/chat.ts). Whole seconds,
/// rounded, at least one.
pub fn voice_message(locale: Locale, duration_ms: i32) -> String {
    let seconds = ((duration_ms + 500) / 1000).max(1);
    let length = format!("{}:{:02}", seconds / 60, seconds % 60);
    match locale {
        Locale::De => format!("Sprachnachricht ({length})"),
        Locale::En => format!("Voice message ({length})"),
    }
}

/// "Ada ist live in Lounge.", as the pages say it (`liveText` in
/// web/src/voice/liveNotices.ts).
pub fn live_in(locale: Locale, author: &str, voice: &str) -> String {
    match locale {
        Locale::De => format!("{author} ist live in {voice}."),
        Locale::En => format!("{author} is live in {voice}."),
    }
}

/// The same with the content of notifications hidden (#268): who, not where.
pub fn is_live(locale: Locale, author: &str) -> String {
    match locale {
        Locale::De => format!("{author} ist live"),
        Locale::En => format!("{author} is live"),
    }
}

/// Someone sits in a voice channel that was empty (#616).
pub fn in_voice(locale: Locale, who: &str, voice: &str) -> String {
    match locale {
        Locale::De => format!("{who} ist im Sprachkanal {voice}."),
        Locale::En => format!("{who} is in the voice channel {voice}."),
    }
}

/// The same with the content of notifications hidden (#268): who, not where.
pub fn in_a_voice_channel(locale: Locale, who: &str) -> String {
    match locale {
        Locale::De => format!("{who} ist in einem Sprachkanal"),
        Locale::En => format!("{who} is in a voice channel"),
    }
}

/// Someone rings the recipient into a voice channel (GEL-202), as the pages
/// say it (`ring.notice` in web/src/i18n/catalogs/voice.ts).
pub fn rings_you(locale: Locale, who: &str, voice: &str) -> String {
    match locale {
        Locale::De => format!("{who} holt dich in {voice}"),
        Locale::En => format!("{who} is calling you into {voice}"),
    }
}

/// The same with the content of notifications hidden (#268): who, not where.
pub fn rings_you_somewhere(locale: Locale, who: &str) -> String {
    match locale {
        Locale::De => format!("{who} holt dich in einen Sprachkanal"),
        Locale::En => format!("{who} is calling you into a voice channel"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_texts() {
        let en = Locale::En;
        assert_eq!(new_message_from(en, "Ada"), "New message from Ada");
        assert_eq!(mentioned_you(en, "Ada"), "Ada mentioned you");
        assert_eq!(message_deleted(en), "Message deleted");
        assert_eq!(unnamed_channel(en), "Channel");
        assert_eq!(unknown_user(en), "Unknown");
        assert_eq!(unknown_role(en), "unknown role");
        assert_eq!(gif(en), "GIF");
        assert_eq!(file(en), "File");
    }

    #[test]
    fn a_voice_message_names_its_length() {
        for (ms, length) in [
            (1, "0:01"),
            (41_499, "0:41"),
            (41_500, "0:42"),
            (59_600, "1:00"),
            (600_000, "10:00"),
        ] {
            assert_eq!(
                voice_message(Locale::De, ms),
                format!("Sprachnachricht ({length})")
            );
        }
        assert_eq!(voice_message(Locale::En, 42_000), "Voice message (0:42)");
    }

    #[test]
    fn a_reaction_counts_the_others() {
        let said = |locale, others| reacted(locale, "Ada", "👍", others);
        assert_eq!(said(Locale::En, 0), "Ada reacted with 👍 to your message");
        assert_eq!(
            said(Locale::En, 1),
            "Ada and 1 other reacted with 👍 to your message"
        );
        assert_eq!(
            said(Locale::En, 3),
            "Ada and 3 others reacted with 👍 to your message"
        );
        assert_eq!(
            said(Locale::De, 0),
            "Ada hat mit 👍 auf deine Nachricht reagiert"
        );
        assert_eq!(
            said(Locale::De, 1),
            "Ada und 1 weitere Person haben mit 👍 auf deine Nachricht reagiert"
        );
        assert_eq!(
            said(Locale::De, 3),
            "Ada und 3 weitere haben mit 👍 auf deine Nachricht reagiert"
        );
    }
}
