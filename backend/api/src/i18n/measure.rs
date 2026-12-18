//! The mails about an operator's block, delisting or disabling (GEL-176),
//! in the recipient's [`Locale`]: what happened, the reason, the end date
//! if any, whom to contact and that a reply asks for a review. `base` is
//! the public URL without a trailing slash; without a contact the mail
//! names the instance's imprint.

use super::Locale;
use crate::config::OperatorContact;
use crate::mail::MeasureNotice;

/// What the operators did.
#[derive(Debug, Clone, Copy)]
pub enum Kind<'a> {
    Blocked { server_name: &'a str },
    Delisted { server_name: &'a str },
    Disabled,
}

pub fn render(
    locale: Locale,
    kind: Kind<'_>,
    notice: &MeasureNotice,
    base: &str,
    instance: &str,
) -> (String, String) {
    let (subject, what) = what(locale, kind, instance);
    let facts = facts(locale, notice, base);
    let body = match locale {
        Locale::De => format!(
            "Hallo,\n\n\
             {what}\n\n\
             {facts}\n\n\
             Um eine Überprüfung zu bitten, antworte auf diese E-Mail.\n"
        ),
        Locale::En => format!(
            "Hi,\n\n\
             {what}\n\n\
             {facts}\n\n\
             To ask for a review, reply to this email.\n"
        ),
    };
    (subject, body)
}

/// The same measure as an official message in the app (GEL-191): what
/// happened, the reason, the end date if any and whom to contact, without
/// the greeting and the line about replying.
pub fn message(
    locale: Locale,
    kind: Kind<'_>,
    notice: &MeasureNotice,
    base: &str,
    instance: &str,
) -> String {
    let (_, what) = what(locale, kind, instance);
    // The mail's German sentence follows "Hallo," and starts small.
    let mut chars = what.chars();
    let what: String = chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    format!("{what}\n\n{}", facts(locale, notice, base))
}

/// The subject and the sentence that says what the operators did.
fn what(locale: Locale, kind: Kind<'_>, instance: &str) -> (String, String) {
    match (locale, kind) {
        (Locale::De, Kind::Blocked { server_name }) => (
            format!("Dein Server „{server_name}“ wurde gesperrt"),
            format!(
                "die Betreiber von {instance} haben deinen Server „{server_name}“ \
                 gesperrt. Niemand kann ihn öffnen; du kannst ihn nur noch verlassen \
                 oder löschen."
            ),
        ),
        (Locale::De, Kind::Delisted { server_name }) => (
            format!("Dein Server „{server_name}“ ist nicht mehr im Verzeichnis"),
            format!(
                "die Betreiber von {instance} haben deinen Server „{server_name}“ \
                 aus dem Verzeichnis genommen. Seine Mitglieder können ihn weiter \
                 nutzen, aber du kannst ihn nicht wieder eintragen."
            ),
        ),
        (Locale::De, Kind::Disabled) => (
            "Dein Gelabber-Konto wurde gesperrt".to_owned(),
            format!(
                "die Betreiber von {instance} haben dein Gelabber-Konto gesperrt. \
                 Du bist auf allen Geräten abgemeldet und kannst dich nicht mehr \
                 anmelden."
            ),
        ),
        (Locale::En, Kind::Blocked { server_name }) => (
            format!("Your server “{server_name}” has been blocked"),
            format!(
                "The operators of {instance} have blocked your server \
                 “{server_name}”. Nobody can open it; you can only leave or \
                 delete it."
            ),
        ),
        (Locale::En, Kind::Delisted { server_name }) => (
            format!("Your server “{server_name}” is no longer in the directory"),
            format!(
                "The operators of {instance} have removed your server \
                 “{server_name}” from the directory. Its members can still use \
                 it, but you cannot list it again."
            ),
        ),
        (Locale::En, Kind::Disabled) => (
            "Your Gelabber account has been blocked".to_owned(),
            format!(
                "The operators of {instance} have blocked your Gelabber account. \
                 You have been signed out on all devices and cannot sign in."
            ),
        ),
    }
}

/// Whom a mail tells people to contact: the operator's contact, or
/// without one the instance's imprint in `locale`.
pub fn contact(locale: Locale, contact: Option<&OperatorContact>, base: &str) -> String {
    match contact {
        Some(contact) => contact.label().to_owned(),
        None => match locale {
            Locale::De => format!("{base}/de/impressum"),
            Locale::En => format!("{base}/en/imprint"),
        },
    }
}

/// The reason, the end date if any and whom to contact, one per line.
fn facts(locale: Locale, notice: &MeasureNotice, base: &str) -> String {
    let contact = contact(locale, notice.contact.as_ref(), base);
    let reason = &notice.reason;
    match locale {
        Locale::De => {
            let until = notice
                .until
                .map(|until| format!("Endet am: {}\n", until.format("%d.%m.%Y, %H:%M UTC")))
                .unwrap_or_default();
            format!("Grund: {reason}\n{until}\nWende dich an den Betreiber: {contact}")
        }
        Locale::En => {
            let until = notice
                .until
                .map(|until| format!("Ends on: {}\n", until.format("%d/%m/%Y, %H:%M UTC")))
                .unwrap_or_default();
            format!("Reason: {reason}\n{until}\nContact the operator: {contact}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://chat.example.org";

    fn notice(contact: Option<OperatorContact>) -> MeasureNotice {
        MeasureNotice {
            reason: "Spam im Verzeichnis".into(),
            until: Some(
                chrono::DateTime::parse_from_rfc3339("2027-01-31T23:00:00Z")
                    .unwrap()
                    .into(),
            ),
            contact,
            reply_to: None,
        }
    }

    #[test]
    fn a_measure_mail_says_why_until_when_and_whom_to_contact() {
        let mail = Some(OperatorContact::Mail("abuse@example.org".into()));
        let (subject, body) = render(
            Locale::De,
            Kind::Blocked {
                server_name: "Keller",
            },
            &notice(mail),
            BASE,
            "chat.example.org",
        );
        assert_eq!(subject, "Dein Server „Keller“ wurde gesperrt");
        assert!(
            body.contains(
                "\n\nGrund: Spam im Verzeichnis\nEndet am: 31.01.2027, 23:00 UTC\n\n\
                 Wende dich an den Betreiber: abuse@example.org\n\n\
                 Um eine Überprüfung zu bitten, antworte auf diese E-Mail.\n"
            ),
            "{body}"
        );

        // Without an end date the line is left out; a page is named as is.
        let mut open = notice(Some(OperatorContact::Web(
            "https://example.org/kontakt".into(),
        )));
        open.until = None;
        let (subject, body) = render(Locale::En, Kind::Disabled, &open, BASE, "chat.example.org");
        assert_eq!(subject, "Your Gelabber account has been blocked");
        assert!(
            body.contains(
                "\n\nReason: Spam im Verzeichnis\n\n\
                 Contact the operator: https://example.org/kontakt\n\n\
                 To ask for a review, reply to this email.\n"
            ),
            "{body}"
        );
    }

    #[test]
    fn the_message_in_the_app_says_the_same_without_greeting_or_reply() {
        let mail = Some(OperatorContact::Mail("abuse@example.org".into()));
        let message = message(
            Locale::De,
            Kind::Disabled,
            &notice(mail),
            BASE,
            "chat.example.org",
        );
        assert_eq!(
            message,
            "Die Betreiber von chat.example.org haben dein Gelabber-Konto gesperrt. \
             Du bist auf allen Geräten abgemeldet und kannst dich nicht mehr anmelden.\n\n\
             Grund: Spam im Verzeichnis\nEndet am: 31.01.2027, 23:00 UTC\n\n\
             Wende dich an den Betreiber: abuse@example.org"
        );
    }

    #[test]
    fn without_a_contact_the_mail_names_the_imprint() {
        let kind = Kind::Delisted {
            server_name: "Keller",
        };
        let (_, de) = render(Locale::De, kind, &notice(None), BASE, "chat.example.org");
        assert!(
            de.contains("Wende dich an den Betreiber: https://chat.example.org/de/impressum\n"),
            "{de}"
        );
        let (subject, en) = render(Locale::En, kind, &notice(None), BASE, "chat.example.org");
        assert_eq!(
            subject,
            "Your server “Keller” is no longer in the directory"
        );
        assert!(
            en.contains("Ends on: 31/01/2027, 23:00 UTC\n\nContact the operator: https://chat.example.org/en/imprint\n"),
            "{en}"
        );
    }
}
