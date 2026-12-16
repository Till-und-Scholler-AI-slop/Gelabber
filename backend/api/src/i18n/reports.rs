//! The mail that tells a reporter an operator handled their report
//! (GEL-136). It carries the sentence the apps show as the notice, and
//! never the outcome.

use super::Locale;
use crate::operator::reports::Kind;

/// "Your report about {name} was handled", as the apps word the notice:
/// `name` is the server or the person, or for a message its author.
fn sentence(locale: Locale, kind: Kind, name: &str) -> String {
    match (locale, kind) {
        (Locale::De, Kind::Message) => {
            format!("Deine Meldung zur Nachricht von {name} wurde bearbeitet.")
        }
        (Locale::De, Kind::Server | Kind::Account) => {
            format!("Deine Meldung zu {name} wurde bearbeitet.")
        }
        (Locale::En, Kind::Message) => {
            format!("Your report about the message from {name} was handled.")
        }
        (Locale::En, Kind::Server | Kind::Account) => {
            format!("Your report about {name} was handled.")
        }
    }
}

/// Subject and body of [`crate::mail::Mail::ReportHandled`]. `base` is the
/// public URL without a trailing slash.
pub fn handled_mail(
    locale: Locale,
    base: &str,
    instance: &str,
    kind: Kind,
    name: &str,
) -> (String, String) {
    let sentence = sentence(locale, kind, name);
    match locale {
        Locale::De => (
            "Deine Meldung wurde bearbeitet".to_owned(),
            format!(
                "Hallo,\n\n\
                 {sentence}\n\n\
                 Die Betreiber von {instance} haben sie sich angesehen. Danke, \
                 dass du sie geschickt hast.\n\n\
                 {base}/\n"
            ),
        ),
        Locale::En => (
            "Your report was handled".to_owned(),
            format!(
                "Hi,\n\n\
                 {sentence}\n\n\
                 The operators of {instance} have looked at it. Thank you for \
                 sending it.\n\n\
                 {base}/\n"
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mail_says_what_was_reported_and_nothing_more() {
        let (subject, body) = handled_mail(Locale::De, "https://x", "i", Kind::Message, "Tom");
        assert_eq!(subject, "Deine Meldung wurde bearbeitet");
        assert!(body.contains("Deine Meldung zur Nachricht von Tom wurde bearbeitet."));
        let (_, body) = handled_mail(Locale::En, "https://x", "i", Kind::Account, "Tom");
        assert!(body.contains("Your report about Tom was handled."));
        let (_, body) = handled_mail(Locale::En, "https://x", "i", Kind::Server, "Keller");
        assert!(body.contains("Your report about Keller was handled."));
    }
}
