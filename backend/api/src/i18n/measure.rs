//! The mails about an operator's block, delisting or disabling (GEL-176),
//! in the recipient's [`Locale`]: what happened, the reason, the end date
//! if any, whom to contact and that a reply asks for a review. `base` is
//! the public URL without a trailing slash; without a contact the mail
//! names the instance's imprint.

use super::Locale;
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
    let contact = match &notice.contact {
        Some(contact) => contact.label().to_owned(),
        None => match locale {
            Locale::De => format!("{base}/de/impressum"),
            Locale::En => format!("{base}/en/imprint"),
        },
    };
    let reason = &notice.reason;
    match locale {
        Locale::De => {
            let (subject, what) = match kind {
                Kind::Blocked { server_name } => (
                    format!("Dein Server „{server_name}“ wurde gesperrt"),
                    format!(
                        "die Betreiber von {instance} haben deinen Server „{server_name}“ \
                         gesperrt. Niemand kann ihn öffnen; du kannst ihn nur noch verlassen \
                         oder löschen."
                    ),
                ),
                Kind::Delisted { server_name } => (
                    format!("Dein Server „{server_name}“ ist nicht mehr im Verzeichnis"),
                    format!(
                        "die Betreiber von {instance} haben deinen Server „{server_name}“ \
                         aus dem Verzeichnis genommen. Seine Mitglieder können ihn weiter \
                         nutzen, aber du kannst ihn nicht wieder eintragen."
                    ),
                ),
                Kind::Disabled => (
                    "Dein Gelabber-Konto wurde gesperrt".to_owned(),
                    format!(
                        "die Betreiber von {instance} haben dein Gelabber-Konto gesperrt. \
                         Du bist auf allen Geräten abgemeldet und kannst dich nicht mehr \
                         anmelden."
                    ),
                ),
            };
            let until = notice
                .until
                .map(|until| format!("Endet am: {}\n", until.format("%d.%m.%Y, %H:%M UTC")))
                .unwrap_or_default();
            (
                subject,
                format!(
                    "Hallo,\n\n\
                     {what}\n\n\
                     Grund: {reason}\n\
                     {until}\n\
                     Wende dich an den Betreiber: {contact}\n\n\
                     Um eine Überprüfung zu bitten, antworte auf diese E-Mail.\n"
                ),
            )
        }
        Locale::En => {
            let (subject, what) = match kind {
                Kind::Blocked { server_name } => (
                    format!("Your server “{server_name}” has been blocked"),
                    format!(
                        "The operators of {instance} have blocked your server \
                         “{server_name}”. Nobody can open it; you can only leave or \
                         delete it."
                    ),
                ),
                Kind::Delisted { server_name } => (
                    format!("Your server “{server_name}” is no longer in the directory"),
                    format!(
                        "The operators of {instance} have removed your server \
                         “{server_name}” from the directory. Its members can still use \
                         it, but you cannot list it again."
                    ),
                ),
                Kind::Disabled => (
                    "Your Gelabber account has been blocked".to_owned(),
                    format!(
                        "The operators of {instance} have blocked your Gelabber account. \
                         You have been signed out on all devices and cannot sign in."
                    ),
                ),
            };
            let until = notice
                .until
                .map(|until| format!("Ends on: {}\n", until.format("%d/%m/%Y, %H:%M UTC")))
                .unwrap_or_default();
            (
                subject,
                format!(
                    "Hi,\n\n\
                     {what}\n\n\
                     Reason: {reason}\n\
                     {until}\n\
                     Contact the operator: {contact}\n\n\
                     To ask for a review, reply to this email.\n"
                ),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::OperatorContact;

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
