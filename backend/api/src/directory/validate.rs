//! Input rules for the directory: the listing form, the join request
//! message and the search. Each rule writes a field code (`required`,
//! `too_long`, `invalid`) into the caller's [`FieldErrors`], which
//! `auth::validate::finish` turns into `422 validation_failed`; the web
//! client mirrors them in `discover/rules.ts`.

use serde::Serialize;

use super::{languages, topics};
use crate::error::FieldErrors;
use crate::servers::{self, validate::line};

/// Longest message of a join request (the column's check).
pub const MESSAGE_MAX: usize = 300;
/// Longest question to who wants to join (the column's check).
pub const PROMPT_MAX: usize = 200;
/// Fewest and most characters of a server tag (the column's check).
pub const TAG_MIN: usize = 2;
pub const TAG_MAX: usize = 4;
/// Longest search text.
pub const QUERY_MAX: usize = 100;
/// Listings per page of the search.
pub const PAGE: i64 = 30;
/// Highest `offset` of the search: 34 pages.
pub const OFFSET_MAX: i64 = 990;

/// How a person gets in through the directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JoinMode {
    /// Anyone joins at once.
    Open,
    /// "Beitritt anfragen": the owner or a moderator accepts a request.
    Request,
}

impl JoinMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "open" => Some(Self::Open),
            "request" => Some(Self::Request),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Request => "request",
        }
    }
}

/// The server's description as the listing form sends it
/// ([`crate::servers::validate::description`]), required while the server is
/// `listed`. A missing field is `required` either way, since the form always
/// sends it.
pub fn description(raw: Option<&str>, listed: bool, errors: &mut FieldErrors) -> Option<String> {
    let Some(raw) = raw else {
        errors.insert("description", "required");
        return None;
    };
    let value = servers::validate::description(raw, errors)?;
    if listed && value.is_empty() {
        errors.insert("description", "required");
        return None;
    }
    Some(value)
}

/// The question to who wants to join: one line of at most [`PROMPT_MAX`]
/// characters; empty is none (`Some(None)`). `field` is its name in the
/// caller's body.
pub fn request_prompt(
    field: &'static str,
    raw: &str,
    errors: &mut FieldErrors,
) -> Option<Option<String>> {
    let value = line(field, raw, PROMPT_MAX, errors)?;
    Some((!value.is_empty()).then_some(value))
}

/// A code from [`languages::LANGUAGES`].
pub fn language(raw: Option<&str>, errors: &mut FieldErrors) -> Option<&'static str> {
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        errors.insert("language", "required");
        return None;
    };
    let found = languages::find(raw);
    if found.is_none() {
        errors.insert("language", "invalid");
    }
    found
}

/// A key from [`topics::TOPICS`], required while the server is `listed`; empty
/// is none (`Some(None)`).
pub fn topic(raw: &str, listed: bool, errors: &mut FieldErrors) -> Option<Option<&'static str>> {
    if raw.is_empty() {
        if listed {
            errors.insert("topic", "required");
            return None;
        }
        return Some(None);
    }
    let found = topics::find(raw);
    if found.is_none() {
        errors.insert("topic", "invalid");
    }
    found.map(Some)
}

/// `open` or `request`.
pub fn join_mode(raw: Option<&str>, errors: &mut FieldErrors) -> Option<JoinMode> {
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        errors.insert("join_mode", "required");
        return None;
    };
    let found = JoinMode::parse(raw);
    if found.is_none() {
        errors.insert("join_mode", "invalid");
    }
    found
}

/// A server's tag (GEL-98), as one unit of text and emoji: [`TAG_MIN`] to
/// [`TAG_MAX`] letters or digits, kept as typed, and one standard emoji or
/// none, stored as a reaction is. Both empty is no tag (`Some(None)`). Only
/// a `listed` server takes one (`not_listed`).
#[allow(clippy::type_complexity)]
pub fn tag(
    text: &str,
    emoji: &str,
    listed: bool,
    errors: &mut FieldErrors,
) -> Option<Option<(String, Option<&'static str>)>> {
    let (text, emoji) = (text.trim(), emoji.trim());
    if text.is_empty() && emoji.is_empty() {
        return Some(None);
    }
    // Letters to Unicode, but drawn as nothing.
    let blank = |c| matches!(c, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}');
    let count = text.chars().count();
    let code = if text.is_empty() {
        Some("required")
    } else if !text.chars().all(|c| c.is_alphanumeric() && !blank(c)) {
        Some("invalid")
    } else if count < TAG_MIN {
        Some("too_short")
    } else if count > TAG_MAX {
        Some("too_long")
    } else if !listed {
        Some("not_listed")
    } else {
        None
    };
    if let Some(code) = code {
        errors.insert("tag", code);
    }
    let canonical = crate::messages::reactions::canonical(emoji);
    if !emoji.is_empty() && canonical.is_none() {
        errors.insert("tag_emoji", "invalid");
        return None;
    }
    code.is_none().then(|| Some((text.to_owned(), canonical)))
}

/// The optional message of a join request: one line of at most
/// [`MESSAGE_MAX`] characters; absent is empty.
pub fn message(raw: Option<&str>, errors: &mut FieldErrors) -> Option<String> {
    line("message", raw.unwrap_or_default(), MESSAGE_MAX, errors)
}

/// The search text `q`: trimmed, at most [`QUERY_MAX`] characters, no
/// control characters. Absent or blank is no search (`None`, no error).
pub fn query(raw: Option<&str>, errors: &mut FieldErrors) -> Option<String> {
    line("q", raw.unwrap_or_default(), QUERY_MAX, errors).filter(|q| !q.is_empty())
}

/// The search's language filter: absent or empty is every language,
/// anything else must be a code from [`languages::LANGUAGES`].
pub fn language_filter(raw: Option<&str>, errors: &mut FieldErrors) -> Option<&'static str> {
    let raw = raw.filter(|raw| !raw.is_empty())?;
    let found = languages::find(raw);
    if found.is_none() {
        errors.insert("language", "invalid");
    }
    found
}

/// The search's topic filter: absent or empty is every topic, anything else
/// must be a key from [`topics::TOPICS`].
pub fn topic_filter(raw: Option<&str>, errors: &mut FieldErrors) -> Option<&'static str> {
    topic(raw.unwrap_or_default(), false, errors).flatten()
}

/// The search's `offset`: absent is 0, otherwise a multiple of [`PAGE`]
/// from 0 to [`OFFSET_MAX`].
pub fn offset(raw: Option<&str>, errors: &mut FieldErrors) -> i64 {
    match raw.map(str::parse::<i64>) {
        None => 0,
        Some(Ok(value)) if (0..=OFFSET_MAX).contains(&value) && value % PAGE == 0 => value,
        Some(_) => {
            errors.insert("offset", "invalid");
            0
        }
    }
}

/// `text` as a literal inside an `ILIKE … ESCAPE '\'` pattern: `\`, `%` and
/// `_` are escaped. The caller adds the surrounding `%`.
pub fn like_pattern(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::servers::validate::DESCRIPTION_MAX;

    fn run<T>(f: impl FnOnce(&mut FieldErrors) -> Option<T>) -> (Option<T>, FieldErrors) {
        let mut errors = FieldErrors::new();
        let value = f(&mut errors);
        (value, errors)
    }

    fn code<T>(field: &str, f: impl FnOnce(&mut FieldErrors) -> Option<T>) -> Option<&'static str> {
        run(f).1.get(field).copied()
    }

    #[test]
    fn like_pattern_escapes_the_wildcards_and_the_escape() {
        assert_eq!(like_pattern("rust"), "rust");
        assert_eq!(like_pattern("100%"), "100\\%");
        assert_eq!(like_pattern("a_b"), "a\\_b");
        assert_eq!(like_pattern("c:\\x"), "c:\\\\x");
        assert_eq!(like_pattern("%_\\"), "\\%\\_\\\\");
        assert_eq!(like_pattern("Größe"), "Größe");
    }

    #[test]
    fn a_tag_is_two_to_four_letters_or_digits_with_one_emoji_at_most() {
        let fine = |text: &str, emoji: &str| {
            let (value, errors) = run(|e| tag(text, emoji, true, e));
            assert!(errors.is_empty(), "{text:?} {emoji:?}: {errors:?}");
            value.expect("a value without errors")
        };
        assert_eq!(fine("", " "), None);
        for text in ["Ab", "4711", "Köln", "ЖЖ", "日本"] {
            assert_eq!(fine(text, ""), Some((text.to_owned(), None)));
        }
        // Trimmed, otherwise as typed; the emoji in the form of reactions.
        assert_eq!(fine(" fIlm ", "❤"), Some(("fIlm".into(), Some("❤️"))));

        let refused = |text, emoji, listed| run(|e| tag(text, emoji, listed, e)).1;
        for (text, code) in [
            ("a", "too_short"),
            ("abcde", "too_long"),
            ("a b", "invalid"),
            ("a-b", "invalid"),
            ("🦊🦊", "invalid"),
            ("ab\u{200b}", "invalid"),
            ("\u{3164}\u{3164}", "invalid"),
            ("", "required"),
        ] {
            assert_eq!(
                refused(text, "🦊", true),
                FieldErrors::from([("tag", code)]),
                "{text:?}"
            );
        }
        for emoji in ["x", "🦊🦊", ":party:"] {
            assert_eq!(
                refused("Film", emoji, true),
                FieldErrors::from([("tag_emoji", "invalid")]),
                "{emoji:?}"
            );
        }
        assert_eq!(
            refused("Film", "", false),
            FieldErrors::from([("tag", "not_listed")])
        );
        assert!(refused("", "", false).is_empty());
    }

    #[test]
    fn description_is_one_trimmed_line_required_while_listed() {
        let (value, errors) = run(|e| description(Some("  Jeden Freitag  "), true, e));
        assert_eq!(value.as_deref(), Some("Jeden Freitag"));
        assert!(errors.is_empty());
        // Empty is fine for an unlisted server, not for a listed one.
        assert_eq!(
            run(|e| description(Some("   "), false, e)).0.as_deref(),
            Some("")
        );
        assert_eq!(
            code("description", |e| description(Some(" "), true, e)),
            Some("required")
        );
        assert_eq!(
            code("description", |e| description(None, false, e)),
            Some("required")
        );
        let max = "ä".repeat(DESCRIPTION_MAX);
        assert!(run(|e| description(Some(&max), true, e)).1.is_empty());
        let long = "ä".repeat(DESCRIPTION_MAX + 1);
        assert_eq!(
            code("description", |e| description(Some(&long), true, e)),
            Some("too_long")
        );
        for bad in ["zwei\nZeilen", "tab\there", "nul\0"] {
            assert_eq!(
                code("description", |e| description(Some(bad), false, e)),
                Some("invalid"),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn language_must_be_listed() {
        assert_eq!(run(|e| language(Some("de"), e)).0, Some("de"));
        assert_eq!(code("language", |e| language(None, e)), Some("required"));
        assert_eq!(
            code("language", |e| language(Some(""), e)),
            Some("required")
        );
        for bad in ["xx", "DE", "deu", " de"] {
            assert_eq!(
                code("language", |e| language(Some(bad), e)),
                Some("invalid"),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_topic_is_one_of_the_list_and_required_while_listed() {
        assert_eq!(run(|e| topic("music", true, e)).0, Some(Some("music")));
        assert_eq!(
            run(|e| topic("", false, e)),
            (Some(None), FieldErrors::new())
        );
        assert_eq!(code("topic", |e| topic("", true, e)), Some("required"));
        for bad in ["Musik", "MUSIC", " music", "games"] {
            assert_eq!(
                code("topic", |e| topic(bad, false, e)),
                Some("invalid"),
                "{bad}"
            );
        }
    }

    #[test]
    fn join_mode_is_open_or_request() {
        assert_eq!(run(|e| join_mode(Some("open"), e)).0, Some(JoinMode::Open));
        assert_eq!(
            run(|e| join_mode(Some("request"), e)).0,
            Some(JoinMode::Request)
        );
        assert_eq!(code("join_mode", |e| join_mode(None, e)), Some("required"));
        assert_eq!(
            code("join_mode", |e| join_mode(Some("closed"), e)),
            Some("invalid")
        );
        assert_eq!(JoinMode::Open.as_str(), "open");
        assert_eq!(serde_json::to_value(JoinMode::Request).unwrap(), "request");
    }

    #[test]
    fn message_is_an_optional_line() {
        assert_eq!(run(|e| message(None, e)).0.as_deref(), Some(""));
        assert_eq!(
            run(|e| message(Some(" Hallo! "), e)).0.as_deref(),
            Some("Hallo!")
        );
        let long = "x".repeat(MESSAGE_MAX + 1);
        assert_eq!(
            code("message", |e| message(Some(&long), e)),
            Some("too_long")
        );
        assert_eq!(
            code("message", |e| message(Some("a\nb"), e)),
            Some("invalid")
        );
    }

    #[test]
    fn query_is_trimmed_and_blank_means_none() {
        assert_eq!(
            run(|e| query(Some("  rust "), e)).0.as_deref(),
            Some("rust")
        );
        let (value, errors) = run(|e| query(Some("   "), e));
        assert_eq!(value, None);
        assert!(errors.is_empty());
        assert_eq!(run(|e| query(None, e)), (None, FieldErrors::new()));
        assert!(run(|e| query(Some(&"q".repeat(QUERY_MAX)), e)).1.is_empty());
        let long = "q".repeat(QUERY_MAX + 1);
        assert_eq!(code("q", |e| query(Some(&long), e)), Some("too_long"));
        assert_eq!(code("q", |e| query(Some("a\0"), e)), Some("invalid"));
    }

    #[test]
    fn the_language_filter_is_optional() {
        assert_eq!(
            run(|e| language_filter(None, e)),
            (None, FieldErrors::new())
        );
        assert_eq!(
            run(|e| language_filter(Some(""), e)),
            (None, FieldErrors::new())
        );
        assert_eq!(run(|e| language_filter(Some("en"), e)).0, Some("en"));
        assert_eq!(
            code("language", |e| language_filter(Some("xx"), e)),
            Some("invalid")
        );
    }

    #[test]
    fn offsets_are_whole_pages_up_to_the_last() {
        let ok = |raw: Option<&str>| {
            let mut errors = FieldErrors::new();
            let value = offset(raw, &mut errors);
            assert!(errors.is_empty(), "{raw:?}");
            value
        };
        assert_eq!(ok(None), 0);
        assert_eq!(ok(Some("0")), 0);
        assert_eq!(ok(Some("30")), 30);
        assert_eq!(ok(Some("990")), OFFSET_MAX);
        for bad in ["-30", "15", "1020", "x", "", "3.0"] {
            let mut errors = FieldErrors::new();
            offset(Some(bad), &mut errors);
            assert_eq!(errors.get("offset"), Some(&"invalid"), "{bad}");
        }
    }
}
