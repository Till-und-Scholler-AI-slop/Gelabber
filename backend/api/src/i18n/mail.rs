//! Account mail (#195): subject and plain-text body, in the account's
//! [`Locale`]. `base` is the public URL without a trailing slash, `instance`
//! its host name. The texts never contain what a registrant typed (name,
//! password): a confirmation mail can reach someone who never asked for it.

use super::Locale;
use crate::mail::Mail;

pub fn render(locale: Locale, mail: &Mail, base: &str, instance: &str) -> (String, String) {
    match locale {
        Locale::De => german(mail, base, instance),
        Locale::En => english(mail, base, instance),
    }
}

fn german(mail: &Mail, base: &str, instance: &str) -> (String, String) {
    match mail {
        Mail::ConfirmEmail { token } => (
            "Bestätige deine E-Mail-Adresse für Gelabber".to_owned(),
            format!(
                "Hallo,\n\n\
                 mit dieser Adresse wurde auf {instance} ein Gelabber-Konto angelegt. \
                 Öffne diesen Link, um die Adresse zu bestätigen:\n\n\
                 {base}/verify-email#token={token}\n\n\
                 Der Link gilt 24 Stunden und nur einmal.\n\n\
                 Warst du das nicht? Dann ignoriere diese Mail. Ohne Bestätigung \
                 lässt sich das Konto nicht benutzen.\n"
            ),
        ),
        Mail::ResetPassword { token } => (
            "Neues Passwort für Gelabber".to_owned(),
            format!(
                "Hallo,\n\n\
                 für dein Gelabber-Konto auf {instance} wurde ein neues Passwort \
                 angefordert. Hier kannst du es festlegen:\n\n\
                 {base}/reset-password#token={token}\n\n\
                 Der Link gilt eine Stunde und nur einmal. Danach bist du auf \
                 allen Geräten abgemeldet. Eine Anmeldung über einen Anbieter wie \
                 Google bleibt nur, wenn sie zu deiner bestätigten E-Mail-Adresse \
                 gehört.\n\n\
                 Hast du nichts angefordert? Dann ignoriere diese Mail; dein \
                 Passwort bleibt, wie es ist.\n"
            ),
        ),
        Mail::AlreadyRegistered => (
            "Dein Gelabber-Konto".to_owned(),
            format!(
                "Hallo,\n\n\
                 gerade wollte jemand auf {instance} ein Gelabber-Konto mit dieser \
                 Adresse anlegen. Du hast dort schon eins.\n\n\
                 Anmelden: {base}/login\n\
                 Passwort vergessen: {base}/forgot-password\n\n\
                 Warst du das nicht? Dann ignoriere diese Mail; an deinem Konto \
                 hat sich nichts geändert.\n"
            ),
        ),
        Mail::BetaInvitation { link } => (
            "Deine Einladung zu Gelabber".to_owned(),
            format!(
                "Hallo,\n\n\
                 du bist eingeladen, auf {instance} ein Gelabber-Konto anzulegen. \
                 Mit diesem Link kannst du dich registrieren:\n\n\
                 {link}\n\n\
                 Die Einladung gilt für ein Konto.\n\n\
                 Hast du keine Einladung erwartet? Dann ignoriere diese Mail.\n"
            ),
        ),
        Mail::ProviderConnected { provider_name } => (
            format!("{provider_name} ist mit deinem Gelabber-Konto verbunden"),
            format!(
                "Hallo,\n\n\
                 du kannst dich auf {instance} jetzt auch über {provider_name} bei \
                 deinem Gelabber-Konto anmelden.\n\n\
                 Anmeldung verwalten: {base}/settings/security\n\n\
                 Warst du das nicht? Dann melde dich an, trenne {provider_name} unter \
                 Einstellungen → Sicherheit und ändere dein Passwort.\n"
            ),
        ),
        Mail::NewSignIn { client, os, at } => {
            super::account::new_sign_in(Locale::De, base, instance, *client, *os, *at)
        }
        Mail::AccountDeleted { kept_messages } => {
            super::account::account_deleted(Locale::De, instance, *kept_messages)
        }
        Mail::AccountDeletionScheduled { due } => {
            super::account::deletion_scheduled(Locale::De, base, instance, *due)
        }
        Mail::ExportReady { expires_at } => {
            super::account::export_ready(Locale::De, base, instance, *expires_at)
        }
        Mail::RetentionWarning { delete_on } => {
            super::account::retention_warning(Locale::De, base, instance, *delete_on)
        }
        Mail::FeedbackConfirm { link } => super::feedback::confirm(Locale::De, instance, link),
        Mail::FeedbackNotice {
            kind,
            reply,
            sender,
            excerpt,
            link,
        } => super::feedback::notice(Locale::De, instance, *kind, *reply, sender, excerpt, link),
        Mail::FeedbackAnswered => super::feedback::answered(Locale::De, base, instance),
        Mail::FeedbackReply {
            kind,
            sent_on,
            text,
        } => super::feedback::reply(Locale::De, base, instance, *kind, *sent_on, text),
        Mail::ServerTransferred {
            server_id,
            server_name,
            to_you,
        } => super::servers::transferred(
            Locale::De,
            base,
            instance,
            *server_id,
            server_name,
            *to_you,
        ),
        Mail::ReportNotice { count, link } => {
            let (subject, arrived) = if *count == 1 {
                (
                    "Neue Meldung".to_owned(),
                    "ist eine neue Meldung eingegangen".to_owned(),
                )
            } else {
                (
                    format!("{count} neue Meldungen"),
                    format!("sind {count} neue Meldungen eingegangen"),
                )
            };
            (
                subject,
                format!(
                    "Hallo,\n\n\
                     auf {instance} {arrived}.\n\n\
                     Zu den Meldungen:\n\
                     {link}\n\n\
                     Meldungen der nächsten 15 Minuten kommen zusammen in einer Mail. \
                     Abschalten kannst du diese Mails in Betrieb.\n"
                ),
            )
        }
        Mail::ReportHandled { kind, name } => {
            super::reports::handled_mail(Locale::De, base, instance, *kind, name)
        }
        Mail::ServerBlocked {
            server_name,
            notice,
        } => super::measure::render(
            Locale::De,
            super::measure::Kind::Blocked { server_name },
            notice,
            base,
            instance,
        ),
        Mail::ServerDelisted {
            server_name,
            notice,
        } => super::measure::render(
            Locale::De,
            super::measure::Kind::Delisted { server_name },
            notice,
            base,
            instance,
        ),
        Mail::AccountDisabled { notice } => super::measure::render(
            Locale::De,
            super::measure::Kind::Disabled,
            notice,
            base,
            instance,
        ),
        Mail::ConfirmEmailChange { token } => {
            super::email::confirm_change(Locale::De, base, instance, token)
        }
        Mail::EmailInUse => super::email::in_use(Locale::De, base, instance),
        Mail::EmailChanged {
            masked_new,
            contact,
        } => super::email::changed(Locale::De, base, instance, masked_new, contact.as_ref()),
        Mail::TwoFactorDisabled => (
            "Die Anmeldung mit Code ist aus".to_owned(),
            format!(
                "Hallo,\n\n\
                 ein Betreiber von {instance} hat für dein Gelabber-Konto die \
                 Anmeldung mit der Authenticator-App abgeschaltet. Für die \
                 Anmeldung reicht jetzt der erste Schritt, also dein Passwort \
                 oder dein Anbieter. Deine bisherigen Wiederherstellungscodes \
                 gelten nicht mehr.\n\n\
                 Wieder einrichten: {base}/settings/security\n\n\
                 Hast du nicht darum gebeten? Dann ändere dein Passwort und \
                 melde dich bei den Betreibern.\n"
            ),
        ),
        Mail::PasskeyAdded => (
            "Neuer Passkey für dein Gelabber-Konto".to_owned(),
            format!(
                "Hallo,\n\n\
                 für dein Gelabber-Konto auf {instance} wurde ein Passkey \
                 hinzugefügt. Mit ihm kannst du dich jetzt ohne Passwort \
                 anmelden.\n\n\
                 Anmeldung verwalten: {base}/settings/security\n\n\
                 Warst du das nicht? Dann melde dich an, entferne den Passkey \
                 unter Einstellungen → Sicherheit und ändere dein Passwort.\n"
            ),
        ),
    }
}

fn english(mail: &Mail, base: &str, instance: &str) -> (String, String) {
    match mail {
        Mail::ConfirmEmail { token } => (
            "Confirm your email address for Gelabber".to_owned(),
            format!(
                "Hi,\n\n\
                 A Gelabber account was created on {instance} with this address. \
                 Open this link to confirm the address:\n\n\
                 {base}/verify-email#token={token}\n\n\
                 The link is valid for 24 hours and works once.\n\n\
                 Wasn't you? Then ignore this email. Without confirmation the \
                 account cannot be used.\n"
            ),
        ),
        Mail::ResetPassword { token } => (
            "New password for Gelabber".to_owned(),
            format!(
                "Hi,\n\n\
                 Someone asked for a new password for your Gelabber account on \
                 {instance}. You can set it here:\n\n\
                 {base}/reset-password#token={token}\n\n\
                 The link is valid for one hour and works once. Afterwards you are \
                 signed out on all devices. A sign-in through a provider such as \
                 Google stays only if it belongs to your confirmed email address.\n\n\
                 Didn't ask for this? Then ignore this email; your password stays \
                 as it is.\n"
            ),
        ),
        Mail::AlreadyRegistered => (
            "Your Gelabber account".to_owned(),
            format!(
                "Hi,\n\n\
                 Someone just tried to create a Gelabber account on {instance} with \
                 this address. You already have one there.\n\n\
                 Sign in: {base}/login\n\
                 Forgot password: {base}/forgot-password\n\n\
                 Wasn't you? Then ignore this email; nothing about your account \
                 has changed.\n"
            ),
        ),
        Mail::BetaInvitation { link } => (
            "Your invitation to Gelabber".to_owned(),
            format!(
                "Hi,\n\n\
                 You are invited to create a Gelabber account on {instance}. \
                 Use this link to register:\n\n\
                 {link}\n\n\
                 The invitation is good for one account.\n\n\
                 Weren't expecting an invitation? Then ignore this email.\n"
            ),
        ),
        Mail::ProviderConnected { provider_name } => (
            format!("{provider_name} is now connected to your Gelabber account"),
            format!(
                "Hi,\n\n\
                 You can now also sign in to your Gelabber account on {instance} \
                 with {provider_name}.\n\n\
                 Manage sign-in: {base}/settings/security\n\n\
                 Wasn't you? Then sign in, disconnect {provider_name} under \
                 Settings → Security and change your password.\n"
            ),
        ),
        Mail::NewSignIn { client, os, at } => {
            super::account::new_sign_in(Locale::En, base, instance, *client, *os, *at)
        }
        Mail::AccountDeleted { kept_messages } => {
            super::account::account_deleted(Locale::En, instance, *kept_messages)
        }
        Mail::AccountDeletionScheduled { due } => {
            super::account::deletion_scheduled(Locale::En, base, instance, *due)
        }
        Mail::ExportReady { expires_at } => {
            super::account::export_ready(Locale::En, base, instance, *expires_at)
        }
        Mail::RetentionWarning { delete_on } => {
            super::account::retention_warning(Locale::En, base, instance, *delete_on)
        }
        Mail::FeedbackConfirm { link } => super::feedback::confirm(Locale::En, instance, link),
        Mail::FeedbackNotice {
            kind,
            reply,
            sender,
            excerpt,
            link,
        } => super::feedback::notice(Locale::En, instance, *kind, *reply, sender, excerpt, link),
        Mail::FeedbackAnswered => super::feedback::answered(Locale::En, base, instance),
        Mail::FeedbackReply {
            kind,
            sent_on,
            text,
        } => super::feedback::reply(Locale::En, base, instance, *kind, *sent_on, text),
        Mail::ServerTransferred {
            server_id,
            server_name,
            to_you,
        } => super::servers::transferred(
            Locale::En,
            base,
            instance,
            *server_id,
            server_name,
            *to_you,
        ),
        Mail::ReportNotice { count, link } => {
            let (subject, arrived) = if *count == 1 {
                (
                    "New report".to_owned(),
                    "A new report has arrived".to_owned(),
                )
            } else {
                (
                    format!("{count} new reports"),
                    format!("{count} new reports have arrived"),
                )
            };
            (
                subject,
                format!(
                    "Hi,\n\n\
                     {arrived} on {instance}.\n\n\
                     Open the reports:\n\
                     {link}\n\n\
                     Reports of the next 15 minutes come together in one email. \
                     You can turn these emails off in Operations.\n"
                ),
            )
        }
        Mail::ReportHandled { kind, name } => {
            super::reports::handled_mail(Locale::En, base, instance, *kind, name)
        }
        Mail::ServerBlocked {
            server_name,
            notice,
        } => super::measure::render(
            Locale::En,
            super::measure::Kind::Blocked { server_name },
            notice,
            base,
            instance,
        ),
        Mail::ServerDelisted {
            server_name,
            notice,
        } => super::measure::render(
            Locale::En,
            super::measure::Kind::Delisted { server_name },
            notice,
            base,
            instance,
        ),
        Mail::AccountDisabled { notice } => super::measure::render(
            Locale::En,
            super::measure::Kind::Disabled,
            notice,
            base,
            instance,
        ),
        Mail::ConfirmEmailChange { token } => {
            super::email::confirm_change(Locale::En, base, instance, token)
        }
        Mail::EmailInUse => super::email::in_use(Locale::En, base, instance),
        Mail::EmailChanged {
            masked_new,
            contact,
        } => super::email::changed(Locale::En, base, instance, masked_new, contact.as_ref()),
        Mail::TwoFactorDisabled => (
            "Sign-in with a code is off".to_owned(),
            format!(
                "Hi,\n\n\
                 An operator of {instance} turned off sign-in with the \
                 authenticator app for your Gelabber account. The first step, \
                 your password or your provider, is now enough to sign in. Your \
                 recovery codes no longer work.\n\n\
                 Set it up again: {base}/settings/security\n\n\
                 Didn't ask for this? Then change your password and contact the \
                 operators.\n"
            ),
        ),
        Mail::PasskeyAdded => (
            "A new passkey for your Gelabber account".to_owned(),
            format!(
                "Hi,\n\n\
                 A passkey was added to your Gelabber account on {instance}. \
                 It can now sign you in without a password.\n\n\
                 Manage sign-in: {base}/settings/security\n\n\
                 Wasn't you? Then sign in, remove the passkey under \
                 Settings → Security and change your password.\n"
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://chat.example.org";
    /// Not part of [`BASE`]: a body holds it only where its text names
    /// the instance, not by way of a link.
    const INSTANCE: &str = "gelabber.example.net";

    fn mails() -> [Mail; 26] {
        let notice = crate::mail::MeasureNotice {
            reason: "Spam".into(),
            until: None,
            contact: Some(crate::config::OperatorContact::Web(format!(
                "{BASE}/kontakt"
            ))),
            reply_to: None,
        };
        [
            Mail::ConfirmEmail {
                token: "abc".into(),
            },
            Mail::ResetPassword {
                token: "abc".into(),
            },
            Mail::AlreadyRegistered,
            Mail::BetaInvitation {
                link: format!("{BASE}/register?invitation=abc"),
            },
            Mail::ProviderConnected {
                provider_name: "Google".into(),
            },
            Mail::NewSignIn {
                client: crate::auth::device::DeviceClient::Firefox,
                os: crate::auth::device::DeviceOs::Windows,
                at: chrono::Utc::now(),
            },
            Mail::FeedbackConfirm {
                link: format!("{BASE}/api/public/feedback/confirm?token=abc"),
            },
            Mail::FeedbackNotice {
                kind: crate::feedback::Kind::Problem,
                reply: false,
                sender: "Tom (tom@example.org)".into(),
                excerpt: "Es hakt".into(),
                link: format!("{BASE}/operator/feedback?entry=abc"),
            },
            Mail::RetentionWarning {
                delete_on: chrono::NaiveDate::from_ymd_opt(2027, 3, 1).unwrap(),
            },
            Mail::AccountDeletionScheduled {
                due: chrono::Utc::now(),
            },
            Mail::FeedbackAnswered,
            Mail::FeedbackReply {
                kind: crate::feedback::Kind::Idea,
                sent_on: chrono::Utc::now(),
                text: "Danke".into(),
            },
            Mail::ServerTransferred {
                server_id: uuid::Uuid::nil(),
                server_name: "Keller".into(),
                to_you: true,
            },
            Mail::ServerTransferred {
                server_id: uuid::Uuid::nil(),
                server_name: "Keller".into(),
                to_you: false,
            },
            Mail::ReportNotice {
                count: 1,
                link: format!("{BASE}/operator/reports"),
            },
            Mail::ReportNotice {
                count: 3,
                link: format!("{BASE}/operator/reports"),
            },
            Mail::ReportHandled {
                kind: crate::operator::reports::Kind::Server,
                name: "Keller".into(),
            },
            Mail::ReportHandled {
                kind: crate::operator::reports::Kind::Message,
                name: "Tom".into(),
            },
            Mail::ServerBlocked {
                server_name: "Keller".into(),
                notice: notice.clone(),
            },
            Mail::ServerDelisted {
                server_name: "Keller".into(),
                notice: notice.clone(),
            },
            Mail::AccountDisabled { notice },
            Mail::TwoFactorDisabled,
            Mail::ConfirmEmailChange {
                token: "abc".into(),
            },
            Mail::EmailInUse,
            Mail::EmailChanged {
                masked_new: "n•••@example.org".into(),
                contact: Some(crate::config::OperatorContact::Web(format!(
                    "{BASE}/kontakt"
                ))),
            },
            Mail::PasskeyAdded,
        ]
    }

    #[test]
    fn both_languages_carry_the_same_links() {
        for mail in mails() {
            let (de_subject, de_body) = render(Locale::De, &mail, BASE, INSTANCE);
            let (en_subject, en_body) = render(Locale::En, &mail, BASE, INSTANCE);
            assert_ne!(de_subject, en_subject);
            // The reply to a visitor links the form in the mail's language.
            let links = |body: &str| -> Vec<String> {
                body.split_whitespace()
                    .filter(|word| word.starts_with(BASE))
                    .map(|word| word.replace(&format!("{BASE}/de/"), &format!("{BASE}/en/")))
                    .collect()
            };
            assert!(!links(&de_body).is_empty(), "{de_body}");
            assert_eq!(links(&de_body), links(&en_body), "{}", mail.kind());
            assert!(de_body.contains(INSTANCE) && en_body.contains(INSTANCE));
        }
    }

    #[test]
    fn german_texts_are_unchanged() {
        let (subject, body) = render(Locale::De, &mails()[0], BASE, INSTANCE);
        assert_eq!(subject, "Bestätige deine E-Mail-Adresse für Gelabber");
        assert!(body.starts_with(
            "Hallo,\n\nmit dieser Adresse wurde auf gelabber.example.net ein Gelabber-Konto angelegt. "
        ));
        assert!(body.contains("\n\nhttps://chat.example.org/verify-email#token=abc\n\n"));
    }
}
