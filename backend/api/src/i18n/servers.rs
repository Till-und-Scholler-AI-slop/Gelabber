//! A new server's first categories and channels, in its creator's language.
//! After creation they are ordinary data: renaming is up to the server, and
//! nobody else's language changes them. Also the mail about a server an
//! operator handed to another member.

use uuid::Uuid;

use super::Locale;

/// Names for `servers::create_server`: a text category with its first
/// channel and a voice category with its first room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultChannels {
    pub text_category: &'static str,
    pub text_channel: &'static str,
    pub voice_category: &'static str,
    pub voice_channel: &'static str,
}

pub fn default_channels(locale: Locale) -> DefaultChannels {
    match locale {
        Locale::De => DefaultChannels {
            text_category: "Textkanäle",
            text_channel: "allgemein",
            voice_category: "Sprachkanäle",
            voice_channel: "Wohnzimmer",
        },
        Locale::En => DefaultChannels {
            text_category: "Text channels",
            text_channel: "general",
            voice_category: "Voice channels",
            voice_channel: "Living room",
        },
    }
}

/// Subject and body of the mail about a server an operator handed to
/// another member: with `to_you` to the new owner, otherwise to the former
/// one, who stays a member. Both are members, so the server's name is no
/// news to them. `base` is the public URL without a trailing slash.
pub fn transferred(
    locale: Locale,
    base: &str,
    instance: &str,
    server_id: Uuid,
    name: &str,
    to_you: bool,
) -> (String, String) {
    let link = format!("{base}/s/{server_id}");
    match (locale, to_you) {
        (Locale::De, true) => (
            format!("Der Server „{name}“ gehört jetzt dir"),
            format!(
                "Hallo,\n\n\
                 die Betreiber von {instance} haben dir den Server „{name}“ übertragen. \
                 Du bist jetzt sein Eigentümer: Du kannst ihn verwalten, weitergeben \
                 oder löschen.\n\n\
                 {link}\n"
            ),
        ),
        (Locale::De, false) => (
            format!("Der Server „{name}“ hat einen neuen Eigentümer"),
            format!(
                "Hallo,\n\n\
                 die Betreiber von {instance} haben deinen Server „{name}“ einem \
                 anderen Mitglied übertragen. Du bist weiter Mitglied, aber nicht \
                 mehr sein Eigentümer.\n\n\
                 {link}\n"
            ),
        ),
        (Locale::En, true) => (
            format!("The server “{name}” is now yours"),
            format!(
                "Hi,\n\n\
                 The operators of {instance} have transferred the server \
                 “{name}” to you. You are now its owner: you can manage \
                 it, hand it on or delete it.\n\n\
                 {link}\n"
            ),
        ),
        (Locale::En, false) => (
            format!("The server “{name}” has a new owner"),
            format!(
                "Hi,\n\n\
                 The operators of {instance} have transferred your server \
                 “{name}” to another member. You are still a member, \
                 but no longer its owner.\n\n\
                 {link}\n"
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transfer_mail_names_the_server_and_links_to_it() {
        let id = Uuid::nil();
        let base = "https://chat.example.org";
        let link = format!("\n\n{base}/s/{id}\n");
        let (subject, body) = transferred(Locale::De, base, "chat.example.org", id, "Keller", true);
        assert_eq!(subject, "Der Server „Keller“ gehört jetzt dir");
        assert!(
            body.contains("Betreiber von chat.example.org haben dir"),
            "{body}"
        );
        assert!(body.ends_with(&link), "{body}");
        let (subject, body) =
            transferred(Locale::En, base, "chat.example.org", id, "Keller", false);
        assert_eq!(subject, "The server “Keller” has a new owner");
        assert!(body.contains("You are still a member"), "{body}");
        assert!(body.ends_with(&link), "{body}");
    }
}
