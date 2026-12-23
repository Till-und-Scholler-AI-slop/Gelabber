//! Input rules for server, category, channel, invite and role bodies. Same
//! field codes as `auth::validate`; mirrored in `web/src/servers/rules.ts`.

use uuid::Uuid;

pub use crate::auth::validate::finish;
use crate::error::FieldErrors;
use crate::{messages, themes};

use super::channel::{AudioQuality, ChannelKind};
use super::content_warning::ContentWarning;
use super::permissions::Permissions;

pub const NAME_MAX: usize = 100;
/// Longest description of a server (the column's check).
pub const DESCRIPTION_MAX: usize = 300;
pub const INVITE_MAX_USES_MAX: i32 = 10_000;
pub const INVITE_EXPIRES_HOURS_MAX: i64 = 24 * 365;
pub const ROLE_NAME_MAX: usize = 32;
/// Custom roles per server, and role ids per assignment.
pub const ROLES_MAX: usize = 50;
/// The most distinct members one bulk call names: a role's members (GEL-88),
/// a bulk ban or kick (GEL-121).
pub const MEMBERS_MAX: usize = 50;
/// Single members a limited channel is opened to (GEL-99).
pub const ACCESS_MEMBERS_MAX: usize = 200;
/// The highest user limit of a voice channel (GEL-158).
pub const USER_LIMIT_MAX: i64 = 99;
/// The longest topic of a channel, in characters (GEL-186).
pub const TOPIC_MAX: usize = 1024;
/// The longest status of a voice channel, in characters (GEL-162).
pub const VOICE_STATUS_MAX: usize = 100;
/// The longest description of a role, in characters (GEL-163).
pub const ROLE_DESCRIPTION_MAX: usize = 100;
/// Names of the two fixed roles, in German and English. A custom role may
/// not take one (compared ignoring case).
pub const RESERVED_ROLE_NAMES: [&str; 4] = ["Alle Mitglieder", "All members", "Inhaber", "Owner"];
/// The palette colours, in swatch order: a role's colour and second colour
/// (GEL-323, GEL-82) and a person's name colour (GEL-82). The first six are
/// all a server before v0.19 knows. Migrations 0056 and 0124 list the same
/// names, so a new one needs a migration as well.
pub const PALETTE: [&str; 12] = [
    "amber", "blue", "green", "pink", "violet", "coral", "red", "yellow", "lime", "teal", "indigo",
    "fuchsia",
];
/// `server_roles.color` of a role without colour (GEL-323).
pub const NO_COLOR: &str = "none";

/// Server and category names: trimmed, 1–100 characters, no control chars.
pub fn name(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        errors.insert("name", "required");
        return None;
    }
    if value.chars().count() > NAME_MAX {
        errors.insert("name", "too_long");
        return None;
    }
    if value.chars().any(char::is_control) {
        errors.insert("name", "invalid");
        return None;
    }
    Some(value.to_owned())
}

/// What a server says about itself (GEL-130), in its settings and in the
/// directory: one line of at most [`DESCRIPTION_MAX`] characters, or none.
pub fn description(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    line("description", raw, DESCRIPTION_MAX, errors)
}

/// The accent colour a server suggests (GEL-232): `#rrggbb`, kept in lower
/// case, or `Some(None)` for none.
pub fn accent(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    if raw.is_empty() {
        return Some(None);
    }
    if !themes::is_color(raw) {
        errors.insert("accent", "invalid");
        return None;
    }
    Some(Some(raw.to_ascii_lowercase()))
}

/// One line of text a person typed: trimmed, no control characters (which
/// includes line breaks; Postgres would also refuse NUL with a 500), at
/// most `max` characters.
pub fn line(
    field: &'static str,
    raw: &str,
    max: usize,
    errors: &mut FieldErrors,
) -> Option<String> {
    let value = raw.trim();
    if value.chars().any(char::is_control) {
        errors.insert(field, "invalid");
        return None;
    }
    if value.chars().count() > max {
        errors.insert(field, "too_long");
        return None;
    }
    Some(value.to_owned())
}

/// A member's nickname in a server (GEL-91), under the field `nickname`:
/// the account name's rules ([`crate::auth::validate::display_name`]).
/// Missing or blank clears it: `Some(None)`.
pub fn nickname(raw: Option<&str>, errors: &mut FieldErrors) -> Option<Option<String>> {
    let Some(raw) = raw.filter(|raw| !raw.trim().is_empty()) else {
        return Some(None);
    };
    let mut found = FieldErrors::new();
    let value = crate::auth::validate::display_name(raw, None, &mut found);
    errors.extend(found.into_values().map(|code| ("nickname", code)));
    value.map(Some)
}

/// Channel names. Those of text channels, forums and media channels are normalised the way
/// people expect from `#channel` mentions: lower-cased, whitespace and
/// underscores become `-`, runs of `-` collapse, no leading/trailing `-`.
/// Voice channels keep their display name as typed.
pub fn channel_name(raw: &str, kind: ChannelKind, errors: &mut FieldErrors) -> Option<String> {
    let value = name(raw, errors)?;
    if kind == ChannelKind::Voice {
        return Some(value);
    }
    let mut out = String::with_capacity(value.len());
    let mut dash = true; // suppress a leading dash
    for c in value.chars() {
        if c.is_whitespace() || c == '_' || c == '-' {
            if !dash {
                out.push('-');
                dash = true;
            }
        } else if c == '#' {
            continue;
        } else {
            for lower in c.to_lowercase() {
                out.push(lower);
            }
            dash = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        errors.insert("name", "invalid");
        return None;
    }
    Some(out)
}

pub fn kind(raw: Option<&str>, errors: &mut FieldErrors) -> Option<ChannelKind> {
    match raw {
        None => Some(ChannelKind::Text),
        Some(raw) => match ChannelKind::from_name(raw) {
            Some(
                kind @ (ChannelKind::Text
                | ChannelKind::Voice
                | ChannelKind::Forum
                | ChannelKind::Media),
            ) => Some(kind),
            // DMs and groups are opened via `/api/dms`, a post in its forum.
            Some(ChannelKind::Dm | ChannelKind::Group | ChannelKind::Post) | None => {
                errors.insert("kind", "invalid");
                None
            }
        },
    }
}

/// `None` = field absent (leave as is); `Some(None)` = explicitly empty, i.e.
/// "no category"; `Some(Some(id))` = move into that category. Whether the id
/// belongs to the same server is checked against the database later.
pub fn category_id(raw: Option<&str>, errors: &mut FieldErrors) -> Option<Option<Uuid>> {
    optional_id(raw, "category_id", errors)
}

/// Whether an update clears `starter_key` (GEL-115): `""` does, and nobody
/// sets one.
pub fn own_name(raw: Option<&str>, errors: &mut FieldErrors) -> bool {
    if raw.is_some_and(|raw| !raw.is_empty()) {
        errors.insert("starter_key", "invalid");
    }
    raw.is_some()
}

/// The id of `field`, which an empty string clears: `None` when the field
/// is absent, `Some(None)` to clear it.
pub fn optional_id(
    raw: Option<&str>,
    field: &'static str,
    errors: &mut FieldErrors,
) -> Option<Option<Uuid>> {
    match raw.map(str::trim) {
        None => None,
        Some("") => Some(None),
        Some(value) => match value.parse::<Uuid>() {
            Ok(id) => Some(Some(id)),
            Err(_) => {
                errors.insert(field, "invalid");
                None
            }
        },
    }
}

/// The times after which a server may move idle members, in seconds: 5, 15,
/// 30 and 60 minutes (GEL-198).
pub const AFK_TIMEOUTS: [i32; 4] = [300, 900, 1800, 3600];

pub fn afk_timeout(raw: Option<i32>, errors: &mut FieldErrors) -> Option<i32> {
    let timeout = raw?;
    if AFK_TIMEOUTS.contains(&timeout) {
        Some(timeout)
    } else {
        errors.insert("afk_timeout_s", "invalid");
        None
    }
}

/// How many people a voice channel takes (GEL-158). Outer `None` = absent;
/// `0` = `Some(None)` = no limit.
pub fn user_limit(
    raw: Option<i64>,
    kind: ChannelKind,
    errors: &mut FieldErrors,
) -> Option<Option<i16>> {
    let limit = match (kind, raw?) {
        (ChannelKind::Voice, 0) => Some(None),
        (ChannelKind::Voice, limit @ 1..=USER_LIMIT_MAX) => i16::try_from(limit).ok().map(Some),
        _ => None,
    };
    if limit.is_none() {
        errors.insert("user_limit", "invalid");
    }
    limit
}

/// A voice channel's status (GEL-162), trimmed: one line of at most
/// [`VOICE_STATUS_MAX`] characters, `Some(None)` for a blank one. Outer
/// `None` = invalid.
pub fn voice_status(raw: &str) -> Option<Option<String>> {
    let value = raw.trim();
    if value.chars().count() > VOICE_STATUS_MAX || value.chars().any(breaks_line) {
        return None;
    }
    Some((!value.is_empty()).then(|| value.to_owned()))
}

/// A channel's topic (GEL-186), by a message's rules with at most
/// [`TOPIC_MAX`] characters: `None` = field absent, `Some(None)` for a blank
/// one, i.e. no topic.
pub fn topic(raw: Option<&str>, errors: &mut FieldErrors) -> Option<Option<String>> {
    let value = messages::validate::text("topic", raw?, TOPIC_MAX, errors)?;
    Some((!value.is_empty()).then_some(value))
}

/// A channel's content warning by name (GEL-264): `None` = field absent,
/// `Some(None)` for `""`, i.e. no warning.
pub fn content_warning(
    raw: Option<&str>,
    errors: &mut FieldErrors,
) -> Option<Option<ContentWarning>> {
    let raw = raw?;
    if raw.is_empty() {
        return Some(None);
    }
    let warning = ContentWarning::from_name(raw);
    if warning.is_none() {
        errors.insert("content_warning", "invalid");
    }
    warning.map(Some)
}

/// Text of one line in the body field `field`, trimmed, with 1 to `max`
/// characters.
pub fn one_line(
    field: &'static str,
    raw: &str,
    max: usize,
    errors: &mut FieldErrors,
) -> Option<String> {
    let value = raw.trim();
    let code = if value.is_empty() {
        "required"
    } else if value.chars().count() > max {
        "too_long"
    } else if value.chars().any(breaks_line) {
        "invalid"
    } else {
        return Some(value.to_owned());
    };
    errors.insert(field, code);
    None
}

fn breaks_line(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// What a role is for (GEL-163), trimmed: one line of at most
/// [`ROLE_DESCRIPTION_MAX`] characters, `Some(None)` for a blank one.
pub fn role_description(raw: &str, errors: &mut FieldErrors) -> Option<Option<String>> {
    let value = raw.trim();
    if value.chars().count() > ROLE_DESCRIPTION_MAX {
        errors.insert("description", "too_long");
        return None;
    }
    if value.chars().any(breaks_line) {
        errors.insert("description", "invalid");
        return None;
    }
    Some((!value.is_empty()).then(|| value.to_owned()))
}

/// A voice channel's audio quality by name (GEL-158); `None` = absent.
pub fn audio_quality(
    raw: Option<&str>,
    kind: ChannelKind,
    errors: &mut FieldErrors,
) -> Option<AudioQuality> {
    let quality = AudioQuality::from_name(raw?).filter(|_| kind == ChannelKind::Voice);
    if quality.is_none() {
        errors.insert("audio_quality", "invalid");
    }
    quality
}

/// A flag set by name; an unknown name is `invalid` under `field`, the body
/// field it came from (`member_permissions` or a role's `permissions`).
pub fn permissions(
    names: &[String],
    field: &'static str,
    errors: &mut FieldErrors,
) -> Option<Permissions> {
    match Permissions::from_names(names) {
        Ok(set) => Some(set),
        Err(_) => {
            errors.insert(field, "invalid");
            None
        }
    }
}

/// Custom role names: trimmed, 1–32 characters, no control chars, and none
/// of the fixed roles' names (`taken`). Uniqueness within the server is
/// checked against the database.
pub fn role_name(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        errors.insert("name", "required");
        return None;
    }
    if value.chars().count() > ROLE_NAME_MAX {
        errors.insert("name", "too_long");
        return None;
    }
    if value.chars().any(char::is_control) {
        errors.insert("name", "invalid");
        return None;
    }
    let lower = value.to_lowercase();
    if RESERVED_ROLE_NAMES
        .iter()
        .any(|reserved| reserved.to_lowercase() == lower)
    {
        errors.insert("name", "taken");
        return None;
    }
    Some(value.to_owned())
}

/// One of [`PALETTE`] or [`NO_COLOR`]. A missing colour is `invalid` too.
pub fn role_color(raw: Option<&str>, errors: &mut FieldErrors) -> Option<&'static str> {
    let found = raw.and_then(|raw| {
        PALETTE
            .into_iter()
            .chain([NO_COLOR])
            .find(|color| *color == raw)
    });
    if found.is_none() {
        errors.insert("color", "invalid");
    }
    found
}

/// A role's second colour (GEL-82): one of [`PALETTE`], or `""` for none
/// (`Some(None)`). Whether it goes with the first is [`gradient_fits`].
pub fn role_color2(raw: &str, errors: &mut FieldErrors) -> Option<Option<&'static str>> {
    if raw.is_empty() {
        return Some(None);
    }
    match PALETTE.into_iter().find(|color| *color == raw) {
        Some(color) => Some(Some(color)),
        None => {
            errors.insert("color2", "invalid");
            None
        }
    }
}

/// A role with colour `color` may draw a gradient to `color2`: it has a
/// colour, and the two differ.
pub fn gradient_fits(color: &str, color2: &str) -> bool {
    color != NO_COLOR && color != color2
}

/// A role's icon (GEL-82): exactly one standard emoji, stored in its
/// canonical form as a reaction is, or `""` for none (`Some(None)`).
pub fn role_icon(raw: &str, errors: &mut FieldErrors) -> Option<Option<&'static str>> {
    one_emoji("icon", raw, errors)
}

/// One standard emoji in the body field `field`, as [`role_icon`] has it.
pub fn one_emoji(
    field: &'static str,
    raw: &str,
    errors: &mut FieldErrors,
) -> Option<Option<&'static str>> {
    let value = raw.trim();
    if value.is_empty() {
        return Some(None);
    }
    match crate::messages::reactions::canonical(value) {
        Some(emoji) => Some(Some(emoji)),
        None => {
            errors.insert(field, "invalid");
            None
        }
    }
}

/// Role ids of an assignment or a channel's role list, from the body field
/// `field`: duplicates collapse, first occurrence kept; more than
/// [`ROLES_MAX`] or a malformed id is `invalid`. Whether they are roles of
/// the server is checked against the database.
pub fn role_ids(
    raw: &[String],
    field: &'static str,
    errors: &mut FieldErrors,
) -> Option<Vec<Uuid>> {
    ids(raw, field, ROLES_MAX, errors)
}

/// The single members of a channel's sight list (`member_ids`, GEL-99), as
/// [`role_ids`] with at most [`ACCESS_MEMBERS_MAX`]. Whether they are
/// members of the server is checked against the database.
pub fn member_ids(raw: &[String], errors: &mut FieldErrors) -> Option<Vec<Uuid>> {
    ids(raw, "member_ids", ACCESS_MEMBERS_MAX, errors)
}

fn ids(
    raw: &[String],
    field: &'static str,
    max: usize,
    errors: &mut FieldErrors,
) -> Option<Vec<Uuid>> {
    let mut ids: Vec<Uuid> = Vec::with_capacity(raw.len().min(max));
    for value in raw {
        let Ok(id) = value.trim().parse::<Uuid>() else {
            errors.insert(field, "invalid");
            return None;
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
        if ids.len() > max {
            errors.insert(field, "invalid");
            return None;
        }
    }
    Some(ids)
}

/// The distinct ids in `raw`, a list of UUID strings, sorted; missing is
/// none. `None` for any other shape.
pub fn distinct_ids(raw: Option<&serde_json::Value>) -> Option<Vec<Uuid>> {
    let Some(raw) = raw else {
        return Some(Vec::new());
    };
    let mut ids = raw
        .as_array()?
        .iter()
        .map(|value| value.as_str()?.trim().parse::<Uuid>().ok())
        .collect::<Option<Vec<Uuid>>>()?;
    ids.sort_unstable();
    ids.dedup();
    Some(ids)
}

/// The channels a category's lists go to (GEL-95), sorted, duplicates gone.
/// Missing or a malformed id is `invalid`; whether they are channels of the
/// category is checked against the database.
pub fn channel_ids(raw: Option<&[String]>, errors: &mut FieldErrors) -> Option<Vec<Uuid>> {
    let parsed: Option<Vec<Uuid>> =
        raw.and_then(|raw| raw.iter().map(|id| id.trim().parse().ok()).collect());
    let Some(mut ids) = parsed else {
        errors.insert("channel_ids", "invalid");
        return None;
    };
    ids.sort_unstable();
    ids.dedup();
    Some(ids)
}

/// `None` = unlimited.
pub fn max_uses(raw: Option<i64>, errors: &mut FieldErrors) -> Option<Option<i32>> {
    match raw {
        None => Some(None),
        Some(n) if (1..=i64::from(INVITE_MAX_USES_MAX)).contains(&n) => Some(Some(n as i32)),
        Some(_) => {
            errors.insert("max_uses", "invalid");
            None
        }
    }
}

/// `None` = never expires.
pub fn expires_in_hours(raw: Option<i64>, errors: &mut FieldErrors) -> Option<Option<i64>> {
    match raw {
        None => Some(None),
        Some(h) if (1..=INVITE_EXPIRES_HOURS_MAX).contains(&h) => Some(Some(h)),
        Some(_) => {
            errors.insert("expires_in_hours", "invalid");
            None
        }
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
    fn server_name_rules() {
        assert_eq!(run(|e| name("  Team  ", e)).0.as_deref(), Some("Team"));
        assert_eq!(run(|e| name("   ", e)).1.get("name"), Some(&"required"));
        assert_eq!(run(|e| name("a\tb", e)).1.get("name"), Some(&"invalid"));
        assert_eq!(
            run(|e| name(&"x".repeat(NAME_MAX + 1), e)).1.get("name"),
            Some(&"too_long")
        );
    }

    #[test]
    fn text_channel_names_are_slugified() {
        for (raw, expected) in [
            ("General", "general"),
            ("  Off Topic ", "off-topic"),
            ("#dev__chat", "dev-chat"),
            ("--a--b--", "a-b"),
            ("Ünïcode Ok", "ünïcode-ok"),
        ] {
            let (value, errors) = run(|e| channel_name(raw, ChannelKind::Text, e));
            assert_eq!(value.as_deref(), Some(expected), "{raw:?}");
            assert!(errors.is_empty(), "{raw:?}");
        }
        let (value, errors) = run(|e| channel_name("###", ChannelKind::Text, e));
        assert!(value.is_none());
        assert_eq!(errors.get("name"), Some(&"invalid"));
    }

    #[test]
    fn voice_channel_names_keep_case_and_spaces() {
        assert_eq!(
            run(|e| channel_name(" Lounge Zwei ", ChannelKind::Voice, e))
                .0
                .as_deref(),
            Some("Lounge Zwei")
        );
    }

    #[test]
    fn kind_defaults_to_text() {
        assert_eq!(run(|e| kind(None, e)).0, Some(ChannelKind::Text));
        assert_eq!(run(|e| kind(Some("voice"), e)).0, Some(ChannelKind::Voice));
        assert_eq!(
            run(|e| kind(Some("stage"), e)).1.get("kind"),
            Some(&"invalid")
        );
        assert_eq!(run(|e| kind(Some("dm"), e)).1.get("kind"), Some(&"invalid"));
        assert_eq!(
            run(|e| kind(Some("group"), e)).1.get("kind"),
            Some(&"invalid")
        );
    }

    #[test]
    fn category_id_distinguishes_absent_empty_and_set() {
        assert_eq!(run(|e| category_id(None, e)).0, None);
        assert_eq!(run(|e| category_id(Some(""), e)).0, Some(None));
        let id = Uuid::from_u128(42);
        assert_eq!(
            run(|e| category_id(Some(&id.to_string()), e)).0,
            Some(Some(id))
        );
        assert_eq!(
            run(|e| category_id(Some("nope"), e)).1.get("category_id"),
            Some(&"invalid")
        );
    }

    #[test]
    fn afk_timeout_is_one_of_the_offered_times() {
        assert_eq!(run(|e| afk_timeout(None, e)).0, None);
        for time in AFK_TIMEOUTS {
            assert_eq!(run(|e| afk_timeout(Some(time), e)).0, Some(time));
        }
        for bad in [0, -300, 600, i32::MAX] {
            let (time, errors) = run(|e| afk_timeout(Some(bad), e));
            assert_eq!(time, None);
            assert_eq!(errors.get("afk_timeout_s"), Some(&"invalid"), "{bad}");
        }
    }

    #[test]
    fn user_limit_is_one_to_99_or_lifted_and_for_voice_only() {
        let voice = |raw| run(|e| user_limit(raw, ChannelKind::Voice, e));
        assert_eq!(voice(None).0, None);
        assert_eq!(voice(Some(0)).0, Some(None));
        assert_eq!(voice(Some(1)).0, Some(Some(1)));
        assert_eq!(voice(Some(99)).0, Some(Some(99)));
        for bad in [-1, 100, i64::MAX] {
            let (limit, errors) = voice(Some(bad));
            assert_eq!(limit, None);
            assert_eq!(errors.get("user_limit"), Some(&"invalid"), "{bad}");
        }
        let (_, errors) = run(|e| user_limit(Some(5), ChannelKind::Text, e));
        assert_eq!(errors.get("user_limit"), Some(&"invalid"));
    }

    #[test]
    fn audio_quality_is_a_known_name_on_a_voice_channel() {
        let voice = |raw| run(|e| audio_quality(raw, ChannelKind::Voice, e));
        assert_eq!(voice(None).0, None);
        assert_eq!(voice(Some("music")).0, Some(AudioQuality::Music));
        assert_eq!(voice(Some("best")).1.get("audio_quality"), Some(&"invalid"));
        let (_, errors) = run(|e| audio_quality(Some("high"), ChannelKind::Text, e));
        assert_eq!(errors.get("audio_quality"), Some(&"invalid"));
    }

    #[test]
    fn role_name_rules() {
        assert_eq!(
            run(|e| role_name("  Moderation ", e)).0.as_deref(),
            Some("Moderation")
        );
        assert_eq!(run(|e| role_name(" ", e)).1.get("name"), Some(&"required"));
        assert_eq!(
            run(|e| role_name(&"x".repeat(ROLE_NAME_MAX), e))
                .0
                .map(|n| n.len()),
            Some(ROLE_NAME_MAX)
        );
        assert_eq!(
            run(|e| role_name(&"x".repeat(ROLE_NAME_MAX + 1), e))
                .1
                .get("name"),
            Some(&"too_long")
        );
        assert_eq!(
            run(|e| role_name("a\u{7}b", e)).1.get("name"),
            Some(&"invalid")
        );
        for reserved in ["Alle Mitglieder", "all members", "INHABER", " owner "] {
            assert_eq!(
                run(|e| role_name(reserved, e)).1.get("name"),
                Some(&"taken"),
                "{reserved:?}"
            );
        }
    }

    #[test]
    fn role_colors() {
        for color in PALETTE.into_iter().chain([NO_COLOR]) {
            assert_eq!(run(|e| role_color(Some(color), e)).0, Some(color));
        }
        for raw in ["Blue", "black", "None", "", "#e0a04a"] {
            assert_eq!(
                run(|e| role_color(Some(raw), e)).1.get("color"),
                Some(&"invalid"),
                "{raw:?}"
            );
        }
        assert_eq!(
            run(|e| role_color(None, e)).1.get("color"),
            Some(&"invalid")
        );
    }

    #[test]
    fn second_role_colors_come_from_the_palette() {
        for color in PALETTE {
            assert_eq!(run(|e| role_color2(color, e)).0, Some(Some(color)));
        }
        assert_eq!(run(|e| role_color2("", e)).0, Some(None));
        for raw in [NO_COLOR, "Blue", "black", " blue", "#e0a04a"] {
            assert_eq!(
                run(|e| role_color2(raw, e)).1.get("color2"),
                Some(&"invalid"),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn a_gradient_needs_a_colour_and_two_different_ones() {
        assert!(gradient_fits("blue", "violet"));
        assert!(!gradient_fits("blue", "blue"));
        assert!(!gradient_fits(NO_COLOR, "blue"));
    }

    #[test]
    fn role_icons_are_one_canonical_emoji() {
        assert_eq!(run(|e| role_icon(" ❤ ", e)).0, Some(Some("❤️")));
        assert_eq!(run(|e| role_icon("👩‍💻", e)).0, Some(Some("👩‍💻")));
        assert_eq!(run(|e| role_icon("", e)).0, Some(None));
        for raw in [
            "x",
            "🛡️🛡️",
            ":shield:",
            "<:party:0190f7a2-0000-7000-8000-00000000000a>",
        ] {
            assert_eq!(
                run(|e| role_icon(raw, e)).1.get("icon"),
                Some(&"invalid"),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn role_ids_collapse_duplicates_and_cap_the_count() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let raw = [a.to_string(), b.to_string(), a.to_string()];
        assert_eq!(run(|e| role_ids(&raw, "role_ids", e)).0, Some(vec![a, b]));
        assert_eq!(run(|e| role_ids(&[], "role_ids", e)).0, Some(vec![]));
        assert_eq!(
            run(|e| role_ids(&["nope".to_owned()], "role_ids", e))
                .1
                .get("role_ids"),
            Some(&"invalid")
        );
        let many: Vec<String> = (0..=ROLES_MAX as u128)
            .map(|n| Uuid::from_u128(n).to_string())
            .collect();
        assert_eq!(
            run(|e| role_ids(&many[..ROLES_MAX], "role_ids", e))
                .0
                .map(|ids| ids.len()),
            Some(ROLES_MAX)
        );
        assert_eq!(
            run(|e| role_ids(&many, "role_ids", e)).1.get("role_ids"),
            Some(&"invalid")
        );
    }

    #[test]
    fn member_ids_collapse_duplicates_and_cap_at_200() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let raw = [b.to_string(), a.to_string(), b.to_string()];
        assert_eq!(run(|e| member_ids(&raw, e)).0, Some(vec![b, a]));
        let many: Vec<String> = (0..=200u128)
            .map(|n| Uuid::from_u128(n).to_string())
            .collect();
        assert_eq!(
            run(|e| member_ids(&many[..200], e)).0.map(|ids| ids.len()),
            Some(200),
            "200 is the documented limit"
        );
        assert_eq!(
            run(|e| member_ids(&many, e)).1.get("member_ids"),
            Some(&"invalid")
        );
        assert_eq!(
            run(|e| member_ids(&["nope".to_owned()], e))
                .1
                .get("member_ids"),
            Some(&"invalid")
        );
    }

    #[test]
    fn permissions_are_keyed_by_their_field() {
        let names = ["send_messages".to_owned(), "nuke".to_owned()];
        assert_eq!(
            run(|e| permissions(&names, "permissions", e))
                .1
                .get("permissions"),
            Some(&"invalid")
        );
        assert_eq!(
            run(|e| permissions(&names[..1], "member_permissions", e))
                .0
                .map(Permissions::bits),
            Some(4)
        );
    }

    #[test]
    fn invite_limits() {
        assert_eq!(run(|e| max_uses(None, e)).0, Some(None));
        assert_eq!(run(|e| max_uses(Some(5), e)).0, Some(Some(5)));
        assert_eq!(
            run(|e| max_uses(Some(0), e)).1.get("max_uses"),
            Some(&"invalid")
        );
        assert_eq!(run(|e| expires_in_hours(Some(24), e)).0, Some(Some(24)));
        assert_eq!(
            run(|e| expires_in_hours(Some(-1), e))
                .1
                .get("expires_in_hours"),
            Some(&"invalid")
        );
    }
}
