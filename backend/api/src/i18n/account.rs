//! Mail about the account's lifecycle (#519), in the recipient's [`Locale`]:
//! the notice after an account was deleted, the one when a data export is
//! ready, the warning before an unused account is deleted (GEL-183) and the
//! notice of a sign-in from a new device (GEL-254), plus the export's
//! `README.txt`. Like every account mail, the texts never repeat what someone
//! typed.

use chrono::{DateTime, NaiveDate, Utc};

use super::Locale;
use crate::auth::device::{DeviceClient, DeviceOs};

/// Subject and body of the mail sent once a deleted account's data is gone.
/// Sent to the address the account had, in the language it had.
pub fn account_deleted(locale: Locale, instance: &str) -> (String, String) {
    match locale {
        Locale::De => (
            "Dein Gelabber-Konto wurde gelöscht".to_owned(),
            format!(
                "Hallo,\n\n\
                 dein Gelabber-Konto auf {instance} ist gelöscht. Deine Nachrichten, \
                 Dateien, Direktnachrichten und Reaktionen sind entfernt, und du bist \
                 aus allen Servern ausgetreten.\n\n\
                 Diese Mail ist nur eine Bestätigung; du musst nichts tun.\n"
            ),
        ),
        Locale::En => (
            "Your Gelabber account has been deleted".to_owned(),
            format!(
                "Hi,\n\n\
                 Your Gelabber account on {instance} has been deleted. Your messages, \
                 files, direct messages and reactions have been removed, and you have \
                 left every server.\n\n\
                 This email is only a confirmation; there is nothing you need to do.\n"
            ),
        ),
    }
}

/// Subject and body of the mail sent when a data export is ready. It links
/// to the settings page, where the archive downloads for the signed-in
/// account; it carries no token. `base` is the public URL without a
/// trailing slash.
pub fn export_ready(
    locale: Locale,
    base: &str,
    instance: &str,
    expires_at: DateTime<Utc>,
) -> (String, String) {
    match locale {
        Locale::De => {
            let until = expires_at.format("%d.%m.%Y, %H:%M UTC");
            (
                "Dein Gelabber-Datenexport ist bereit".to_owned(),
                format!(
                    "Hallo,\n\n\
                     dein Datenexport auf {instance} ist fertig. Melde dich an und lade \
                     das Archiv hier herunter:\n\n\
                     {base}/settings/security\n\n\
                     Es steht bis {until} bereit und wird danach gelöscht.\n\n\
                     Hast du keinen Export angefordert? Dann melde dich an und ändere \
                     dein Passwort.\n"
                ),
            )
        }
        Locale::En => {
            let until = expires_at.format("%d/%m/%Y, %H:%M UTC");
            (
                "Your Gelabber data export is ready".to_owned(),
                format!(
                    "Hi,\n\n\
                     Your data export on {instance} is ready. Sign in and download the \
                     archive here:\n\n\
                     {base}/settings/security\n\n\
                     It is available until {until} and is deleted afterwards.\n\n\
                     Didn't ask for an export? Then sign in and change your password.\n"
                ),
            )
        }
    }
}

/// Subject and body of the mail about a sign-in from a device the account
/// did not use before. It links to the settings page, where the device can
/// be signed out and the password changed.
pub fn new_sign_in(
    locale: Locale,
    base: &str,
    instance: &str,
    client: DeviceClient,
    os: DeviceOs,
    at: DateTime<Utc>,
) -> (String, String) {
    let device = device_name(locale, client, os);
    match locale {
        Locale::De => {
            let at = at.format("%d.%m.%Y, %H:%M UTC");
            (
                "Neue Anmeldung bei deinem Gelabber-Konto".to_owned(),
                format!(
                    "Hallo,\n\n\
                     bei deinem Gelabber-Konto auf {instance} hat sich ein neues Gerät \
                     angemeldet:\n\n\
                     {device}\n\
                     {at}\n\n\
                     Warst du das nicht? Dann melde das Gerät unter Einstellungen → \
                     Sicherheit → Angemeldete Geräte ab und ändere dort dein Passwort:\n\n\
                     {base}/settings/security\n\n\
                     Warst du es selbst, musst du nichts tun.\n"
                ),
            )
        }
        Locale::En => {
            let at = at.format("%d/%m/%Y, %H:%M UTC");
            (
                "New sign-in to your Gelabber account".to_owned(),
                format!(
                    "Hi,\n\n\
                     A new device signed in to your Gelabber account on {instance}:\n\n\
                     {device}\n\
                     {at}\n\n\
                     Wasn't you? Then sign out the device under Settings → Security → \
                     Signed-in devices and change your password there:\n\n\
                     {base}/settings/security\n\n\
                     If it was you, there is nothing to do.\n"
                ),
            )
        }
    }
}

/// "Firefox on Windows", "Gelabber for Linux": a device as the clients name
/// it in "Angemeldete Geräte", without its version.
fn device_name(locale: Locale, client: DeviceClient, os: DeviceOs) -> String {
    let name = match client {
        DeviceClient::Desktop => "Gelabber",
        DeviceClient::Firefox => "Firefox",
        DeviceClient::Chrome => "Chrome",
        DeviceClient::Edge => "Edge",
        DeviceClient::Safari => "Safari",
        DeviceClient::Browser => "Browser",
        DeviceClient::Unknown => {
            return match locale {
                Locale::De => "Unbekanntes Gerät",
                Locale::En => "Unknown device",
            }
            .to_owned();
        }
    };
    let os = match os {
        DeviceOs::Linux => "Linux",
        DeviceOs::Windows => "Windows",
        DeviceOs::Macos => "macOS",
        DeviceOs::Android => "Android",
        DeviceOs::Ios => "iOS",
        DeviceOs::Other => return name.to_owned(),
    };
    let on = match (locale, client) {
        (Locale::De, DeviceClient::Desktop) => "für",
        (Locale::De, _) => "unter",
        (Locale::En, DeviceClient::Desktop) => "for",
        (Locale::En, _) => "on",
    };
    format!("{name} {on} {os}")
}

/// Subject and body of the warning that an account nobody used for the
/// retention period is deleted on `delete_on`. It links to the sign-in
/// page; signing in is all it takes to keep the account.
pub fn retention_warning(
    locale: Locale,
    base: &str,
    instance: &str,
    delete_on: NaiveDate,
) -> (String, String) {
    match locale {
        Locale::De => {
            let date = delete_on.format("%d.%m.%Y");
            (
                format!("Dein Gelabber-Konto wird am {date} gelöscht"),
                format!(
                    "Hallo,\n\n\
                     du hast dein Gelabber-Konto auf {instance} lange nicht benutzt. \
                     Dein Konto wird am {date} gelöscht. Melde dich an, um es zu \
                     behalten.\n\n\
                     {base}/login\n\n\
                     Einmal anmelden genügt. Sonst werden mit dem Konto auch deine \
                     Nachrichten, Dateien und Direktnachrichten gelöscht.\n"
                ),
            )
        }
        Locale::En => {
            let date = delete_on.format("%d/%m/%Y");
            (
                format!("Your Gelabber account will be deleted on {date}"),
                format!(
                    "Hi,\n\n\
                     You haven't used your Gelabber account on {instance} for a long \
                     time. Your account will be deleted on {date}. Sign in to keep \
                     it.\n\n\
                     {base}/login\n\n\
                     Signing in once is enough. Otherwise your messages, files and \
                     direct messages are deleted with the account.\n"
                ),
            )
        }
    }
}

/// `README.txt` at the top of a data export archive.
pub fn export_readme(locale: Locale) -> &'static str {
    match locale {
        Locale::De => {
            "Gelabber-Datenexport\n\
             \n\
             Dieses Archiv enthält, was du auf Gelabber geschrieben und hochgeladen hast.\n\
             \n\
             account.json            dein Konto und Profil, deine Einstellungen, angemeldeten\n\
             \x20                       Geräte und Server und die Einladungen, die du erstellt hast\n\
             profile/                dein Profilbild und Banner, wenn du welche hochgeladen hast\n\
             messages/servers/       deine Nachrichten in Serverkanälen, je Server und Kanal,\n\
             \x20                       auch in Servern, die du verlassen hast\n\
             messages/dms/           deine Direktnachrichten, je Unterhaltung\n\
             reactions.json          deine Reaktionen\n\
             files/                  die Dateien, die du gesendet hast\n\
             feedback.json / feedback/\n\
             \x20                       dein Feedback und die Antworten darauf, mit Bildern\n\
             operator_messages.json  die offiziellen Nachrichten der Betreiber an dich\n\
             \n\
             Nachrichten anderer Personen sind nicht enthalten. Die JSON-Dateien sind\n\
             UTF-8, alle Zeiten sind UTC (RFC 3339).\n"
        }
        Locale::En => {
            "Gelabber data export\n\
             \n\
             This archive holds what you wrote and uploaded on Gelabber.\n\
             \n\
             account.json            your account and profile, your settings, signed-in\n\
             \x20                       devices and servers, and the invites you created\n\
             profile/                your profile picture and banner, if you uploaded them\n\
             messages/servers/       your messages in server channels, per server and\n\
             \x20                       channel, also in servers you have left\n\
             messages/dms/           your direct messages, per conversation\n\
             reactions.json          your reactions\n\
             files/                  the files you sent\n\
             feedback.json / feedback/\n\
             \x20                       your feedback and the replies to it, with images\n\
             operator_messages.json  the official messages the operators sent you\n\
             \n\
             Other people's messages are not included. The JSON files are UTF-8, and\n\
             all times are UTC (RFC 3339).\n"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_deleted_names_the_instance_in_both_languages() {
        let (de_subject, de_body) = account_deleted(Locale::De, "chat.example.org");
        let (en_subject, en_body) = account_deleted(Locale::En, "chat.example.org");
        assert_eq!(de_subject, "Dein Gelabber-Konto wurde gelöscht");
        assert_eq!(en_subject, "Your Gelabber account has been deleted");
        assert!(
            de_body.contains("Konto auf chat.example.org ist gelöscht"),
            "{de_body}"
        );
        assert!(
            en_body.contains("account on chat.example.org has been deleted"),
            "{en_body}"
        );
    }

    #[test]
    fn export_ready_links_to_the_settings_with_the_date_in_each_language() {
        let expires = DateTime::parse_from_rfc3339("2026-11-18T14:05:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let base = "https://chat.example.org";
        let (de_subject, de_body) = export_ready(Locale::De, base, "chat.example.org", expires);
        let (en_subject, en_body) = export_ready(Locale::En, base, "chat.example.org", expires);
        assert_eq!(de_subject, "Dein Gelabber-Datenexport ist bereit");
        assert_eq!(en_subject, "Your Gelabber data export is ready");
        for body in [&de_body, &en_body] {
            assert!(
                body.contains("\n\nhttps://chat.example.org/settings/security\n\n"),
                "{body}"
            );
            assert!(body.contains("on chat.example.org") || body.contains("auf chat.example.org"));
            assert!(!body.contains("token"), "{body}");
        }
        assert!(
            de_body.contains("bis 18.11.2026, 14:05 UTC bereit"),
            "{de_body}"
        );
        assert!(
            en_body.contains("until 18/11/2026, 14:05 UTC and"),
            "{en_body}"
        );
    }

    #[test]
    fn new_sign_in_names_the_device_and_what_to_do() {
        let at = DateTime::parse_from_rfc3339("2026-11-18T14:05:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mail = |locale, client, os| {
            new_sign_in(
                locale,
                "https://chat.example.org",
                "chat.example.org",
                client,
                os,
                at,
            )
        };
        let (subject, body) = mail(Locale::En, DeviceClient::Firefox, DeviceOs::Windows);
        assert_eq!(subject, "New sign-in to your Gelabber account");
        for part in [
            "on chat.example.org:\n\nFirefox on Windows\n18/11/2026, 14:05 UTC\n\n",
            "sign out the device under Settings → Security → Signed-in devices",
            "change your password",
            "\n\nhttps://chat.example.org/settings/security\n\n",
        ] {
            assert!(body.contains(part), "{part:?} in {body}");
        }
        let (subject, body) = mail(Locale::De, DeviceClient::Desktop, DeviceOs::Linux);
        assert_eq!(subject, "Neue Anmeldung bei deinem Gelabber-Konto");
        assert!(
            body.contains("\n\nGelabber für Linux\n18.11.2026, 14:05 UTC\n\n"),
            "{body}"
        );
        for (client, os, name) in [
            (DeviceClient::Unknown, DeviceOs::Other, "Unknown device"),
            (DeviceClient::Safari, DeviceOs::Other, "Safari"),
        ] {
            let (_, body) = mail(Locale::En, client, os);
            assert!(body.contains(&format!("\n\n{name}\n18/11")), "{body}");
        }
    }

    #[test]
    fn retention_warning_names_the_date_and_links_to_sign_in() {
        let date = NaiveDate::from_ymd_opt(2027, 3, 1).unwrap();
        let base = "https://chat.example.org";
        let (de_subject, de_body) = retention_warning(Locale::De, base, "chat.example.org", date);
        let (en_subject, en_body) = retention_warning(Locale::En, base, "chat.example.org", date);
        assert_eq!(
            de_subject,
            "Dein Gelabber-Konto wird am 01.03.2027 gelöscht"
        );
        assert_eq!(
            en_subject,
            "Your Gelabber account will be deleted on 01/03/2027"
        );
        assert!(
            de_body.contains(
                "Dein Konto wird am 01.03.2027 gelöscht. Melde dich an, um es zu behalten."
            ),
            "{de_body}"
        );
        assert!(
            en_body.contains("Your account will be deleted on 01/03/2027. Sign in to keep it."),
            "{en_body}"
        );
        for body in [&de_body, &en_body] {
            assert!(
                body.contains("\n\nhttps://chat.example.org/login\n\n"),
                "{body}"
            );
            assert!(!body.contains("token"), "{body}");
        }
    }

    #[test]
    fn the_readme_names_every_part_of_the_archive_in_both_languages() {
        for locale in [Locale::De, Locale::En] {
            let readme = export_readme(locale);
            for part in [
                "account.json",
                "profile/",
                "messages/servers/",
                "messages/dms/",
                "reactions.json",
                "files/",
                "feedback.json",
                "feedback/",
                "operator_messages.json",
                "RFC 3339",
            ] {
                assert!(readme.contains(part), "{locale:?} {part}");
            }
            assert!(
                readme
                    .lines()
                    .all(|line| !line.starts_with(' ') || line.starts_with("  "))
            );
        }
        assert!(export_readme(Locale::De).starts_with("Gelabber-Datenexport\n\n"));
        assert!(export_readme(Locale::En).starts_with("Gelabber data export\n\n"));
    }
}
