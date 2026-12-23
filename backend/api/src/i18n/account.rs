//! Mail about the account's lifecycle (#519), in the recipient's [`Locale`]:
//! the notice when its owner deleted it and when it goes (GEL-291), the
//! notice after an account was deleted, the one when a data export is
//! ready, the warning before an unused account is deleted (GEL-183) and the
//! notice of a sign-in from a new device (GEL-254), plus the export's
//! `README.txt`. Like every account mail, the texts never repeat what someone
//! typed.

use chrono::{DateTime, NaiveDate, Utc};

use super::Locale;
use crate::account::export::ExportOptions;
use crate::auth::device::{DeviceClient, DeviceOs};

/// Subject and body of the mail sent once a deleted account's data is gone.
/// Sent to the address the account had, in the language it had.
/// `kept_messages`: its messages in servers and DMs stayed for the others,
/// without its name (GEL-291).
pub fn account_deleted(locale: Locale, instance: &str, kept_messages: bool) -> (String, String) {
    match locale {
        Locale::De => {
            let removed = if kept_messages {
                "Deine Dateien ohne Nachricht und deine Reaktionen sind entfernt. Deine \
                 Nachrichten bleiben für die anderen lesbar, ohne deinen Namen."
            } else {
                "Deine Nachrichten, Dateien und Reaktionen sind entfernt. In \
                 Direktnachrichten behalten die anderen nur ihre eigenen Nachrichten."
            };
            (
                "Dein Gelabber-Konto wurde gelöscht".to_owned(),
                format!(
                    "Hallo,\n\n\
                     dein Gelabber-Konto auf {instance} ist gelöscht. {removed} Du bist \
                     aus allen Servern ausgetreten.\n\n\
                     Diese Mail ist nur eine Bestätigung; du musst nichts tun.\n"
                ),
            )
        }
        Locale::En => {
            let removed = if kept_messages {
                "Your reactions and the files you never sent have been removed. Your \
                 messages stay readable for the others, without your name."
            } else {
                "Your messages, files and reactions have been removed. In direct \
                 messages, the others keep only their own messages."
            };
            (
                "Your Gelabber account has been deleted".to_owned(),
                format!(
                    "Hi,\n\n\
                     Your Gelabber account on {instance} has been deleted. {removed} You \
                     have left every server.\n\n\
                     This email is only a confirmation; there is nothing you need to do.\n"
                ),
            )
        }
    }
}

/// Subject and body of the mail sent when its owner deleted the account,
/// which goes at `due` unless they sign in and restore it (GEL-291). It
/// links to the sign-in page and carries no token. `base` is the public URL
/// without a trailing slash.
pub fn deletion_scheduled(
    locale: Locale,
    base: &str,
    instance: &str,
    due: DateTime<Utc>,
) -> (String, String) {
    match locale {
        Locale::De => {
            let date = due.format("%d.%m.%Y");
            let at = due.format("%d.%m.%Y, %H:%M UTC");
            (
                format!("Dein Gelabber-Konto wird am {date} gelöscht"),
                format!(
                    "Hallo,\n\n\
                     du hast dein Gelabber-Konto auf {instance} gelöscht. Bis {at} \
                     ist es deaktiviert: niemand sieht dich mehr, und alles bleibt, wie \
                     es war.\n\n\
                     Willst du es behalten? Melde dich an und wähle \
                     „Konto wiederherstellen“:\n\n\
                     {base}/login\n\n\
                     Danach wird das Konto endgültig gelöscht.\n"
                ),
            )
        }
        Locale::En => {
            let date = due.format("%d/%m/%Y");
            let at = due.format("%d/%m/%Y, %H:%M UTC");
            (
                format!("Your Gelabber account will be deleted on {date}"),
                format!(
                    "Hi,\n\n\
                     You deleted your Gelabber account on {instance}. Until {at} it is \
                     deactivated: nobody sees you any more, and everything stays as it \
                     was.\n\n\
                     Want to keep it? Sign in and choose \"Restore account\":\n\n\
                     {base}/login\n\n\
                     After that, the account is deleted for good.\n"
                ),
            )
        }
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

/// One choice of a data export in its README, with the entries it stands
/// for.
struct ReadmePart {
    chosen: bool,
    name: &'static str,
    entries: &'static str,
}

/// `README.txt` at the top of a data export archive: what the request chose
/// with the entries it stands for, and what it left out.
pub fn export_readme(locale: Locale, options: ExportOptions) -> String {
    let (intro, left_out, names_only, outro) = match locale {
        Locale::De => (
            "Gelabber-Datenexport\n\
             \n\
             Dieses Archiv enthält, was du beim Anfordern ausgewählt hast:\n",
            "Nicht ausgewählt und deshalb nicht enthalten:\n",
            "Von den Dateien in deinen Nachrichten und deinem Feedback stehen hier nur die\n\
             Angaben, nicht die Dateien selbst. Ihr Pfad ist deshalb leer (null).\n",
            "Nachrichten anderer Personen sind nicht enthalten. Die JSON-Dateien sind\n\
             UTF-8, alle Zeiten sind UTC (RFC 3339).\n",
        ),
        Locale::En => (
            "Gelabber data export\n\
             \n\
             This archive holds what you chose when you requested it:\n",
            "Not chosen, so not included:\n",
            "The files in your messages and your feedback are only described here; the\n\
             files themselves are not included, so their path is empty (null).\n",
            "Other people's messages are not included. The JSON files are UTF-8, and\n\
             all times are UTC (RFC 3339).\n",
        ),
    };
    let parts = readme_parts(locale, options);
    let mut readme = intro.to_owned();
    for part in parts.iter().filter(|part| part.chosen) {
        readme.push_str(&format!("\n{}\n{}", part.name, part.entries));
    }
    readme.push('\n');
    if parts.iter().any(|part| !part.chosen) {
        readme.push_str(left_out);
        for part in parts.iter().filter(|part| !part.chosen) {
            readme.push_str(&format!("- {}\n", part.name));
        }
        readme.push('\n');
    }
    if !options.files && (options.account || options.messages) {
        readme.push_str(names_only);
        readme.push('\n');
    }
    readme.push_str(outro);
    readme
}

fn readme_parts(locale: Locale, options: ExportOptions) -> [ReadmePart; 4] {
    let [account, messages, files, servers] = match locale {
        Locale::De => [
            (
                "Konto und Profil",
                "\x20 account.json            dein Konto und Profil, deine Einstellungen,\n\
                 \x20                         deine angemeldeten Geräte, deine Server mit\n\
                 \x20                         deinen Rollen dort und den Wochen, in denen\n\
                 \x20                         du aktiv warst, die Inhaltshinweise, die du\n\
                 \x20                         bestätigt hast, und die Einladungen, die du\n\
                 \x20                         erstellt hast\n\
                 \x20 profile/                dein Profilbild und Banner, wenn du welche\n\
                 \x20                         hochgeladen hast, in recent-avatars/ deine\n\
                 \x20                         letzten Profilbilder und in profile/servers/\n\
                 \x20                         Bild und Banner deiner Serverprofile\n\
                 \x20 feedback.json           dein Feedback, Diagnosen dazu und die Antworten darauf\n\
                 \x20 operator_messages.json  die offiziellen Nachrichten der Betreiber an dich\n\
                 \x20 join_requests.json      deine offenen Beitrittsanfragen mit ihrem Text und\n\
                 \x20                         die, die in den letzten 30 Tagen beantwortet\n\
                 \x20                         wurden, wenn es welche gibt\n\
                 \x20 events.json             Events, die du erstellt hast oder bei denen du\n\
                 \x20                         dabei bist, wenn es welche gibt\n",
            ),
            (
                "Nachrichten",
                "\x20 messages/servers/       deine Nachrichten in Serverkanälen und Beiträgen,\n\
                 \x20                         je Server und Kanal oder Beitrag, auch in\n\
                 \x20                         Servern, die du verlassen hast; deine Beiträge\n\
                 \x20                         mit ihrem Titel\n\
                 \x20 messages/dms/           deine Direktnachrichten und Gruppen, je\n\
                 \x20                         Unterhaltung, mit dem Namen der Gruppe und\n\
                 \x20                         ihren Mitgliedern\n\
                 \x20 scheduled_messages.json deine geplanten Nachrichten, wenn du welche hast\n\
                 \x20 reactions.json          deine Reaktionen\n\
                 \x20 poll_votes.json         deine Stimmen in Umfragen\n\
                 \x20 bookmarks.json          welche Nachrichten du dir gespeichert hast\n\
                 \x20 pins.json               welche Nachrichten du angepinnt hast und wann du\n\
                 \x20                         die angepinnten Nachrichten eines Kanals zuletzt\n\
                 \x20                         geöffnet hast\n\
                 \x20 followed_posts.json     welchen Beiträgen in Foren du folgst, wenn du\n\
                 \x20                         welchen folgst\n\
                 \x20 dm_list.json            welche Unterhaltungen du angeheftet oder\n\
                 \x20                         geschlossen hast, wenn du welche hast\n\
                 \x20 missed_calls.json       Anrufe, die du verpasst hast, wenn es welche gibt\n\
                 \x20 whiteboard.json         was du auf Whiteboards gezeichnet und\n\
                 \x20                         geschrieben hast, wenn es etwas gibt\n",
            ),
            (
                "Gesendete Dateien",
                "\x20 files/                  die Dateien, die du gesendet hast\n\
                 \x20 feedback/               die Bilder zu deinem Feedback\n",
            ),
            (
                "Eigene Server",
                "\x20 servers/                je Server, der dir gehört: Kategorien, Kanäle und\n\
                 \x20                         ihr Zugang, Rollen mit Rechten und die\n\
                 \x20                         Servereinstellungen\n",
            ),
        ],
        Locale::En => [
            (
                "Account and profile",
                "\x20 account.json            your account and profile, your settings, your\n\
                 \x20                         signed-in devices, your servers with your roles\n\
                 \x20                         there and the weeks you were active, the\n\
                 \x20                         content notices you confirmed, and the invites\n\
                 \x20                         you created\n\
                 \x20 profile/                your profile picture and banner, if you uploaded\n\
                 \x20                         them, in recent-avatars/ your earlier profile\n\
                 \x20                         pictures, and in profile/servers/ the picture\n\
                 \x20                         and banner of your server profiles\n\
                 \x20 feedback.json           your feedback, its diagnostics and the replies to it\n\
                 \x20 operator_messages.json  the official messages the operators sent you\n\
                 \x20 join_requests.json      your open requests to join a server with their text,\n\
                 \x20                         and those answered in the last 30 days, if there\n\
                 \x20                         are any\n\
                 \x20 events.json             events you created or are going to, if there\n\
                 \x20                         are any\n",
            ),
            (
                "Messages",
                "\x20 messages/servers/       your messages in server channels and posts, per\n\
                 \x20                         server and channel or post, also in servers\n\
                 \x20                         you have left; the posts you opened with their\n\
                 \x20                         title\n\
                 \x20 messages/dms/           your direct messages and groups, per\n\
                 \x20                         conversation, with the group's name and\n\
                 \x20                         members\n\
                 \x20 scheduled_messages.json your scheduled messages, if you have any\n\
                 \x20 reactions.json          your reactions\n\
                 \x20 poll_votes.json         your votes in polls\n\
                 \x20 bookmarks.json          which messages you saved\n\
                 \x20 pins.json               which messages you pinned, and when you last\n\
                 \x20                         opened the pinned messages of a channel\n\
                 \x20 followed_posts.json     which forum posts you follow, if you follow any\n\
                 \x20 dm_list.json            which conversations you pinned or closed, if\n\
                 \x20                         you have any\n\
                 \x20 missed_calls.json       calls you missed, if there are any\n\
                 \x20 whiteboard.json         what you drew and wrote on whiteboards, if\n\
                 \x20                         there is anything\n",
            ),
            (
                "Files you sent",
                "\x20 files/                  the files you sent\n\
                 \x20 feedback/               the images of your feedback\n",
            ),
            (
                "Servers you own",
                "\x20 servers/                per server you own: categories, channels and who\n\
                 \x20                         has access, roles with permissions and the\n\
                 \x20                         server settings\n",
            ),
        ],
    };
    [
        (options.account, account),
        (options.messages, messages),
        (options.files, files),
        (options.servers, servers),
    ]
    .map(|(chosen, (name, entries))| ReadmePart {
        chosen,
        name,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_deleted_names_the_instance_in_both_languages() {
        let (de_subject, de_body) = account_deleted(Locale::De, "chat.example.org", false);
        let (en_subject, en_body) = account_deleted(Locale::En, "chat.example.org", false);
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
    fn account_deleted_says_whether_the_messages_stayed() {
        let (_, kept) = account_deleted(Locale::En, "chat.example.org", true);
        let (_, gone) = account_deleted(Locale::En, "chat.example.org", false);
        assert!(kept.contains("stay readable for the others"), "{kept}");
        assert!(gone.contains("messages, files and reactions"), "{gone}");
        let (_, kept) = account_deleted(Locale::De, "chat.example.org", true);
        assert!(kept.contains("ohne deinen Namen"), "{kept}");
    }

    #[test]
    fn deletion_scheduled_links_to_the_sign_in_with_the_date_in_each_language() {
        let due = DateTime::parse_from_rfc3339("2027-01-01T09:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let base = "https://chat.example.org";
        let (de_subject, de_body) = deletion_scheduled(Locale::De, base, "chat.example.org", due);
        let (en_subject, en_body) = deletion_scheduled(Locale::En, base, "chat.example.org", due);
        assert_eq!(
            de_subject,
            "Dein Gelabber-Konto wird am 01.01.2027 gelöscht"
        );
        assert_eq!(
            en_subject,
            "Your Gelabber account will be deleted on 01/01/2027"
        );
        for body in [&de_body, &en_body] {
            assert!(body.contains("https://chat.example.org/login"), "{body}");
        }
        assert!(de_body.contains("Konto wiederherstellen"), "{de_body}");
        assert!(en_body.contains("Restore account"), "{en_body}");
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
            let readme = export_readme(locale, ExportOptions::default());
            for part in [
                "account.json",
                "profile/",
                "recent-avatars/",
                "messages/servers/",
                "messages/dms/",
                "scheduled_messages.json",
                "reactions.json",
                "poll_votes.json",
                "bookmarks.json",
                "pins.json",
                "files/",
                "feedback.json",
                "feedback/",
                "operator_messages.json",
                "join_requests.json",
                "events.json",
                "servers/ ",
                "RFC 3339",
            ] {
                assert!(readme.contains(part), "{locale:?} {part}");
            }
            assert!(
                readme
                    .lines()
                    .all(|line| !line.starts_with(' ') || line.starts_with("  "))
            );
            assert!(readme.lines().all(|line| line.chars().count() <= 80));
        }
        let readme = |locale| export_readme(locale, ExportOptions::default());
        assert!(readme(Locale::De).starts_with("Gelabber-Datenexport\n\n"));
        assert!(readme(Locale::En).starts_with("Gelabber data export\n\n"));
        assert!(!readme(Locale::De).contains("Nicht ausgewählt"));
        assert!(!readme(Locale::En).contains("Not chosen"));
    }

    #[test]
    fn the_readme_says_what_was_left_out() {
        let options = ExportOptions {
            files: false,
            servers: false,
            ..ExportOptions::default()
        };
        assert!(export_readme(Locale::De, options).contains(
            "\n\nNicht ausgewählt und deshalb nicht enthalten:\n\
                 - Gesendete Dateien\n- Eigene Server\n\n\
                 Von den Dateien in deinen Nachrichten"
        ));
        let english = export_readme(Locale::En, options);
        assert!(
            english.contains(
                "\n\nNot chosen, so not included:\n- Files you sent\n- Servers you own\n\n"
            ),
            "{english}"
        );
        assert!(english.contains("account.json") && english.contains("messages/dms/"));
        assert!(!english.contains(" files/ ") && !english.contains(" servers/ "));
    }
}
