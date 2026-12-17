//! The rules of usernames (GEL-269, the API's `auth::validate::username`):
//! how a typed one is read, whether it is valid, and which one the app
//! suggests from a display name.

pub const USERNAME_MIN: usize = 2;
pub const USERNAME_MAX: usize = 32;

/// A typed username as it is checked and sent: trimmed, in lower case and
/// without a leading `@`.
pub fn normalise(raw: &str) -> String {
    let value = raw.trim().to_ascii_lowercase();
    value.strip_prefix('@').unwrap_or(&value).to_owned()
}

/// A field code or `None`; `raw` as typed.
pub fn validate(raw: &str) -> Option<&'static str> {
    let value = normalise(raw);
    let count = value.chars().count();
    if count == 0 {
        Some("required")
    } else if count > USERNAME_MAX {
        Some("too_long")
    } else if value.contains("..") || !value.chars().all(allowed) {
        Some("invalid")
    } else if count < USERNAME_MIN {
        Some("too_short")
    } else {
        None
    }
}

fn allowed(c: char) -> bool {
    matches!(c, 'a'..='z' | '0'..='9' | '_' | '.')
}

/// The username suggested for a display name, "Lena Müller" →
/// "lena.mueller"; empty when nothing of the name can stand in one.
pub fn suggest(name: &str) -> String {
    let plain = icu_normalizer::DecomposingNormalizerBorrowed::new_nfkd()
        .normalize(name)
        .to_lowercase()
        .replace('ß', "ss")
        .replace("a\u{308}", "ae")
        .replace("o\u{308}", "oe")
        .replace("u\u{308}", "ue");
    let mut username = String::new();
    for c in plain.chars() {
        let c = if c.is_whitespace() || c == '-' {
            '.'
        } else {
            c
        };
        // No dot at the start, and one for several in a row.
        if allowed(c) && !(c == '.' && (username.is_empty() || username.ends_with('.'))) {
            username.push(c);
        }
    }
    username.truncate(USERNAME_MAX);
    username.trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same names give the same suggestions on the web.
    #[test]
    fn a_name_suggests_a_username() {
        for (name, username) in [
            ("Lena", "lena"),
            ("Lena Müller", "lena.mueller"),
            ("José-María", "jose.maria"),
            ("  Groß  Straße ", "gross.strasse"),
            (".. A . B ..", "a.b"),
            ("李雷", ""),
            ("Max 2005", "max.2005"),
            // Cut to 32, and no dot left at the end of the cut.
            (
                "abcdefghijklmnopqrstuvwxyz12345 rest",
                "abcdefghijklmnopqrstuvwxyz12345",
            ),
        ] {
            assert_eq!(suggest(name), username, "{name:?}");
        }
    }

    #[test]
    fn a_typed_username_is_read_and_checked_like_the_api_does() {
        assert_eq!(normalise(" @Lena.M_87 "), "lena.m_87");
        for valid in ["lena", "@Lena", " ab ", "a.b.c"] {
            assert_eq!(validate(valid), None, "{valid:?}");
        }
        assert_eq!(validate(&"a".repeat(32)), None);
        assert_eq!(validate(&"a".repeat(33)), Some("too_long"));
        for (raw, code) in [
            ("", "required"),
            (" @ ", "required"),
            ("a", "too_short"),
            ("le..na", "invalid"),
            ("le na", "invalid"),
            ("@@lena", "invalid"),
            ("lenä", "invalid"),
            ("le-na", "invalid"),
        ] {
            assert_eq!(validate(raw), Some(code), "{raw:?}");
        }
    }
}
