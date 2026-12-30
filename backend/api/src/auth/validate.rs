//! Input rules for auth and profile bodies. Every rule yields a field code
//! (`required`, `invalid`, `too_short`, `too_long`, …) that the web client turns
//! into inline copy; the same limits are mirrored in `web/src/auth/rules.ts`.

use std::collections::HashSet;
use std::sync::LazyLock;

use chrono::{DateTime, Utc};

use crate::auth::user::Status;
use crate::error::{ApiError, FieldErrors};

pub const PASSWORD_MIN: usize = 8;
pub const PASSWORD_MAX: usize = 128;
pub const NAME_MAX: usize = 64;
pub const USERNAME_MIN: usize = 2;
pub const USERNAME_MAX: usize = 32;
pub const EMAIL_MAX: usize = 254;
pub const AVATAR_URL_MAX: usize = 2048;
pub const BIO_MAX: usize = 300;
pub const PRONOUNS_MAX: usize = 40;
pub const STATUS_TEXT_MAX: usize = 80;
/// How far ahead a status may end. The longest end the clients offer is
/// three days; a week leaves room for any clock and time zone.
pub const STATUS_UNTIL_MAX: chrono::TimeDelta = chrono::TimeDelta::days(7);
/// Drawn by the client in CSS; no images, nothing to upload. The database
/// check `users_avatar_decoration_known` (migration 0013) lists the same
/// names, so a new one needs a migration as well.
pub const AVATAR_DECORATIONS: [&str; 4] = ["ring", "glow", "rainbow", "stars"];
/// What plays on an opened profile card, and what frames it (GEL-335):
/// drawn by the clients in the accent colour. The database checks
/// `users_profile_effect_known` and `users_card_frame_known` (migration
/// 0129) list the same names.
pub const PROFILE_EFFECTS: [&str; 3] = ["shimmer", "stars", "confetti"];
pub const CARD_FRAMES: [&str; 3] = ["line", "double", "gradient"];
/// Faces of the Inter font both clients bundle (GEL-82). The database check
/// `users_name_font_known` (migration 0124) lists the same names.
pub const NAME_FONTS: [&str; 3] = ["italic", "bold", "light"];

/// Trims and lower-cases; accepts the pragmatic `local@domain.tld` shape.
pub fn email(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    let value = raw.trim().to_lowercase();
    if value.is_empty() {
        errors.insert("email", "required");
        return None;
    }
    if value.chars().count() > EMAIL_MAX {
        errors.insert("email", "too_long");
        return None;
    }
    let ok = match value.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !value.chars().any(|c| c.is_whitespace() || c.is_control())
                && value.matches('@').count() == 1
        }
        None => false,
    };
    if !ok {
        errors.insert("email", "invalid");
        return None;
    }
    Some(value)
}

/// The domain of a bot's address, `bot-<id>@bot.invalid` (GEL-292), which
/// only keeps `users.email` filled: no mail reaches it (RFC 2606).
pub const BOT_EMAIL_DOMAIN: &str = "bot.invalid";

/// [`email`] for an address about to be stored (registration): it must also
/// be one bare address as the mailer reads it, and is stored with the ASCII
/// (IDNA) form of its domain. Display names (`a<x@y>`), quoted local parts
/// (`"x"@y`, the same mailbox as `x@y`) and other spellings of a domain
/// (`bücher.de` / `xn--bcher-kva.de`, fullwidth letters, `%61`) would give one
/// inbox any number of accounts and per-address mail budgets. Sign-in keeps
/// the lenient [`email`], so older accounts stay reachable. The addresses of
/// bots ([`BOT_EMAIL_DOMAIN`]) are nobody's to register.
pub fn new_email(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    let value = email(raw, errors)?;
    let bare = !value.contains('"')
        && value
            .parse::<lettre::Address>()
            .is_ok_and(|address| AsRef::<str>::as_ref(&address) == value);
    // The URL parser percent-decodes a domain (`ex%61mple.org`), and one
    // without an ASCII form would be stored as typed.
    let domain = value.rsplit_once('@').map_or("", |(_, domain)| domain);
    let ascii = ascii_domain(&value);
    if !bare
        || domain == BOT_EMAIL_DOMAIN
        || domain.contains('%')
        || (!domain.is_ascii() && ascii.is_none())
    {
        errors.insert("email", "invalid");
        return None;
    }
    Some(ascii.unwrap_or(value))
}

/// The form an address is counted under (failed guesses, mail budgets):
/// lower case, domain in ASCII. A stored address may predate both rules.
pub fn canonical(value: &str) -> String {
    let lower = value.to_lowercase();
    ascii_domain(&lower).unwrap_or(lower)
}

/// How an address shows where it is not asked for in full (GEL-273): its
/// first character, `•••`, and the domain, `l•••@example.test`. The web
/// client and the app mask by the same rule.
pub fn masked_email(email: &str) -> String {
    match email.rsplit_once('@') {
        Some((local, domain)) => match local.chars().next() {
            Some(first) => format!("{first}•••@{domain}"),
            None => "•••".to_owned(),
        },
        None => "•••".to_owned(),
    }
}

/// `value` with its domain in ASCII (IDNA) form, if that differs from how
/// it was typed. Sign-in and reset look an address up both ways, since
/// registration stores the ASCII form.
pub fn ascii_domain(value: &str) -> Option<String> {
    let (local, domain) = value.rsplit_once('@')?;
    match url::Host::parse(domain) {
        Ok(url::Host::Domain(ascii)) if ascii != domain => Some(format!("{local}@{ascii}")),
        _ => None,
    }
}

/// The most common passwords (GEL-251), in lower case. The list ships with
/// the code: `backend/shared/data/common-passwords/README.md`.
static COMMON_PASSWORDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    include_str!("../../../shared/data/common-passwords/xato-net-10-million-passwords-10000.txt")
        .lines()
        .map(str::to_lowercase)
        .collect()
});

/// A new password. Length is measured in characters. No composition rules:
/// length is what Argon2id needs; everything else pushes users towards worse
/// passwords. One of the most common passwords, in any case, is
/// `too_common`: the first a guesser tries.
pub fn password(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    let count = raw.chars().count();
    if count == 0 {
        errors.insert("password", "required");
        return None;
    }
    if count < PASSWORD_MIN {
        errors.insert("password", "too_short");
        return None;
    }
    if count > PASSWORD_MAX {
        errors.insert("password", "too_long");
        return None;
    }
    if COMMON_PASSWORDS.contains(&raw.to_lowercase()) {
        errors.insert("password", "too_common");
        return None;
    }
    Some(raw.to_owned())
}

/// What a new account agreed to (GEL-251), stored as the moment it did
/// (`users.terms_accepted_at`, `users.age_confirmed_at`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consent {
    /// The client showed "By creating an account you accept the Terms and
    /// the Privacy policy": the instance published either.
    pub terms: bool,
    /// The person confirmed the instance's minimum age.
    pub age: bool,
}

/// A registration's `accept_terms` and `age_confirmed`. With `min_age`
/// (`API_MIN_AGE`) set, an unconfirmed age is `required`.
pub fn consent(
    accept_terms: bool,
    age_confirmed: bool,
    min_age: Option<u8>,
    errors: &mut FieldErrors,
) -> Consent {
    if min_age.is_some() && !age_confirmed {
        errors.insert("age_confirmed", "required");
    }
    Consent {
        terms: accept_terms,
        age: min_age.is_some() && age_confirmed,
    }
}

pub fn name(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    name_within(raw, NAME_MAX, errors)
}

/// A `name` field: trimmed, 1 to `max` characters, no control characters.
pub(crate) fn name_within(raw: &str, max: usize, errors: &mut FieldErrors) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        errors.insert("name", "required");
        return None;
    }
    if value.chars().count() > max {
        errors.insert("name", "too_long");
        return None;
    }
    if value.chars().any(char::is_control) {
        errors.insert("name", "invalid");
        return None;
    }
    Some(value.to_owned())
}

/// An account's display name: [`name`], and not one that ends with
/// "(Operator)", the name of the operators' conversation (GEL-191), in any
/// case and with any spacing: `reserved`. `current`, the account's name, is
/// kept as it is, so a profile saved with an older such name still saves.
pub fn display_name(raw: &str, current: Option<&str>, errors: &mut FieldErrors) -> Option<String> {
    let value = name(raw, errors)?;
    if current != Some(value.as_str()) && reserved_name(&value) {
        errors.insert("name", "reserved");
        return None;
    }
    Some(value)
}

/// Whether `name` ends with "(Operator)", read without case, whitespace and
/// invisible characters (soft hyphen, zero-width space, joiners, BOM).
fn reserved_name(name: &str) -> bool {
    let folded: String = name
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
        })
        .flat_map(char::to_lowercase)
        .collect();
    folded.ends_with("(operator)")
}

/// A username (GEL-269): [`USERNAME_MIN`] to [`USERNAME_MAX`] of a–z, 0–9, `_`
/// and `.`, no two dots in a row (`users_username_format`, migration 0090).
/// Capitals are taken as lower case, so no two usernames differ in case alone.
pub fn username(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    let value = raw.trim().to_ascii_lowercase();
    let count = value.chars().count();
    let code = if count == 0 {
        "required"
    } else if count > USERNAME_MAX {
        "too_long"
    } else if value.contains("..")
        || !value
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.'))
    {
        "invalid"
    } else if count < USERNAME_MIN {
        "too_short"
    } else {
        return Some(value);
    };
    errors.insert("username", code);
    None
}

/// `None` (empty string) clears the avatar; otherwise an absolute `https://`
/// URL — plain `http://` would be mixed content once the app sits behind
/// TLS — or an uploaded avatar's own path (`crate::avatars`), which the
/// profile form sends back unchanged with every save.
pub fn avatar_url(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    let value = raw.trim();
    if value.is_empty() {
        return Some(None);
    }
    if crate::avatars::UploadedAvatar::parse(value).is_some() {
        return Some(Some(value.to_owned()));
    }
    if value.chars().count() > AVATAR_URL_MAX {
        errors.insert("avatar_url", "too_long");
        return None;
    }
    const SCHEME: &str = "https://";
    let has_host = value.len() > SCHEME.len()
        && value
            .get(..SCHEME.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(SCHEME))
        && !value[SCHEME.len()..].starts_with(['/', '.', '?', '#']);
    if !has_host || value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        errors.insert("avatar_url", "invalid");
        return None;
    }
    Some(Some(value.to_owned()))
}

/// Optional free text: trimmed; empty clears (`Some(None)`). Line breaks
/// only where `multiline`, and then as plain `\n`.
fn optional_text(
    field: &'static str,
    raw: &str,
    max: usize,
    multiline: bool,
    errors: &mut FieldErrors,
) -> Option<Option<String>> {
    let normalised = raw.replace("\r\n", "\n");
    let value = normalised.trim();
    if value.is_empty() {
        return Some(None);
    }
    if value.chars().count() > max {
        errors.insert(field, "too_long");
        return None;
    }
    if value
        .chars()
        .any(|c| (c.is_control() && !(multiline && c == '\n')) || is_bidi_control(c))
    {
        errors.insert(field, "invalid");
        return None;
    }
    Some(Some(value.to_owned()))
}

/// Required free text: [`optional_text`], with empty `required`.
pub fn required_text(
    field: &'static str,
    raw: &str,
    max: usize,
    multiline: bool,
    errors: &mut FieldErrors,
) -> Option<String> {
    optional_text(field, raw, max, multiline, errors)?.or_else(|| {
        errors.insert(field, "required");
        None
    })
}

/// Explicit bidi embeddings, overrides and isolates (U+202A-U+202E,
/// U+2066-U+2069). Shown inline next to names in the member list, an
/// unterminated override could reorder the text after it. Marks (LRM, RLM,
/// ALM) and zero-width characters stay: right-to-left text and emoji
/// sequences (ZWJ) need them, and they cannot reorder anything.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

pub fn bio(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    optional_text("bio", raw, BIO_MAX, true, errors)
}

pub fn pronouns(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    optional_text("pronouns", raw, PRONOUNS_MAX, false, errors)
}

pub fn status_text(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    optional_text("status_text", raw, STATUS_TEXT_MAX, false, errors)
}

/// The status of `PATCH /api/me` as one unit (GEL-111): a missing field
/// counts as empty, so a body with only `status_text` clears the emoji and
/// the end. Without text and emoji the status has no end either, and the end
/// sent is not looked at.
pub fn status(
    text: Option<&str>,
    emoji: Option<&str>,
    until: Option<&str>,
    now: DateTime<Utc>,
    errors: &mut FieldErrors,
) -> Option<Status> {
    let text = status_text(text.unwrap_or_default(), errors);
    let emoji = status_emoji(emoji.unwrap_or_default(), errors);
    if text == Some(None) && emoji == Some(None) {
        return Some(Status::default());
    }
    let until = match until {
        Some(raw) => status_until(raw, now, errors).map(Some),
        None => Some(None),
    };
    Some(Status {
        text: text?,
        emoji: emoji?,
        until: until?,
    })
}

/// One standard Unicode emoji, stored in the form reactions use; empty
/// clears.
fn status_emoji(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    let value = raw.trim();
    if value.is_empty() {
        return Some(None);
    }
    match crate::messages::reactions::canonical(value) {
        Some(emoji) => Some(Some(emoji.to_owned())),
        None => {
            errors.insert("status_emoji", "invalid");
            None
        }
    }
}

/// An RFC 3339 time after `now` and at most [`STATUS_UNTIL_MAX`] later.
fn status_until(raw: &str, now: DateTime<Utc>, errors: &mut FieldErrors) -> Option<DateTime<Utc>> {
    let until = DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|until| until.to_utc())
        .filter(|until| *until > now && *until <= now + STATUS_UNTIL_MAX);
    if until.is_none() {
        errors.insert("status_until", "invalid");
    }
    until
}

/// `#rrggbb` in any case, stored lower-case; empty clears. No names, no
/// alpha: the value goes into inline styles and must stay a plain color.
pub fn color(field: &'static str, raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    let value = raw.trim();
    if value.is_empty() {
        return Some(None);
    }
    let ok = value.len() == 7
        && value.starts_with('#')
        && value[1..].chars().all(|c| c.is_ascii_hexdigit());
    if !ok {
        errors.insert(field, "invalid");
        return None;
    }
    Some(Some(value.to_ascii_lowercase()))
}

pub fn avatar_decoration(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    one_of("avatar_decoration", &AVATAR_DECORATIONS, raw, errors)
}

/// The effect on a person's profile card (GEL-335): one of
/// [`PROFILE_EFFECTS`]; empty clears.
pub fn profile_effect(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    one_of("profile_effect", &PROFILE_EFFECTS, raw, errors)
}

/// The frame of a person's profile card (GEL-335): one of [`CARD_FRAMES`];
/// empty clears.
pub fn card_frame(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    one_of("card_frame", &CARD_FRAMES, raw, errors)
}

/// A person's name font (GEL-82): one of [`NAME_FONTS`]; empty clears.
pub fn name_font(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    one_of("name_font", &NAME_FONTS, raw, errors)
}

/// A person's name colour (GEL-82): one of the role palette's colours;
/// empty clears.
pub fn name_color(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    one_of(
        "name_color",
        &crate::servers::validate::PALETTE,
        raw,
        errors,
    )
}

fn one_of(
    field: &'static str,
    names: &[&str],
    raw: &str,
    errors: &mut FieldErrors,
) -> Option<Option<String>> {
    let value = raw.trim();
    if value.is_empty() {
        return Some(None);
    }
    if !names.contains(&value) {
        errors.insert(field, "invalid");
        return None;
    }
    Some(Some(value.to_owned()))
}

/// Text a person typed: no control characters but line breaks and tabs.
/// Postgres refuses NUL, which would otherwise answer 500.
pub fn has_control(text: &str) -> bool {
    text.chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

pub fn finish(errors: FieldErrors) -> Result<(), ApiError> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ApiError::Validation(errors))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run<T>(f: impl FnOnce(&mut FieldErrors) -> Option<T>) -> (Option<T>, FieldErrors) {
        let mut errors = FieldErrors::new();
        let value = f(&mut errors);
        (value, errors)
    }

    #[test]
    fn email_normalises_and_validates() {
        let (value, errors) = run(|e| email("  Ada@Example.COM ", e));
        assert_eq!(value.as_deref(), Some("ada@example.com"));
        assert!(errors.is_empty());

        for (raw, code) in [
            ("", "required"),
            ("   ", "required"),
            ("nope", "invalid"),
            ("@example.com", "invalid"),
            ("ada@", "invalid"),
            ("ada@localhost", "invalid"),
            ("ada@@example.com", "invalid"),
            ("a da@example.com", "invalid"),
        ] {
            let (value, errors) = run(|e| email(raw, e));
            assert!(value.is_none(), "{raw:?}");
            assert_eq!(errors.get("email"), Some(&code), "{raw:?}");
        }

        let long = format!("{}@example.com", "a".repeat(EMAIL_MAX));
        let (_, errors) = run(|e| email(&long, e));
        assert_eq!(errors.get("email"), Some(&"too_long"));
    }

    #[test]
    fn a_masked_address_keeps_its_first_character_and_its_domain() {
        assert_eq!(masked_email("lena@example.test"), "l•••@example.test");
        assert_eq!(masked_email("n@example.test"), "n•••@example.test");
        assert_eq!(masked_email("ölaf@bücher.de"), "ö•••@bücher.de");
        // The domain starts after the last `@`.
        assert_eq!(masked_email("\"a@b\"@example.test"), "\"•••@example.test");
        for nothing_to_show in ["", "@example.test", "lena"] {
            assert_eq!(masked_email(nothing_to_show), "•••", "{nothing_to_show:?}");
        }
    }

    #[test]
    fn usernames_are_lower_case_and_plain() {
        for (raw, stored) in [
            ("lena", "lena"),
            (" Lena.M_87 ", "lena.m_87"),
            ("ab", "ab"),
            ("a.b.c", "a.b.c"),
        ] {
            let (value, errors) = run(|e| username(raw, e));
            assert_eq!(value.as_deref(), Some(stored));
            assert!(errors.is_empty());
        }
        let long = "a".repeat(USERNAME_MAX + 1);
        for (raw, code) in [
            ("  ", "required"),
            ("a", "too_short"),
            (long.as_str(), "too_long"),
            ("le..na", "invalid"),
            ("le na", "invalid"),
            ("@lena", "invalid"),
            ("lenä", "invalid"),
            ("le-na", "invalid"),
        ] {
            let (value, errors) = run(|e| username(raw, e));
            assert!(value.is_none(), "{raw:?}");
            assert_eq!(errors.get("username"), Some(&code), "{raw:?}");
        }
    }

    #[test]
    fn a_new_address_is_one_bare_mailbox() {
        assert_eq!(
            run(|e| new_email(" Ada.Lovelace+chat@Example.org ", e))
                .0
                .as_deref(),
            Some("ada.lovelace+chat@example.org")
        );
        // Sign-in takes these; each would be another account, and another
        // limiter key, for the inbox of victim@example.org.
        for raw in [
            "a<victim@example.org>",
            "<victim@example.org>",
            "\"victim\"@example.org",
            "\"a b\"@example.org",
            "victim(comment)@example.org",
            "victim@example.org,other@example.org",
        ] {
            let (value, errors) = run(|e| new_email(raw, e));
            assert!(value.is_none(), "{raw:?}");
            assert_eq!(errors.get("email"), Some(&"invalid"), "{raw:?}");
        }
        assert!(run(|e| email("a<victim@example.org>", e)).0.is_some());
        assert_eq!(run(|e| new_email("", e)).1.get("email"), Some(&"required"));
    }

    #[test]
    fn a_new_address_keeps_its_domain_in_ascii_form() {
        for (raw, stored) in [
            ("victim@bücher.de", "victim@xn--bcher-kva.de"),
            ("victim@xn--bcher-kva.de", "victim@xn--bcher-kva.de"),
            ("victim@ｅｘａｍｐｌｅ.org", "victim@example.org"),
            ("victim@EXAMPLE.org", "victim@example.org"),
        ] {
            assert_eq!(
                run(|e| new_email(raw, e)).0.as_deref(),
                Some(stored),
                "{raw}"
            );
        }
        assert_eq!(
            ascii_domain("victim@ｅｘａｍｐｌｅ.org").as_deref(),
            Some("victim@example.org")
        );
        assert_eq!(ascii_domain("victim@example.org"), None);
    }

    #[test]
    fn a_new_address_needs_a_domain_idna_accepts_as_typed() {
        // `%61` is decoded to `a` by the URL parser: another spelling of
        // example.org. The others have no ASCII form, so they would be
        // stored as typed.
        for raw in [
            "victim@ex%61mple.org",
            "victim@%65xample.org",
            "victim@b\u{00fc}cher\u{0378}.de",
            "victim@\u{2488}example.org",
            "victim@xn--b\u{00fc}cher.de",
        ] {
            let (value, errors) = run(|e| new_email(raw, e));
            assert!(value.is_none(), "{raw:?} gave {value:?}");
            assert_eq!(errors.get("email"), Some(&"invalid"), "{raw:?}");
        }
        // Sign-in stays lenient.
        assert!(run(|e| email("victim@ex%61mple.org", e)).0.is_some());
    }

    #[test]
    fn password_checks_length_in_chars() {
        assert!(run(|e| password("k8#vq2mz", e)).0.is_some());
        assert!(run(|e| password("pässwörd", e)).0.is_some());
        assert_eq!(
            run(|e| password("", e)).1.get("password"),
            Some(&"required")
        );
        assert_eq!(
            run(|e| password("1234567", e)).1.get("password"),
            Some(&"too_short")
        );
        assert_eq!(
            run(|e| password(&"x".repeat(PASSWORD_MAX + 1), e))
                .1
                .get("password"),
            Some(&"too_long")
        );
    }

    #[test]
    fn common_passwords_are_refused_in_any_case() {
        for raw in ["12345678", "password", "PassWord1", "qwertyuiop"] {
            let (value, errors) = run(|e| password(raw, e));
            assert!(value.is_none(), "{raw:?}");
            assert_eq!(errors.get("password"), Some(&"too_common"), "{raw:?}");
        }
        assert!(run(|e| password("lindwurm-am-teich", e)).0.is_some());
    }

    #[test]
    fn the_minimum_age_must_be_confirmed() {
        let (given, errors) = run(|e| Some(consent(true, true, Some(16), e)));
        let both = Consent {
            terms: true,
            age: true,
        };
        assert_eq!(given, Some(both));
        assert!(errors.is_empty());

        let (_, errors) = run(|e| Some(consent(true, false, Some(16), e)));
        assert_eq!(errors.get("age_confirmed"), Some(&"required"));

        // Without a minimum age nothing is asked, and nothing is recorded.
        let (given, errors) = run(|e| Some(consent(false, true, None, e)));
        let neither = Consent {
            terms: false,
            age: false,
        };
        assert_eq!(given, Some(neither));
        assert!(errors.is_empty());
    }

    #[test]
    fn name_trims_and_rejects_control_chars() {
        assert_eq!(run(|e| name("  Ada ", e)).0.as_deref(), Some("Ada"));
        assert_eq!(run(|e| name("   ", e)).1.get("name"), Some(&"required"));
        assert_eq!(run(|e| name("a\nb", e)).1.get("name"), Some(&"invalid"));
        assert_eq!(
            run(|e| name(&"x".repeat(NAME_MAX + 1), e)).1.get("name"),
            Some(&"too_long")
        );
    }

    #[test]
    fn display_names_cannot_pass_for_the_operators() {
        for raw in [
            "Gelabber (Operator)",
            "  chat.example.org (operator) ",
            "X(OPERATOR)",
            "X \u{3000}( Operator )",
            "X (Operator)\u{200b}",
        ] {
            assert_eq!(
                run(|e| display_name(raw, None, e)).1.get("name"),
                Some(&"reserved"),
                "{raw:?}"
            );
        }
        for raw in ["Operator", "(Operator) Ada", "Ada (Operatorin)", "Ada"] {
            assert!(run(|e| display_name(raw, None, e)).1.is_empty(), "{raw:?}");
        }
        // An account that has such a name already keeps it.
        let kept = run(|e| display_name("Ada (Operator)", Some("Ada (Operator)"), e));
        assert_eq!(kept.0.as_deref(), Some("Ada (Operator)"));
        assert!(kept.1.is_empty());
        // The usual errors come first.
        assert_eq!(
            run(|e| display_name("  ", None, e)).1.get("name"),
            Some(&"required")
        );
    }

    #[test]
    fn avatar_url_accepts_https_only_or_clears() {
        assert_eq!(run(|e| avatar_url("", e)).0, Some(None));
        assert_eq!(
            run(|e| avatar_url("https://cdn.example/a.png", e)).0,
            Some(Some("https://cdn.example/a.png".to_owned()))
        );
        assert_eq!(
            run(|e| avatar_url("HTTPS://cdn.example/a.png", e)).0,
            Some(Some("HTTPS://cdn.example/a.png".to_owned()))
        );
        for raw in [
            "aaaaaaaéx",
            "🦀🦀🦀",
            "javascript:alert(1)",
            "ftp://x/y",
            "https://",
            "https:///etc",
            "https://a b",
            "http://cdn.example/a.png",
            "http://a b",
        ] {
            let (value, errors) = run(|e| avatar_url(raw, e));
            assert!(value.is_none(), "{raw:?}");
            assert_eq!(errors.get("avatar_url"), Some(&"invalid"), "{raw:?}");
        }
    }

    #[test]
    fn profile_texts_trim_clear_and_limit() {
        assert_eq!(
            run(|e| pronouns("  sie/ihr ", e)).0,
            Some(Some("sie/ihr".into()))
        );
        assert_eq!(run(|e| status_text("   ", e)).0, Some(None));
        assert_eq!(run(|e| bio("", e)).0, Some(None));
        assert_eq!(
            run(|e| bio(" Hallo\r\nWelt ", e)).0,
            Some(Some("Hallo\nWelt".into()))
        );
        assert_eq!(
            run(|e| status_text("a\nb", e)).1.get("status_text"),
            Some(&"invalid")
        );
        assert_eq!(run(|e| bio("a\tb", e)).1.get("bio"), Some(&"invalid"));
        assert_eq!(run(|e| bio("a\u{85}b", e)).1.get("bio"), Some(&"invalid"));
        for bidi in ['\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}'] {
            let raw = format!("a{bidi}b");
            assert_eq!(
                run(|e| status_text(&raw, e)).1.get("status_text"),
                Some(&"invalid"),
                "{bidi:?}"
            );
            assert_eq!(
                run(|e| pronouns(&raw, e)).1.get("pronouns"),
                Some(&"invalid")
            );
            assert_eq!(run(|e| bio(&raw, e)).1.get("bio"), Some(&"invalid"));
        }
        // Marks, ZWJ emoji and zero-width spaces are fine.
        for fine in [
            "\u{5e9}\u{200f}!",
            "\u{1f469}\u{200d}\u{1f4bb}",
            "a\u{200b}b",
        ] {
            assert_eq!(
                run(|e| status_text(fine, e)).0,
                Some(Some(fine.into())),
                "{fine:?}"
            );
        }
        assert!(run(|e| bio(&"ä".repeat(BIO_MAX), e)).0.is_some());
        assert_eq!(
            run(|e| bio(&"x".repeat(BIO_MAX + 1), e)).1.get("bio"),
            Some(&"too_long")
        );
        assert_eq!(
            run(|e| pronouns(&"x".repeat(PRONOUNS_MAX + 1), e))
                .1
                .get("pronouns"),
            Some(&"too_long")
        );
        assert_eq!(
            run(|e| status_text(&"x".repeat(STATUS_TEXT_MAX + 1), e))
                .1
                .get("status_text"),
            Some(&"too_long")
        );
    }

    #[test]
    fn the_status_is_one_unit() {
        let now = Utc::now();
        let later = now + chrono::TimeDelta::hours(1);
        let status_of =
            |text, emoji, until: Option<&str>| run(|e| status(text, emoji, until, now, e));

        let (value, errors) = status_of(Some(" Im Zug "), Some("❤"), Some(&later.to_rfc3339()));
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            value,
            Some(Status {
                text: Some("Im Zug".into()),
                // Stored in the form reactions use.
                emoji: Some("❤️".into()),
                until: Some(later),
            })
        );
        // An emoji without text, and a status that never ends.
        assert_eq!(
            status_of(None, Some("🌴"), None).0,
            Some(Status {
                emoji: Some("🌴".into()),
                ..Status::default()
            })
        );
        // A body with only the text clears emoji and end.
        assert_eq!(
            status_of(Some("Im Zug"), None, None).0,
            Some(Status {
                text: Some("Im Zug".into()),
                ..Status::default()
            })
        );
        // Without text and emoji there is no end, whatever was sent.
        for until in [None, Some("morgen"), Some(&*later.to_rfc3339())] {
            let (value, errors) = status_of(Some(" "), Some(""), until);
            assert_eq!(value, Some(Status::default()), "{until:?}");
            assert!(errors.is_empty(), "{errors:?}");
        }
    }

    #[test]
    fn the_status_emoji_is_one_standard_emoji() {
        let now = Utc::now();
        for fine in ["👍🏽", "👩‍💻", "🇩🇪"] {
            let (value, errors) = run(|e| status(None, Some(fine), None, now, e));
            assert_eq!(value.unwrap().emoji.as_deref(), Some(fine));
            assert!(errors.is_empty(), "{fine:?}");
        }
        for bad in [
            "x",
            "😀😀",
            ":party:",
            "<:party:0190f7a2-0000-7000-8000-00000000000a>",
        ] {
            let (value, errors) = run(|e| status(Some("Hallo"), Some(bad), None, now, e));
            assert!(value.is_none(), "{bad:?}");
            assert_eq!(errors.get("status_emoji"), Some(&"invalid"), "{bad:?}");
        }
    }

    #[test]
    fn the_status_ends_within_a_week() {
        let now = Utc::now();
        let end = |until: chrono::DateTime<Utc>| until.to_rfc3339();
        let at = |raw: &str| run(|e| status(Some("Weg"), None, Some(raw), now, e));
        let week = now + STATUS_UNTIL_MAX;
        assert_eq!(at(&end(week)).0.unwrap().until, Some(week));
        // Another offset is the same time.
        let local = week.with_timezone(&chrono::FixedOffset::east_opt(3600).unwrap());
        assert_eq!(at(&local.to_rfc3339()).0.unwrap().until, Some(week));
        for raw in [
            end(now),
            end(now - chrono::TimeDelta::minutes(1)),
            end(week + chrono::TimeDelta::seconds(1)),
            "morgen".to_owned(),
            "2026-12-24".to_owned(),
        ] {
            let (value, errors) = at(&raw);
            assert!(value.is_none(), "{raw}");
            assert_eq!(errors.get("status_until"), Some(&"invalid"), "{raw}");
        }
        // Every field's error at once.
        let (_, errors) = run(|e| status(Some("a\nb"), Some("x"), Some("morgen"), now, e));
        for field in ["status_text", "status_emoji", "status_until"] {
            assert_eq!(errors.get(field), Some(&"invalid"), "{field}");
        }
    }

    #[test]
    fn colors_are_six_digit_hex_stored_lower_case() {
        assert_eq!(
            run(|e| color("accent_color", " #A1b2C3 ", e)).0,
            Some(Some("#a1b2c3".into()))
        );
        assert_eq!(run(|e| color("accent_color", "", e)).0, Some(None));
        for raw in [
            "a1b2c3",
            "#abc",
            "#a1b2c3d4",
            "#gggggg",
            "red",
            "#ä1b2c",
            "url(x)",
        ] {
            let (value, errors) = run(|e| color("banner_color", raw, e));
            assert!(value.is_none(), "{raw:?}");
            assert_eq!(errors.get("banner_color"), Some(&"invalid"), "{raw:?}");
        }
    }

    #[test]
    fn decorations_come_from_the_fixed_set() {
        for name in AVATAR_DECORATIONS {
            assert_eq!(
                run(|e| avatar_decoration(name, e)).0,
                Some(Some(name.into()))
            );
        }
        assert_eq!(run(|e| avatar_decoration("", e)).0, Some(None));
        assert_eq!(
            run(|e| avatar_decoration("Ring", e))
                .1
                .get("avatar_decoration"),
            Some(&"invalid")
        );
        assert_eq!(
            run(|e| avatar_decoration("../x", e))
                .1
                .get("avatar_decoration"),
            Some(&"invalid")
        );
    }

    #[test]
    fn name_styles_come_from_fixed_sets() {
        for font in NAME_FONTS {
            assert_eq!(run(|e| name_font(font, e)).0, Some(Some(font.into())));
        }
        for color in crate::servers::validate::PALETTE {
            assert_eq!(run(|e| name_color(color, e)).0, Some(Some(color.into())));
        }
        assert_eq!(run(|e| name_font(" ", e)).0, Some(None));
        assert_eq!(run(|e| name_color("", e)).0, Some(None));
        for raw in ["Italic", "regular", "800"] {
            assert_eq!(
                run(|e| name_font(raw, e)).1.get("name_font"),
                Some(&"invalid"),
                "{raw:?}"
            );
        }
        for raw in ["none", "Blue", "#3366ff", "black"] {
            assert_eq!(
                run(|e| name_color(raw, e)).1.get("name_color"),
                Some(&"invalid"),
                "{raw:?}"
            );
        }
    }
}
