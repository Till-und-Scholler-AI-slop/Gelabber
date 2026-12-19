//! Which links of a message get a preview: the server's reading of the web
//! client's `previewLinks` (`web/src/messages/markdown.ts`). Bare `http(s)`
//! links count, and those behind a text (`[text](url)`, GEL-333), also in
//! `||spoilers||`, whose cards the clients cover (GEL-112); links in code and
//! in `<url>` brackets (Discord's "no preview") do not. At most
//! [`MAX_PER_MESSAGE`], in order, without duplicates.

use url::Url;

use crate::messages::tokens::token_at;

pub const MAX_PER_MESSAGE: usize = 3;

/// A link of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: Url,
    /// Every place it stands at is inside `||…||`.
    pub spoiler: bool,
}

pub fn preview_urls(content: &str) -> Vec<Url> {
    preview_links(content)
        .into_iter()
        .map(|link| link.url)
        .collect()
}

/// The links that get a preview.
pub fn preview_links(content: &str) -> Vec<Link> {
    let chars: Vec<char> = content.chars().collect();
    let spoilers = spoiler_spans(&chars);
    let mut found: Vec<Link> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if let Some(end) = plain_end(&chars, i) {
            i = end;
            continue;
        }
        let Some((url, len)) = link_at(&chars, i) else {
            i += 1;
            continue;
        };
        let spoiler = hidden_at(&spoilers, i);
        i += len;
        let Some(url) = url else { continue };
        if let Some(known) = found.iter_mut().find(|link| link.url == url) {
            known.spoiler &= spoiler;
        } else if found.len() < MAX_PER_MESSAGE {
            found.push(Link { url, spoiler });
        }
    }
    found
}

/// Every http(s) address the search counts as a link (`has:link`, GEL-141),
/// also in code, in `<…>` and glued to a word, each once and in order.
pub fn addresses(content: &str) -> Vec<Link> {
    let chars: Vec<char> = content.chars().collect();
    let spoilers = spoiler_spans(&chars);
    // A code span's closing backtick is no part of the address in it.
    let open: Vec<char> = chars
        .iter()
        .map(|c| if *c == '`' { ' ' } else { *c })
        .collect();
    let mut found: Vec<Link> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (url, len) = match masked_link(&chars, i) {
            Some(link) => (link.target, link.len),
            None => match url_at(&open, i) {
                Some(bare) => bare,
                None => {
                    i += 1;
                    continue;
                }
            },
        };
        let spoiler = hidden_at(&spoilers, i);
        i += len;
        if url.scheme() == "mailto" {
            continue;
        }
        if let Some(known) = found.iter_mut().find(|link| link.url == url) {
            known.spoiler &= spoiler;
        } else {
            found.push(Link { url, spoiler });
        }
    }
    found
}

fn hidden_at(spoilers: &[(usize, usize)], i: usize) -> bool {
    spoilers.iter().any(|(from, to)| (*from..*to).contains(&i))
}

/// `content` with each `||…||` as `▒▒▒`, code blocks in it included; an
/// unpaired `||` stays as typed.
pub fn mask_spoilers(content: &str) -> String {
    let chars: Vec<char> = content.chars().collect();
    let mut out = String::with_capacity(content.len());
    let mut at = 0;
    for (from, to) in spoiler_spans(&chars) {
        out.extend(&chars[at..from]);
        out.push_str("▒▒▒");
        at = to;
    }
    out.extend(&chars[at..]);
    out
}

/// Where each `||…||` is, marks included: as in the clients, none opens or
/// closes inside an escape, code or a link, and an empty one is text.
fn spoiler_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut open: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        if let Some(end) = plain_end(chars, i) {
            i = end;
            continue;
        }
        if !starts_with(chars, i, "||") {
            i += link_at(chars, i).map_or(1, |(_, len)| len);
            continue;
        }
        match open {
            // `||||`: the first `|` is text.
            Some(from) if from + 2 == i => {
                open = Some(from + 1);
                i += 1;
            }
            Some(from) => {
                spans.push((from, i + 2));
                open = None;
                i += 2;
            }
            None => {
                open = Some(i);
                i += 2;
            }
        }
    }
    spans
}

/// Where an escape, code or a `<url>` at `i` ends: nothing in it is a
/// spoiler's mark or gets a preview.
fn plain_end(chars: &[char], i: usize) -> Option<usize> {
    let c = chars[i];
    if c == '\\'
        && chars
            .get(i + 1)
            .is_some_and(|n| !n.is_alphanumeric() && !n.is_whitespace())
    {
        return Some(i + 2);
    }
    if starts_with(chars, i, "```")
        && let Some(end) = find(chars, i + 3, "```")
    {
        return Some(end + 3);
    }
    match c {
        '`' => {
            let run = run_length(chars, i, '`');
            Some(code_span_end(chars, i, run).unwrap_or(i + run))
        }
        '<' => angle_link(chars, i).map(|len| i + len),
        _ => None,
    }
}

/// The link at `i`, with its own text or bare: the address a preview may
/// show, and the link's length.
fn link_at(chars: &[char], i: usize) -> Option<(Option<Url>, usize)> {
    if let Some(link) = masked_link(chars, i) {
        let len = link.len;
        return Some((link.shown_target(), len));
    }
    bare_url(chars, i).map(|(url, len)| (Some(url), len))
}

/// The text the web client shows as plain prose: code blocks, code spans and
/// links (bare, in `<…>` or behind a text) each become one space, the rest stays as typed,
/// escapes included. Mentions read this (`messages/mentions.rs`), so a ping
/// is highlighted exactly where it reaches someone: `@here` inside a link is
/// part of the link, `ftp://x/?q=@here` is no link and pings.
pub fn prose(content: &str) -> String {
    let chars: Vec<char> = content.chars().collect();
    let mut out = String::with_capacity(content.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\'
            && chars
                .get(i + 1)
                .is_some_and(|n| !n.is_alphanumeric() && !n.is_whitespace())
        {
            out.push(c);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        let skip = if starts_with(&chars, i, "```")
            && let Some(end) = find(&chars, i + 3, "```")
        {
            Some(end + 3 - i)
        } else if c == '`' {
            let run = run_length(&chars, i, '`');
            match code_span_end(&chars, i, run) {
                Some(end) => Some(end - i),
                // An unclosed run of backticks is plain text.
                None => {
                    out.extend(&chars[i..i + run]);
                    i += run;
                    continue;
                }
            }
        } else if c == '<' {
            angle_link(&chars, i)
        } else {
            masked_link(&chars, i)
                .map(|link| link.len)
                .or_else(|| bare_url(&chars, i).map(|(_, len)| len))
        };
        match skip {
            Some(len) => {
                out.push(' ');
                i += len;
            }
            None => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The message without the marks that start a heading, small text or a list
/// item, and with links that have their own text as that text (GEL-333), for
/// places that show one line of it. Code and quotes keep their lines.
pub fn unmarked(content: &str) -> String {
    let chars: Vec<char> = content.chars().collect();
    let mut out = String::with_capacity(content.len());
    let mut i = 0;
    let mut line_start = true;
    let mut in_list = false;
    let mut quoted = false;
    while i < chars.len() {
        if std::mem::take(&mut line_start) && !quoted {
            quoted = starts_with(&chars, i, ">>> ");
            let mark = line_mark(&chars, i, in_list).filter(|_| !quoted);
            in_list = mark.is_some_and(|(_, item)| item);
            if let Some((len, _)) = mark {
                i += len;
                continue;
            }
        }
        // What is copied as it is: an escape, code, one character.
        let mut len = 1;
        if chars[i] == '\\' && chars.get(i + 1).is_some_and(char::is_ascii_punctuation) {
            len = 2;
        } else if starts_with(&chars, i, "```")
            && let Some(end) = find(&chars, i + 3, "```")
        {
            len = end + 3 - i;
        } else if chars[i] == '`' {
            let run = run_length(&chars, i, '`');
            len = code_span_end(&chars, i, run).map_or(run, |end| end - i);
        } else if let Some(link) = masked_link(&chars, i) {
            out.extend(link.label);
            i += link.len;
            continue;
        }
        out.extend(&chars[i..i + len]);
        line_start = len == 1 && chars[i] == '\n';
        i += len;
    }
    out
}

/// The length of `# `, `-# `, `- `, `* ` or `1. ` at the start of a line,
/// and whether it makes a list item; an indented one only below an item.
fn line_mark(chars: &[char], start: usize, in_list: bool) -> Option<(usize, bool)> {
    let count =
        |from: usize, of: fn(&char) -> bool| chars[from..].iter().take_while(|c| of(c)).count();
    let hashes = count(start, |c| *c == '#');
    let (mark, item) = if (1..=3).contains(&hashes) {
        (hashes, false)
    } else if starts_with(chars, start, "-#") {
        (2, false)
    } else {
        let indent = count(start, |c| matches!(c, ' ' | '\t'));
        if indent > 0 && !in_list {
            return None;
        }
        let digits = count(start + indent, char::is_ascii_digit);
        let sign = chars.get(start + indent + digits)?;
        let marked = match digits {
            0 => matches!(sign, '-' | '*'),
            1..=9 => *sign == '.',
            _ => false,
        };
        if !marked {
            return None;
        }
        (indent + digits + 1, true)
    };
    let spaces = count(start + mark, |c| *c == ' ');
    let text = chars.get(start + mark + spaces).filter(|c| **c != '\n');
    (spaces > 0 && text.is_some()).then_some((mark + spaces, item))
}

/// `[text](url)` or `[text](<url>)`, the latter without a preview.
struct MaskedLink<'a> {
    label: &'a [char],
    target: Url,
    suppressed: bool,
    len: usize,
}

impl MaskedLink<'_> {
    /// The address a preview may show.
    fn shown_target(self) -> Option<Url> {
        Some(self.target).filter(|url| !self.suppressed && url.scheme() != "mailto")
    }
}

/// Whether a mention, a channel or a time stands in `label`.
fn holds_token(label: &[char]) -> bool {
    let label: String = label.iter().collect();
    label
        .match_indices('<')
        .any(|(i, _)| token_at(&label[i..]).is_some())
}

/// The link with its own text at `i`, by the clients' rules (`maskedLinkAt`
/// in `web/src/messages/markdown.ts`): one line without further brackets,
/// with something to see, no token and no spoiler in it.
fn masked_link(chars: &[char], i: usize) -> Option<MaskedLink<'_>> {
    if chars[i] != '[' {
        return None;
    }
    let mut end = i + 1;
    loop {
        match chars.get(end)? {
            ']' => break,
            '[' | '\n' => return None,
            '\\' if *chars.get(end + 1)? == '\n' => return None,
            '\\' => end += 2,
            _ => end += 1,
        }
    }
    let label = &chars[i + 1..end];
    if label.iter().all(|c| invisible(*c))
        || label
            .windows(2)
            .any(|pair| matches!(pair, ['|', '|'] | ['<', '@']))
        || holds_token(label)
        || chars.get(end + 1) != Some(&'(')
    {
        return None;
    }
    let suppressed = chars.get(end + 2) == Some(&'<');
    let from = end + 2 + usize::from(suppressed);
    // Up to the `)` that no `(` in the address opened.
    let mut open = 0;
    let target: String = chars
        .get(from..)?
        .iter()
        .take(2048)
        .take_while(|c| {
            match c {
                '(' => open += 1,
                ')' => open -= 1,
                _ => {}
            }
            !c.is_whitespace() && !matches!(c, '<' | '>' | '"') && (suppressed || open >= 0)
        })
        .collect();
    let after = from + target.chars().count();
    let close = if suppressed { ">)" } else { ")" };
    if !starts_with(chars, after, close) {
        return None;
    }
    let lower = target.to_ascii_lowercase();
    let target = Url::parse(&target).ok()?;
    let leads = if lower.starts_with("http://") || lower.starts_with("https://") {
        target.has_host()
    } else {
        lower.starts_with("mailto:") && !target.path().is_empty()
    };
    leads.then(|| MaskedLink {
        label,
        target,
        suppressed,
        len: after + close.len() - i,
    })
}

/// White space and characters that draw nothing: Unicode's
/// `Default_Ignorable_Code_Point` and the empty Braille pattern.
fn invisible(c: char) -> bool {
    c.is_whitespace()
        || matches!(c as u32,
            0xAD | 0x34F | 0x61C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F
                | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x2800 | 0x3164
                | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

fn starts_with(chars: &[char], i: usize, pat: &str) -> bool {
    (i..)
        .zip(pat.chars())
        .all(|(j, p)| chars.get(j) == Some(&p))
}

fn find(chars: &[char], from: usize, pat: &str) -> Option<usize> {
    (from..chars.len()).find(|&j| starts_with(chars, j, pat))
}

fn run_length(chars: &[char], i: usize, ch: char) -> usize {
    chars[i..].iter().take_while(|c| **c == ch).count()
}

fn code_span_end(chars: &[char], i: usize, run: usize) -> Option<usize> {
    let mut j = i + run;
    while j < chars.len() {
        if chars[j] == '`' {
            let len = run_length(chars, j, '`');
            if len == run {
                return Some(j + len);
            }
            j += len;
        } else {
            j += 1;
        }
    }
    None
}

/// `<https://…>`, `<http://…>` or `<mailto:…>`: its length in chars.
fn angle_link(chars: &[char], i: usize) -> Option<usize> {
    let rest: String = chars[i + 1..].iter().take(2048).collect();
    let lower = rest.to_ascii_lowercase();
    if !["https://", "http://", "mailto:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return None;
    }
    let body = rest
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, '<' | '>' | '"'))
        .count();
    (rest.chars().nth(body) == Some('>')).then_some(body + 2)
}

/// A bare link at `i`: not glued to a preceding letter or digit.
fn bare_url(chars: &[char], i: usize) -> Option<(Url, usize)> {
    if i > 0 && chars[i - 1].is_alphanumeric() {
        return None;
    }
    url_at(chars, i)
}

/// The http(s) address at `i`, trailing punctuation and unbalanced closing
/// brackets left out.
fn url_at(chars: &[char], i: usize) -> Option<(Url, usize)> {
    if !matches!(chars[i], 'h' | 'H') {
        return None;
    }
    let head: String = chars[i..]
        .iter()
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    if !head.starts_with("http://") && !head.starts_with("https://") {
        return None;
    }
    let mut end = i;
    while end < chars.len()
        && end - i < 2048
        && !chars[end].is_whitespace()
        && !matches!(chars[end], '<' | '>' | '"')
    {
        end += 1;
    }
    loop {
        let &c = chars.get(end.wrapping_sub(1)).filter(|_| end > i)?;
        if ".,:;!?'\"*_~|".contains(c) {
            end -= 1;
            continue;
        }
        let open = match c {
            ')' => Some('('),
            ']' => Some('['),
            _ => None,
        };
        if let Some(open) = open {
            let span = &chars[i..end];
            let closes = span.iter().filter(|x| **x == c).count();
            let opens = span.iter().filter(|x| **x == open).count();
            if closes > opens {
                end -= 1;
                continue;
            }
        }
        break;
    }
    let text: String = chars[i..end].iter().collect();
    let url = Url::parse(&text).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return None;
    }
    Some((url, end - i))
}

#[cfg(test)]
mod tests {
    use super::{addresses, mask_spoilers, preview_links, preview_urls, unmarked};

    fn urls(content: &str) -> Vec<String> {
        preview_urls(content)
            .into_iter()
            .map(String::from)
            .collect()
    }

    #[test]
    fn takes_bare_links_in_order_without_duplicates() {
        assert_eq!(
            urls(
                "a https://a.example/x, (https://en.wikipedia.org/wiki/Foo_(bar)) https://a.example/x"
            ),
            [
                "https://a.example/x",
                "https://en.wikipedia.org/wiki/Foo_(bar)"
            ]
        );
        assert_eq!(urls("**https://b.example/**"), ["https://b.example/"]);
    }

    #[test]
    fn stops_at_three() {
        assert_eq!(
            urls("https://a.example https://b.example https://c.example https://d.example").len(),
            3
        );
    }

    #[test]
    fn skips_code_and_suppressed_links() {
        assert!(
            urls("`https://a.example` ```\nhttps://b.example\n``` ||`https://c.example`|| <https://d.example>")
                .is_empty()
        );
        assert!(urls("xhttps://a.example \\https://b.example").len() == 1);
    }

    #[test]
    fn addresses_are_what_the_link_filter_finds() {
        let found = |content: &str| -> Vec<(String, bool)> {
            addresses(content)
                .into_iter()
                .map(|link| (link.url.into(), link.spoiler))
                .collect()
        };
        let link = |host: &str, spoiler| (format!("https://{host}.example/"), spoiler);
        assert_eq!(
            found(
                "`https://a.example` <https://b.example> xhttps://c.example, [https://x.example](https://d.example) ||https://e.example|| https://a.example"
            ),
            [
                link("a", false),
                link("b", false),
                link("c", false),
                link("d", false),
                link("e", true)
            ]
        );
        // Open once is open.
        assert_eq!(
            found("||https://a.example|| https://a.example"),
            [link("a", false)]
        );
        assert!(found("https:// [mail](mailto:a@b.example) ftp://a.example").is_empty());
    }

    #[test]
    fn ignores_other_schemes() {
        assert!(urls("ftp://a.example javascript:alert(1) mailto:a@b.example").is_empty());
        assert!(urls("https:// http://").is_empty());
    }

    /// The cases of `previewLinks` in `web/src/messages/markdown.test.ts`.
    #[test]
    fn agrees_with_the_web_client() {
        let links = |content: &str| -> Vec<(String, bool)> {
            preview_links(content)
                .into_iter()
                .map(|link| (link.url.into(), link.spoiler))
                .collect()
        };
        let link = |host: &str, spoiler| (format!("https://{host}.example/"), spoiler);
        assert_eq!(
            links(
                "https://a.example <https://b.example> ||https://c.example|| `https://d.example` https://a.example https://e.example https://f.example https://g.example\n```\nhttps://h.example\n```"
            ),
            [link("a", false), link("c", true), link("e", false)]
        );
        // Open once is open, wherever else it stands.
        assert_eq!(
            links(
                "||https://a.example [b](https://b.example)|| https://c.example https://d.example https://a.example"
            ),
            [link("a", false), link("b", true), link("c", false)]
        );
        assert_eq!(
            links("||```\na || b\n``` https://a.example|| https://b.example ||https://c.example"),
            [link("a", true), link("b", false), link("c", false)]
        );
    }

    #[test]
    fn a_spoiler_is_masked_with_the_code_in_it() {
        for (content, masked) in [
            ("a ||b|| c", "a ▒▒▒ c"),
            ("||```\nx || y\n```||", "▒▒▒"),
            ("||`a||b` c|| d", "▒▒▒ d"),
            ("`||a||` \\||b||", "`||a||` \\||b||"),
            ("a || b", "a || b"),
            ("|||| ||a||", "|▒▒▒a||"),
        ] {
            assert_eq!(mask_spoilers(content), masked, "{content:?}");
        }
    }

    /// GEL-338: a channel or a time is no address, and a link's text holds
    /// none, as in the web client.
    #[test]
    fn channels_and_times_are_no_links() {
        let channel = "<#0190f7a2-0000-7000-8000-00000000000a>";
        for token in [channel, "<t:1795287600>", "<t:1795287600:R>"] {
            assert!(urls(&format!("{token} a{token}b")).is_empty());
            let linked = format!("[zu {token}](https://a.example/r)");
            assert_eq!(unmarked(&linked), linked);
        }
        assert_eq!(unmarked("[<t:x>](https://a.example/r)"), "<t:x>");
    }

    /// GEL-333: the address behind a link's own text, never one in the text.
    #[test]
    fn reads_the_address_behind_a_links_text() {
        assert_eq!(
            urls(
                "# [die Regeln](https://a.example/r) [https://x.example/y](https://b.example/z_(1))"
            ),
            ["https://a.example/r", "https://b.example/z_(1)"]
        );
        assert!(
            urls("[a](<https://a.example>) `[c](https://c.example)` [d](mailto:d@d.example)")
                .is_empty()
        );
        // No link: the address is a bare one.
        for text in ["\u{200b}", "||a||", "a\nb", ""] {
            assert_eq!(
                urls(&format!("[{text}](https://a.example/)")),
                ["https://a.example/"],
                "{text:?}"
            );
        }
    }

    #[test]
    fn unmarked_text_is_without_line_marks_and_addresses() {
        for (content, line) in [
            ("# Eins\n### Drei\n-# klein", "Eins\nDrei\nklein"),
            ("- a\n  * b\n3. c", "a\nb\nc"),
            (
                "#a\n#### b\n- \n1234567890. c",
                "#a\n#### b\n- \n1234567890. c",
            ),
            ("  - a\nText\n  - b", "  - a\nText\n  - b"),
            ("> # a\n- b\n>>> # c\n# d", "> # a\nb\n>>> # c\n# d"),
            ("```\n# a\n```\n`- b`\n\\# c", "```\n# a\n```\n`- b`\n\\# c"),
            (
                "- [die **Regeln**](https://a.example/r), [x](javascript:1)",
                "die **Regeln**, [x](javascript:1)",
            ),
        ] {
            assert_eq!(unmarked(content), line, "{content:?}");
        }
    }
}
