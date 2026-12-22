//! The channels and categories a new server starts with, named in each
//! reader's language until someone renames them (GEL-115). Also the mail about
//! a server an operator handed to another member.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::Locale;

/// What a new server starts with (`servers::create_server`). The row keeps
/// the name in its creator's language and the key (`starter_key`, migration
/// 0133); a push names it in its recipient's language and the clients in
/// their reader's (`web/src/servers/starterNames.ts`,
/// `desktop/i18n/src/servers.rs`). A rename clears the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Starter {
    TextChannels,
    General,
    VoiceChannels,
    LivingRoom,
}

impl Starter {
    pub fn name(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::TextChannels, Locale::De) => "Textkanäle",
            (Self::TextChannels, Locale::En) => "Text channels",
            (Self::General, Locale::De) => "allgemein",
            (Self::General, Locale::En) => "general",
            (Self::VoiceChannels, Locale::De) => "Sprachkanäle",
            (Self::VoiceChannels, Locale::En) => "Voice channels",
            (Self::LivingRoom, Locale::De) => "Wohnzimmer",
            (Self::LivingRoom, Locale::En) => "Living room",
        }
    }
}

/// A channel's name as a push says it.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct ChannelName {
    pub name: String,
    pub starter_key: Option<Starter>,
}

impl ChannelName {
    pub fn shown(&self, locale: Locale) -> &str {
        self.starter_key
            .map_or(self.name.as_str(), |starter| starter.name(locale))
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
