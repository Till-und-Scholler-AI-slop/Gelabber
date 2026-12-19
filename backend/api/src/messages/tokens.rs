//! What a message writes as `<…>`: people, roles, channels and times. The
//! same as `tokenAt` in web/src/messages/markdown.ts.

use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Token {
    /// `<@id>`
    User(Uuid),
    /// `<@&id>`
    Role(Uuid),
    /// `<#id>` (GEL-338)
    Channel(Uuid),
    /// `<t:unix>` or `<t:unix:style>` (GEL-338)
    Time(DateTime<Utc>),
}

/// The token `text` starts with, and its length in bytes.
pub fn token_at(text: &str) -> Option<(Token, usize)> {
    let inner = text.strip_prefix('<')?;
    let inner = &inner[..inner.find('>')?];
    let token = if let Some(id) = inner.strip_prefix("@&") {
        Token::Role(hyphenated(id)?)
    } else if let Some(id) = inner.strip_prefix('@') {
        Token::User(hyphenated(id)?)
    } else if let Some(id) = inner.strip_prefix('#') {
        Token::Channel(hyphenated(id)?)
    } else {
        Token::Time(time(inner.strip_prefix("t:")?)?)
    };
    Some((token, inner.len() + 2))
}

/// `text` with every token `named` has words for as those words.
pub fn replace(text: &str, mut named: impl FnMut(Token) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let words = token_at(rest).and_then(|(token, len)| Some((named(token)?, len)));
        let len = match words {
            Some((words, len)) => {
                out.push_str(&words);
                len
            }
            None => {
                out.push('<');
                1
            }
        };
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

fn hyphenated(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id).ok().filter(|_| id.len() == 36)
}

/// `unix` or `unix:style`, with one of Discord's styles.
fn time(inner: &str) -> Option<DateTime<Utc>> {
    let (unix, style) = inner.split_once(':').unwrap_or((inner, "f"));
    let digits = unix.strip_prefix('-').unwrap_or(unix);
    let known = matches!(style, "t" | "T" | "d" | "D" | "f" | "F" | "R");
    if !known || !(1..=12).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    DateTime::from_timestamp(unix.parse().ok()?, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0190f7a2-0000-7000-8000-00000000000a";

    #[test]
    fn reads_every_kind_of_token() {
        let id = Uuid::parse_str(ID).unwrap();
        let at = DateTime::from_timestamp(1_795_287_600, 0).unwrap();
        for (text, token) in [
            (format!("<@{ID}>"), Token::User(id)),
            (format!("<@&{ID}>"), Token::Role(id)),
            (format!("<#{ID}>"), Token::Channel(id)),
            (format!("<#{}>", ID.to_uppercase()), Token::Channel(id)),
            ("<t:1795287600>".into(), Token::Time(at)),
            ("<t:1795287600:R>".into(), Token::Time(at)),
            (
                "<t:-1:F>".into(),
                Token::Time(DateTime::from_timestamp(-1, 0).unwrap()),
            ),
        ] {
            let len = text.len();
            assert_eq!(token_at(&format!("{text} <")), Some((token, len)), "{text}");
        }
    }

    /// Discord's numeric ids and what only looks like a token stay text.
    #[test]
    fn leaves_everything_else_as_text() {
        for text in [
            "<#123456789012345678>".into(),
            format!("<#{}>", ID.replace('-', "")),
            format!("<#{ID}"),
            "<t:>".into(),
            "<t:+5>".into(),
            "<t:1795287600:x>".into(),
            "<t:1795287600:>".into(),
            "<t:1234567890123>".into(),
            "<https://a.example>".into(),
        ] {
            assert_eq!(token_at(&text), None, "{text}");
            assert_eq!(replace(&text, |_| Some("!".into())), text);
        }
    }
}
