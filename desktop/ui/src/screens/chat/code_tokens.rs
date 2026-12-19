//! Colours for code blocks with a language (GEL-334), ported 1:1 from
//! web/src/messages/codeTokens.ts: one small scanner, driven by the table in
//! web/src/messages/codeLanguages.json, which both clients read. The
//! colouring is rough; the tokens joined are always exactly the source. Both
//! are held to codeTokens.cases.json next to the table. Indices are bytes.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenKind {
    Keyword,
    String,
    Comment,
    Number,
    Function,
    Punctuation,
    Inserted,
    Deleted,
}

/// Text of one colour; `None` keeps the block's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: Option<TokenKind>,
    pub text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Quote {
    open: String,
    close: String,
    /// May span lines.
    #[serde(default)]
    multiline: bool,
    /// A backslash is a plain character.
    #[serde(default)]
    raw: bool,
    /// Holds one character, so that Rust's `'a` stays a lifetime.
    #[serde(default)]
    character: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Syntax {
    #[default]
    Code,
    Markup,
    Diff,
}

/// One language of codeLanguages.json.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Language {
    names: Vec<String>,
    #[serde(default)]
    syntax: Syntax,
    line_comment: Option<String>,
    /// A line comment starts only after white space (`a#b` in a shell).
    #[serde(default)]
    spaced_comment: bool,
    block_comment: Option<(String, String)>,
    /// Longer marks first.
    #[serde(default)]
    quotes: Vec<Quote>,
    /// Characters that colour the word after them.
    #[serde(default)]
    sigils: HashMap<char, TokenKind>,
    /// Characters a word holds after its first, besides letters, digits, `_`.
    #[serde(default)]
    word_chars: String,
    /// What follows the name of something called.
    #[serde(default)]
    calls: Vec<String>,
    /// Words and strings before a colon are keys.
    #[serde(default)]
    keys: bool,
    /// Separated by spaces.
    #[serde(default)]
    keywords: String,
    #[serde(default)]
    constants: String,
    #[serde(default)]
    ignore_case: bool,
    /// Both of the above, as [`parse`] reads them.
    #[serde(skip)]
    words: HashMap<String, TokenKind>,
}

fn parse(json: &str) -> serde_json::Result<Vec<Language>> {
    let mut languages: Vec<Language> = serde_json::from_str(json)?;
    for language in &mut languages {
        for (words, kind) in [
            (&language.keywords, TokenKind::Keyword),
            (&language.constants, TokenKind::Number),
        ] {
            let words = words.split_whitespace().map(|w| (w.to_owned(), kind));
            language.words.extend(words);
        }
    }
    Ok(languages)
}

/// The table this build ships; a broken one, which the tests refuse, would
/// cost the colours and not the app.
static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(|| {
    parse(include_str!(
        "../../../../../web/src/messages/codeLanguages.json"
    ))
    .unwrap_or_default()
});

/// The source in runs of one colour; a single plain one where the language
/// is unknown. `lang` is lower-cased, as the parser gives it.
pub fn code_tokens(lang: Option<&str>, source: &str) -> Vec<Token> {
    let language = lang.and_then(|lang| {
        LANGUAGES
            .iter()
            .find(|language| language.names.iter().any(|name| name == lang))
    });
    let mut out = Vec::new();
    let Some(language) = language else {
        push(&mut out, None, source);
        return out;
    };
    match language.syntax {
        Syntax::Diff => diff(source, &mut out),
        Syntax::Markup => markup(language, source, &mut out),
        Syntax::Code => {
            let mut i = 0;
            while i < source.len() {
                let (kind, end) = scan(language, source, i);
                push(&mut out, kind, &source[i..end]);
                i = end;
            }
        }
    }
    out
}

/// White space shows no colour, so it joins the run before it.
fn push(out: &mut Vec<Token>, kind: Option<TokenKind>, text: &str) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(last) if last.kind == kind || text.chars().all(char::is_whitespace) => {
            last.text.push_str(text);
        }
        _ => out.push(Token {
            kind,
            text: text.to_owned(),
        }),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_letter(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

/// A token's colour and its end.
type Scanned = (Option<TokenKind>, usize);

/// The token of `src` that starts at `i`, before its end.
fn scan(language: &Language, src: &str, i: usize) -> Scanned {
    let space = run(src, i, char::is_whitespace);
    if space > i {
        return (None, space);
    }
    let rest = &src[i..];
    if let Some(mark) = &language.line_comment
        && rest.starts_with(mark.as_str())
        && (!language.spaced_comment
            || src[..i].chars().next_back().is_none_or(char::is_whitespace))
    {
        return (Some(TokenKind::Comment), before(src, "\n", i));
    }
    if let Some((open, close)) = &language.block_comment
        && rest.starts_with(open.as_str())
    {
        // An open comment holds the rest.
        let end = (before(src, close, i + open.len()) + close.len()).min(src.len());
        return (Some(TokenKind::Comment), end);
    }
    for quote in &language.quotes {
        if rest.starts_with(&quote.open)
            && let Some(end) = quote_end(src, quote, i)
        {
            let key = language.keys && src[end..].starts_with(':');
            let kind = if key {
                TokenKind::Function
            } else {
                TokenKind::String
            };
            return (Some(kind), end);
        }
    }

    let char = rest.chars().next().unwrap_or_default();
    let in_word = |c| is_word(c) || language.word_chars.contains(c);
    if let Some(kind) = language.sigils.get(&char) {
        let name = i + char.len_utf8();
        let end = run(src, name, in_word);
        if end > name {
            return (Some(*kind), end);
        }
    }
    if char.is_ascii_digit() {
        return (Some(TokenKind::Number), number_end(src, i));
    }
    if is_letter(char) {
        let end = run(src, i, in_word);
        return (word_kind(language, src, i, end), end);
    }
    // An escaped quote outside a string opens none.
    if char == '\\' {
        let escaped = rest[1..].chars().next().map_or(0, char::len_utf8);
        return (Some(TokenKind::Punctuation), i + 1 + escaped);
    }
    let kind = char
        .is_ascii_punctuation()
        .then_some(TokenKind::Punctuation);
    (kind, i + char.len_utf8())
}

fn word_kind(language: &Language, src: &str, start: usize, end: usize) -> Option<TokenKind> {
    let rest = &src[end..];
    if language.keys
        && let Some(value) = rest.strip_prefix(':')
        && value.chars().next().is_none_or(char::is_whitespace)
    {
        return Some(TokenKind::Function);
    }
    // `map.delete(…)` deletes nothing in the language's own sense.
    if !src[..start].ends_with('.') {
        let word = &src[start..end];
        let known = if language.ignore_case {
            language.words.get(&word.to_lowercase())
        } else {
            language.words.get(word)
        };
        if known.is_some() {
            return known.copied();
        }
    }
    let called = language.calls.iter().any(|call| rest.starts_with(call));
    called.then_some(TokenKind::Function)
}

/// Tags with their attributes, entities, and the text between them.
fn markup(language: &Language, src: &str, out: &mut Vec<Token>) {
    let mut in_tag = false;
    let mut i = 0;
    while i < src.len() {
        let rest = &src[i..];
        let (kind, end) = if in_tag {
            in_tag = !rest.starts_with('>');
            let (kind, end) = scan(language, src, i);
            (kind.or(Some(TokenKind::Function)), end)
        } else if rest.starts_with("<!--") {
            scan(language, src, i)
        } else if let Some(tag) = rest.strip_prefix('<') {
            let name = i + if tag.starts_with(['/', '!', '?']) {
                2
            } else {
                1
            };
            if src[name..].starts_with(is_letter) {
                push(out, Some(TokenKind::Punctuation), &src[i..name]);
                i = name;
                in_tag = true;
                let end = run(src, i, |c| is_word(c) || "-:.".contains(c));
                (Some(TokenKind::Keyword), end)
            } else {
                (None, i + 1)
            }
        } else if rest.starts_with('&') {
            let name = run(src, i + 1, |c| is_word(c) || c == '#');
            if name > i + 1 && src[name..].starts_with(';') {
                (Some(TokenKind::Number), name + 1)
            } else {
                (None, i + 1)
            }
        } else {
            (None, run(src, i, |c| c != '<' && c != '&'))
        };
        push(out, kind, &src[i..end]);
        i = end;
    }
}

const LINES: [(&str, TokenKind); 7] = [
    ("+++ ", TokenKind::Comment),
    ("--- ", TokenKind::Comment),
    ("diff ", TokenKind::Comment),
    ("index ", TokenKind::Comment),
    ("@@", TokenKind::Function),
    ("+", TokenKind::Inserted),
    ("-", TokenKind::Deleted),
];

fn diff(src: &str, out: &mut Vec<Token>) {
    for line in src.split_inclusive('\n') {
        let kind = LINES.iter().find(|(start, _)| line.starts_with(start));
        push(out, kind.map(|(_, kind)| *kind), line);
    }
}

/// Where the characters that pass `test` end, from `i` on.
fn run(src: &str, i: usize, test: impl Fn(char) -> bool) -> usize {
    src[i..].find(|c| !test(c)).map_or(src.len(), |at| i + at)
}

/// The next `mark` from `i` on, else the end.
fn before(src: &str, mark: &str, i: usize) -> usize {
    src[i..].find(mark).map_or(src.len(), |at| i + at)
}

/// Past the closing mark; `None` where there is none, so that an apostrophe
/// does not colour the rest.
fn quote_end(src: &str, quote: &Quote, start: usize) -> Option<usize> {
    let close = quote.close.as_str();
    let mut i = start + quote.open.len();
    if quote.character && !src[i..].starts_with('\\') {
        i += src[i..].chars().next()?.len_utf8();
        return src[i..].starts_with(close).then_some(i + close.len());
    }
    while let Some(char) = src[i..].chars().next() {
        if src[i..].starts_with(close) {
            return Some(i + close.len());
        }
        if char == '\n' && !quote.multiline {
            return None;
        }
        i += char.len_utf8();
        if char == '\\' && !quote.raw {
            i += src[i..].chars().next().map_or(0, char::len_utf8);
        }
    }
    None
}

/// `1_000`, `0xff`, `1.5`, `10px`; `1..2` ends at the dots.
fn number_end(src: &str, mut i: usize) -> usize {
    loop {
        i = run(src, i, is_word);
        let Some(decimals) = src[i..].strip_prefix('.') else {
            return i;
        };
        if !decimals.starts_with(|c: char| c.is_ascii_digit()) {
            return i;
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Case {
        what: String,
        lang: Option<String>,
        source: String,
        tokens: Vec<(Option<TokenKind>, String)>,
    }

    fn cases() -> Vec<Case> {
        serde_json::from_str(include_str!(
            "../../../../../web/src/messages/codeTokens.cases.json"
        ))
        .expect("the shared cases")
    }

    #[test]
    fn colours_code_as_the_web_client_does() {
        for case in cases() {
            let got: Vec<_> = code_tokens(case.lang.as_deref(), &case.source)
                .into_iter()
                .map(|token| (token.kind, token.text))
                .collect();
            assert_eq!(got, case.tokens, "{}", case.what);
        }
    }

    #[test]
    fn never_changes_a_character_wherever_the_code_breaks_off() {
        assert!(!LANGUAGES.is_empty(), "codeLanguages.json does not parse");
        for language in LANGUAGES.iter() {
            for case in cases() {
                for (end, _) in case.source.char_indices() {
                    let part = &case.source[..end];
                    let joined: String = code_tokens(Some(&language.names[0]), part)
                        .into_iter()
                        .map(|token| token.text)
                        .collect();
                    assert_eq!(joined, part, "{}", language.names[0]);
                }
            }
        }
    }
}
