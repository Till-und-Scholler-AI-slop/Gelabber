//! Feedback to the instance's operators (web/src/i18n/catalogs/feedback.ts,
//! #542): the "Feedback geben" dialog and Einstellungen → Feedback. System
//! names (Linux, macOS, …) and the version are the same in every language
//! and come from elsewhere; language names come from `language`.

use crate::{Locale, get, plural};

crate::strings! {
    dialog_title = "Feedback geben" | "Give feedback";
    /// `<link>` goes to Einstellungen → Feedback and closes the dialog.
    dialog_unread = "<link>Neue Antwort</link>" | "<link>New reply</link>";
    kind_label = "Worum geht es?" | "What is it about?";
    kind_idea = "Idee" | "Idea";
    kind_problem = "Problem" | "Problem";
    kind_praise = "Lob" | "Praise";
    text_label = "Deine Nachricht" | "Your message";
    text_placeholder_idea = "Was würdest du dir wünschen?" | "What would you like?";
    text_placeholder_problem = "Was ist passiert?" | "What happened?";
    text_placeholder_praise = "Was gefällt dir?" | "What do you like?";
    text_required = "Schreib ein paar Worte." | "Write a few words.";
    text_too_long = "Höchstens 4.000 Zeichen." | "At most 4,000 characters.";
    image_attach = "Bild anhängen" | "Attach image";
    image_remove = "Bild entfernen" | "Remove image";
    image_alt = "Angehängtes Bild" | "Attached image";
    /// The web's hint ends on pasting; the app takes no image from the
    /// clipboard but one dropped on the window (the owner's wording).
    image_attached = "Bild angehängt." | "Image attached.";
    image_replaced = "Bild ersetzt." | "Image replaced.";
    image_wrong_type = "Nur PNG, JPEG oder WebP." | "Only PNG, JPEG or WebP.";
    image_too_large = "Das Bild ist größer als 5 MB." | "The image is larger than 5 MB.";
    image_invalid = "Bild geht nicht. Versuche ein anderes."
        | "That image doesn’t work. Try another one.";
    diagnostics_label = "Diagnose mitschicken" | "Send diagnostics";
    /// Prevents: leaving it off for fear of private data.
    diagnostics_hint = "Ohne Adressen und Gerätenamen." | "Without addresses and device names.";
    diagnostics_show = "Inhalt ansehen" | "View content";
    diagnostics_refused = "Diagnose nicht angenommen. Sende ohne sie."
        | "Diagnostics not accepted. Send without them.";
    context_title = "Mit App-Version und Seite" | "With app version and page";
    context_app = "App" | "App";
    context_system = "System" | "System";
    context_version = "Version" | "Version";
    context_language = "Sprache" | "Language";
    context_page = "Seite" | "Page";
    context_diagnostics = "Diagnose" | "Diagnostics";
    context_web_app = "Web-App" | "Web app";
    context_unknown_system = "Unbekannt" | "Unknown";
    context_nothing_else = "Sonst nichts." | "Nothing else.";
    submit = "Senden" | "Send";
    sending = "Wird gesendet …" | "Sending…";
    toast_sent = "Danke! Dein Feedback ist angekommen." | "Thanks! Your feedback has arrived.";
    toast_view = "Ansehen" | "View";
    context_desktop_app = "Desktop-App" | "Desktop app";
    area_give = "Feedback geben" | "Give feedback";
    area_load_failed = "Feedback nicht geladen." | "Feedback not loaded.";
    area_empty = "Noch kein Feedback." | "No feedback yet.";
    area_more = "Mehr laden" | "Load more";
    status_open = "Offen" | "Open";
    status_done = "Erledigt" | "Done";
    thread_sent_along = "Mitgeschickt" | "Sent along";
    thread_you = "Du" | "You";
    thread_operators = "Betreiber" | "Operators";
    thread_new = "Neu" | "New";
    /// Prevents: writing a second entry.
    thread_done_note = "Erledigt. Eine Antwort öffnet es wieder." | "Done. A reply opens it again.";
    thread_reply = "Antworten" | "Reply";
    thread_reply_label = "Deine Antwort" | "Your reply";
    thread_reply_sent = "Antwort gesendet." | "Reply sent.";
    /// A reply refused with `text: too_many` (`thread.full`).
    thread_full = "Voll. Höchstens 200 Nachrichten." | "Full. At most 200 messages.";
    /// A reply to an entry the operators deleted meanwhile (the web's
    /// `toasts.feedbackGone` of the operator catalog).
    entry_gone = "Dieses Feedback gibt es nicht mehr." | "That feedback no longer exists.";
}

/// `text.left`: the counter under the text from 3,600 characters on.
pub fn text_left(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("Noch {n} Zeichen"),
        Locale::En => format!("{n} {}", plural(count, "character left", "characters left")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Locale, on_this_thread};

    #[test]
    fn the_counter_counts_like_the_web() {
        let german = on_this_thread(Locale::De);
        assert_eq!(text_left(1), "Noch 1 Zeichen");
        assert_eq!(text_left(400), "Noch 400 Zeichen");
        drop(german);
        let _english = on_this_thread(Locale::En);
        assert_eq!(text_left(1), "1 character left");
        assert_eq!(text_left(1000), "1,000 characters left");
    }
}
