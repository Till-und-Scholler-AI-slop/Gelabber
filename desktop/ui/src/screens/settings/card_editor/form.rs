//! What the profile's page has typed and chosen, and what of it differs from
//! the account.

use gelabber_client::{CardStyle, NameFont, ProfilePatch, RoleColor, User};

use crate::rules::{field_message, validate_name};
use crate::screens::settings::card::{
    BIO_MAX, PRONOUNS_MAX, STATUS_TEXT_MAX, safe_color, validate_text,
};
use crate::screens::shell::status_editor::StatusDraft;
use crate::username;

/// What the page's fields hold, as strings ("" = unset). The pictures are
/// not in it ([`super::Pictures`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Form {
    pub name: String,
    pub username: String,
    pub bio: String,
    pub pronouns: String,
    /// The status with its emoji and end (GEL-111).
    pub status: StatusDraft,
    pub accent_color: String,
    pub banner_color: String,
    pub avatar_decoration: String,
    /// "Effekt", "Kartenrahmen" and "Karte einfärben" (GEL-335).
    pub card: CardStyle,
    /// "Schrift des Namens" and "Farbe des Namens" (GEL-82).
    pub style: gelabber_client::PersonStyle,
}

impl Form {
    pub fn of(u: &User) -> Self {
        Self {
            name: u.name.clone(),
            username: u.username.clone(),
            bio: u.bio.clone().unwrap_or_default(),
            pronouns: u.pronouns.clone().unwrap_or_default(),
            status: StatusDraft::of(u),
            accent_color: u.accent_color.clone().unwrap_or_default(),
            banner_color: u.banner_color.clone().unwrap_or_default(),
            avatar_decoration: u.avatar_decoration.clone().unwrap_or_default(),
            card: u.card.clone(),
            style: u.style.clone(),
        }
    }

    /// Takes over what the account changed from `loaded`, as last shown, to
    /// `saved`, in every field not edited here: a change made elsewhere or
    /// the end of the status is no edit to save (GEL-111).
    pub fn follow(&mut self, loaded: &Self, saved: &Self) {
        fn field<T: PartialEq + Clone>(shown: &mut T, loaded: &T, saved: &T) {
            if shown == loaded {
                shown.clone_from(saved);
            }
        }
        field(&mut self.name, &loaded.name, &saved.name);
        field(&mut self.username, &loaded.username, &saved.username);
        field(&mut self.bio, &loaded.bio, &saved.bio);
        field(&mut self.pronouns, &loaded.pronouns, &saved.pronouns);
        self.status
            .follow(&loaded.status, &saved.status, chrono::Local::now());
        field(
            &mut self.accent_color,
            &loaded.accent_color,
            &saved.accent_color,
        );
        field(
            &mut self.banner_color,
            &loaded.banner_color,
            &saved.banner_color,
        );
        field(
            &mut self.avatar_decoration,
            &loaded.avatar_decoration,
            &saved.avatar_decoration,
        );
        field(
            &mut self.card.profile_effect,
            &loaded.card.profile_effect,
            &saved.card.profile_effect,
        );
        field(
            &mut self.card.card_frame,
            &loaded.card.card_frame,
            &saved.card.card_frame,
        );
        field(
            &mut self.card.card_tinted,
            &loaded.card.card_tinted,
            &saved.card.card_tinted,
        );
        field(&mut self.style, &loaded.style, &saved.style);
    }

    /// `profilePatch`: only the fields that differ, normalised.
    pub fn patch(&self, saved: &User) -> ProfilePatch {
        let norm = |s: &str| s.replace("\r\n", "\n").trim().to_owned();
        let lower = |s: &str| norm(s).to_lowercase();
        let differ =
            |v: String, old: &Option<String>| (v != old.clone().unwrap_or_default()).then_some(v);
        let name = self.name.trim().to_owned();
        let username = username::normalise(&self.username);
        let mut patch = ProfilePatch {
            name: (name != saved.name).then_some(name),
            username: (username != saved.username).then_some(username),
            bio: differ(norm(&self.bio), &saved.bio),
            pronouns: differ(norm(&self.pronouns), &saved.pronouns),
            accent_color: differ(lower(&self.accent_color), &saved.accent_color),
            banner_color: differ(lower(&self.banner_color), &saved.banner_color),
            avatar_decoration: differ(norm(&self.avatar_decoration), &saved.avatar_decoration),
            profile_effect: differ(
                self.card.profile_effect.clone().unwrap_or_default(),
                &saved.card.profile_effect,
            ),
            card_frame: differ(
                self.card.card_frame.clone().unwrap_or_default(),
                &saved.card.card_frame,
            ),
            card_tinted: (self.card.card_tinted != saved.card.card_tinted)
                .then_some(self.card.card_tinted),
            // `""` clears.
            name_font: (self.style.name_font != saved.style.name_font)
                .then(|| self.style.name_font.map_or("", NameFont::name).to_owned()),
            name_color: (self.style.name_color != saved.style.name_color)
                .then(|| self.style.name_color.map_or("", RoleColor::name).to_owned()),
            ..ProfilePatch::default()
        };
        self.status.apply(saved, chrono::Local::now(), &mut patch);
        patch
    }

    pub fn validate(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        for (field, code) in [
            ("name", validate_name(&self.name)),
            ("username", username::validate(&self.username)),
            ("bio", validate_text(&self.bio, BIO_MAX, true)),
            (
                "pronouns",
                validate_text(&self.pronouns, PRONOUNS_MAX, false),
            ),
            (
                "status_text",
                validate_text(&self.status.text, STATUS_TEXT_MAX, false),
            ),
            ("accent_color", color_code(&self.accent_color)),
            ("banner_color", color_code(&self.banner_color)),
        ] {
            if let Some(code) = code {
                out.push((field, field_message(field, code)));
            }
        }
        out
    }
}

fn color_code(raw: &str) -> Option<&'static str> {
    let v = raw.trim();
    (!v.is_empty() && safe_color(Some(v)).is_none()).then_some("invalid")
}
