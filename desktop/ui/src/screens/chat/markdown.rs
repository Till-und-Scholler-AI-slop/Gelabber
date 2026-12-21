//! Message markdown, ported 1:1 from web/src/messages/markdown.ts: the
//! Discord-flavoured subset parsed into a small tree. Both are held to the
//! trees in web/src/messages/markdown.cases.json, and a profile's "About
//! me" ([`parse_profile_text`]) to web/src/messages/profileText.cases.json.
//! Indices are chars
//! (code points) where the web counts UTF-16 units; both agree outside
//! astral characters, which no rule here looks at.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;

use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Strong(Vec<Inline>),
    Em(Vec<Inline>),
    Underline(Vec<Inline>),
    Strike(Vec<Inline>),
    Spoiler(Vec<Inline>),
    Code(String),
    Link {
        href: String,
        text: String,
        suppressed: bool,
    },
    /// A lower-cased user id.
    Mention(String),
    /// A lower-cased role id (`<@&id>`, GEL-107).
    RoleMention(String),
    Everyone,
    Here,
    /// A lower-cased channel id (`<#id>`, GEL-338).
    Channel(String),
    /// `<t:unix>` and `<t:unix:style>` (GEL-338), in Unix seconds.
    Time {
        at: i64,
        style: TimeStyle,
    },
    /// `<:name:id>` (GEL-349): a server's own emoji, with the name it had
    /// when it was written.
    Emoji {
        id: Uuid,
        name: String,
    },
}

/// How a message writes a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeStyle {
    /// "20:00".
    Clock,
    /// "Fr., 20. Nov., 20:00".
    Date,
    /// "in 2 Stunden".
    Relative,
}

impl TimeStyle {
    /// What a token holds for it.
    pub fn mark(self) -> char {
        match self {
            Self::Clock => 't',
            Self::Date => 'f',
            Self::Relative => 'R',
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Quote(Vec<Inline>),
    /// `# ` to `### `: its level, 1 to 3.
    Heading(u8, Vec<Inline>),
    /// `-# `: small muted text.
    Subtext(Vec<Inline>),
    List(List),
    CodeBlock {
        lang: Option<String>,
        text: String,
    },
    /// `||…||` around a code block (GEL-112); none of its blocks is another
    /// one.
    Spoiler(Vec<Block>),
}

/// A list's first number as typed; `None` for bullets.
type ListStart = Option<u32>;

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub start: ListStart,
    pub items: Vec<ListItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub children: Vec<Inline>,
    pub lists: Vec<SubList>,
}

/// A list inside a list's item; it holds no further list.
#[derive(Clone, Debug, PartialEq)]
pub struct SubList {
    pub start: ListStart,
    pub items: Vec<Vec<Inline>>,
}

impl Block {
    /// The runs of inline text a block holds, in reading order; none of
    /// code. Those of a spoiler are inline spoilers, so that they stay hidden.
    pub fn inline_runs(&self) -> Vec<Cow<'_, [Inline]>> {
        match self {
            Self::Paragraph(nodes)
            | Self::Quote(nodes)
            | Self::Heading(_, nodes)
            | Self::Subtext(nodes) => vec![nodes.into()],
            Self::List(list) => list
                .items
                .iter()
                .flat_map(|item| {
                    let nested = item.lists.iter().flat_map(|list| &list.items);
                    std::iter::once(&item.children).chain(nested)
                })
                .map(Cow::from)
                .collect(),
            Self::CodeBlock { .. } => Vec::new(),
            Self::Spoiler(blocks) => blocks
                .iter()
                .flat_map(Self::inline_runs)
                .map(|run| vec![Inline::Spoiler(run.into_owned())].into())
                .collect(),
        }
    }
}

const MAX_DEPTH: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Strong,
    Underline,
    Strike,
    Spoiler,
    EmStar,
    EmUnderscore,
}

impl Mark {
    fn text(self) -> &'static str {
        match self {
            Self::Strong => "**",
            Self::Underline => "__",
            Self::Strike => "~~",
            Self::Spoiler => "||",
            Self::EmStar => "*",
            Self::EmUnderscore => "_",
        }
    }

    fn piece(self) -> Piece {
        match self {
            Self::Strong => Piece::Strong,
            Self::Underline => Piece::Underline,
            Self::Strike => Piece::Strike,
            Self::Spoiler => Piece::Spoiler,
            Self::EmStar | Self::EmUnderscore => Piece::Em,
        }
    }

    fn node(self, children: Vec<Inline>) -> Inline {
        match self {
            Self::Strong => Inline::Strong(children),
            Self::Underline => Inline::Underline(children),
            Self::Strike => Inline::Strike(children),
            Self::Spoiler => Inline::Spoiler(children),
            Self::EmStar | Self::EmUnderscore => Inline::Em(children),
        }
    }
}

// Longer marks first, so `**` is bold before it is tried as two italics.
const MARKS: [Mark; 6] = [
    Mark::Strong,
    Mark::Underline,
    Mark::Strike,
    Mark::Spoiler,
    Mark::EmStar,
    Mark::EmUnderscore,
];

fn is_space(c: char) -> bool {
    c.is_whitespace()
}

fn is_alnum(c: char) -> bool {
    c.is_alphanumeric()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn starts_with(src: &[char], i: usize, pat: &str) -> bool {
    let n = pat.chars().count();
    src.len() >= i + n && src[i..i + n].iter().copied().eq(pat.chars())
}

fn starts_with_ci(src: &[char], i: usize, pat: &str) -> bool {
    let n = pat.chars().count();
    src.len() >= i + n
        && src[i..i + n]
            .iter()
            .map(|c| c.to_ascii_lowercase())
            .eq(pat.chars())
}

fn find(src: &[char], from: usize, pat: &str) -> Option<usize> {
    (from..src.len()).find(|&i| starts_with(src, i, pat))
}

fn string(src: &[char]) -> String {
    src.iter().collect()
}

/// What the parser tells its listener it found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// A mark, a fence with its language or what starts a marked line.
    Mark,
    Strong,
    Em,
    Underline,
    Strike,
    Spoiler,
    Code,
    /// A mention, channel, time or server emoji written as its token.
    Token,
    /// `@everyone` or `@here`.
    Keyword,
}

/// Told where in the source, in chars, the parser finds what (a draft's
/// look is made of it, GEL-336).
pub type Listener<'a> = &'a mut dyn FnMut(Range<usize>, Piece);

/// A message reads everything; a profile's "About me" only the inline
/// formatting and links, and keeps tokens, `@everyone` and ``` as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    Message,
    Profile,
}

/// "About me" on a profile card (GEL-87): one paragraph of bold, italic,
/// underline, strike, code, spoilers and links. Headings, lists, quotes,
/// code blocks, mentions, channels, times and a server's own emoji stay as
/// typed.
pub fn parse_profile_text(src: &str) -> Vec<Block> {
    if src.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = src.chars().collect();
    let children = inline(&chars, 0, &mut |_, _| {}, Reading::Profile);
    vec![Block::Paragraph(children)]
}

/// The message as blocks; an empty message has none.
pub fn parse_message(src: &str) -> Vec<Block> {
    let src: Vec<char> = src.chars().collect();
    parse_told(&src, &mut |_, _| {})
}

/// [`parse_message`], telling `tell` what it finds.
pub fn parse_told(src: &[char], tell: Listener) -> Vec<Block> {
    let mut blocks = Vec::new();
    for part in message_parts(src) {
        let code = match part.kind {
            PartKind::Code(code) => code,
            PartKind::Text => {
                let text = string(&src[part.from..part.to]);
                push_text(&mut blocks, &text, &mut |at, piece| {
                    tell(part.from + at.start..part.from + at.end, piece);
                });
                continue;
            }
            PartKind::Spoiler(inner) => {
                let from = inner.start;
                tell(from - 2..from, Piece::Mark);
                tell(inner.clone(), Piece::Spoiler);
                tell(inner.end..inner.end + 2, Piece::Mark);
                let inside = parse_told(&src[inner], &mut |at, piece| {
                    tell(from + at.start..from + at.end, piece);
                });
                blocks.push(Block::Spoiler(inside));
                continue;
            }
        };
        if let Block::CodeBlock { lang, .. } = &code {
            let fence = part.from + usize::from(src[part.from] == '\n');
            let body = fence + 3 + lang.as_ref().map_or(0, |lang| lang.chars().count());
            tell(fence..body, Piece::Mark);
            tell(body..part.to - 3, Piece::Code);
            tell(part.to - 3..part.to, Piece::Mark);
        }
        blocks.push(code);
    }
    blocks
}

/// A stretch of a message.
struct Part {
    kind: PartKind,
    from: usize,
    to: usize,
}

enum PartKind {
    Text,
    /// A ``` block.
    Code(Block),
    /// A spoiler around one, with where its text is.
    Spoiler(Range<usize>),
}

/// `src` cut at its ``` blocks and the spoilers that hold some: each one,
/// and the text between them (its line breaks beside a block left out).
fn message_parts(src: &[char]) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut from = 0;
    let mut i = 0;
    // No `||` from here on closes.
    let mut unclosed = false;
    // Where the code span or link around `i` ends: no spoiler opens in it.
    let mut atom = 0;
    while i < src.len() {
        if src[i] == '\\' {
            // The inline pass drops the backslash.
            i += 2;
            continue;
        }
        let mut block = fence_at(src, i).map(|(code, end)| (PartKind::Code(code), end));
        if block.is_none() && !unclosed && i >= atom {
            atom = atom_end(src, i);
            if atom == i && starts_with(src, i, "||") {
                match spoiler_at(src, i) {
                    None => unclosed = true,
                    Some((end, true)) => block = Some((PartKind::Spoiler(i + 2..end - 2), end)),
                    Some((end, false)) if end > i + 4 => {
                        // The inline pass hides this one.
                        i = end;
                        continue;
                    }
                    Some(_) => {}
                }
            }
        }
        let Some((kind, end)) = block else {
            i += 1;
            continue;
        };
        let start = if i > from && src[i - 1] == '\n' {
            i - 1
        } else {
            i
        };
        parts.push(Part {
            kind: PartKind::Text,
            from,
            to: start,
        });
        parts.push(Part {
            kind,
            from: start,
            to: end,
        });
        i = end + usize::from(src.get(end) == Some(&'\n'));
        from = i;
    }
    parts.push(Part {
        kind: PartKind::Text,
        from,
        to: src.len(),
    });
    parts
}

/// The ``` block at `i` and where it ends.
fn fence_at(src: &[char], i: usize) -> Option<(Block, usize)> {
    if !starts_with(src, i, "```") {
        return None;
    }
    let close = find(src, i + 3, "```")?;
    Some((code_block(&src[i + 3..close])?, close + 3))
}

/// Where the `||…||` that opens at `i` ends, and whether a ``` block is in
/// it; `None` where nothing closes it.
fn spoiler_at(src: &[char], i: usize) -> Option<(usize, bool)> {
    let mut code = false;
    let mut j = i + 2;
    while j < src.len() {
        if let Some((_, end)) = fence_at(src, j) {
            code = true;
            j = end;
        } else if starts_with(src, j, "||") {
            return Some((j + 2, code));
        } else {
            j = atom_end(src, j).max(j + 1);
        }
    }
    None
}

fn code_block(body: &[char]) -> Option<Block> {
    // `^([A-Za-z0-9_+#.-]{1,32})\n`
    let lang_len = body
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || "_+#.-".contains(**c))
        .count();
    let lang = (1..=32).contains(&lang_len) && body.get(lang_len) == Some(&'\n');
    let mut text = if lang {
        string(&body[lang_len + 1..])
    } else {
        string(body)
    };
    if let Some(rest) = text.strip_prefix('\n') {
        text = rest.to_owned();
    }
    if let Some(rest) = text.strip_suffix('\n') {
        text = rest.to_owned();
    }
    if text.trim().is_empty() {
        return None;
    }
    Some(Block::CodeBlock {
        lang: lang.then(|| string(&body[..lang_len]).to_lowercase()),
        text,
    })
}

/// Text between code blocks, run by run.
fn push_text(blocks: &mut Vec<Block>, text: &str, tell: Listener) {
    // Whether the last run went into the list that ends `blocks`.
    let mut in_list = false;
    let mut next = 0;
    for run in line_runs(text) {
        let open = std::mem::replace(&mut in_list, run.is_item());
        let from = next;
        let to = from + run.length;
        next = to + 1;
        let (nested, start, children) = match run.content {
            Content::Paragraph(lines) => {
                let joined = lines.join("\n");
                if !joined.is_empty() {
                    blocks.push(Block::Paragraph(inline_at(&joined, from, tell)));
                }
                continue;
            }
            Content::Quote(lines) => {
                blocks.push(Block::Quote(quote_at(&lines, from, tell)));
                continue;
            }
            Content::Marked(marked) => {
                let text = to - marked.text().chars().count();
                tell(from..text, Piece::Mark);
                match marked {
                    MarkedLine::Heading(level, line) => {
                        tell(text..to, Piece::Strong);
                        blocks.push(Block::Heading(level, inline_at(line, text, tell)));
                        continue;
                    }
                    MarkedLine::Subtext(line) => {
                        blocks.push(Block::Subtext(inline_at(line, text, tell)));
                        continue;
                    }
                    MarkedLine::Item {
                        nested,
                        start,
                        text: line,
                    } => (nested, start, inline_at(line, text, tell)),
                }
            }
        };
        let same_kind = |other: ListStart| other.is_some() == start.is_some();
        let list = match blocks.last_mut() {
            Some(Block::List(list)) if open => Some(list),
            _ => None,
        };
        match list {
            Some(list) if nested => {
                let Some(item) = list.items.last_mut() else {
                    continue;
                };
                match item.lists.last_mut() {
                    Some(sub) if same_kind(sub.start) => sub.items.push(children),
                    _ => item.lists.push(SubList {
                        start,
                        items: vec![children],
                    }),
                }
            }
            Some(list) if same_kind(list.start) => list.items.push(ListItem {
                children,
                lists: Vec::new(),
            }),
            _ => blocks.push(Block::List(List {
                start,
                items: vec![ListItem {
                    children,
                    lists: Vec::new(),
                }],
            })),
        }
    }
}

/// The inline text of `text`, which starts at `from`.
fn inline_at(text: &str, from: usize, tell: Listener) -> Vec<Inline> {
    let chars: Vec<char> = text.chars().collect();
    inline(
        &chars,
        0,
        &mut |at, piece| {
            tell(from + at.start..from + at.end, piece);
        },
        Reading::Message,
    )
}

/// The inline text of a quote that starts at `from`, its lines joined
/// without their marks.
fn quote_at(lines: &[QuoteLine], from: usize, tell: Listener) -> Vec<Inline> {
    let mut joined = Vec::new();
    // Where each line's text starts, joined and in the source.
    let mut starts = Vec::new();
    let mut at = from;
    for line in lines {
        if !starts.is_empty() {
            joined.push('\n');
        }
        tell(at..at + line.prefix, Piece::Mark);
        at += line.prefix;
        starts.push((joined.len(), at));
        joined.extend(line.text.chars());
        at += joined.len() - starts[starts.len() - 1].0 + 1;
    }
    let source = |i: usize| {
        let line = starts.partition_point(|(start, _)| *start <= i) - 1;
        starts[line].1 + i - starts[line].0
    };
    inline(
        &joined,
        0,
        &mut |at, piece| {
            tell(source(at.start)..source(at.end - 1) + 1, piece);
        },
        Reading::Message,
    )
}

/// Lines that inline formatting reads as one.
struct Run<'a> {
    content: Content<'a>,
    /// Their chars as written, with the line breaks between them.
    length: usize,
}

/// A run's text, without the line marks.
enum Content<'a> {
    Paragraph(Vec<&'a str>),
    Quote(Vec<QuoteLine<'a>>),
    Marked(MarkedLine<'a>),
}

struct QuoteLine<'a> {
    /// How many chars quote it.
    prefix: usize,
    text: &'a str,
}

impl Run<'_> {
    fn is_item(&self) -> bool {
        matches!(self.content, Content::Marked(MarkedLine::Item { .. }))
    }
}

fn line_runs(text: &str) -> Vec<Run<'_>> {
    let mut runs: Vec<Run> = Vec::new();
    if text.is_empty() {
        return runs;
    }
    let held = held_lines(text);
    let mut rest = Some(text);
    let mut n = 0;
    while let Some(text) = rest {
        let (mut line, after) = match text.split_once('\n') {
            Some((line, after)) => (line, Some(after)),
            None => (text, None),
        };
        rest = after;
        let mut quoted = line.strip_prefix("> ");
        if let Some(all) = text.strip_prefix(">>> ") {
            // The rest of the message.
            (line, quoted, rest) = (text, Some(all), None);
        }
        let length = line.chars().count();
        let in_list = runs.last().is_some_and(Run::is_item);
        let marked = marked_line(line).filter(|marked| {
            quoted.is_none()
                && !held.contains(&n)
                && (in_list || !matches!(marked, MarkedLine::Item { nested: true, .. }))
        });
        n += 1;
        if let Some(marked) = marked {
            let content = Content::Marked(marked);
            runs.push(Run { content, length });
            continue;
        }
        let quoted = quoted.map(|text| QuoteLine {
            prefix: line.len() - text.len(),
            text,
        });
        let last = runs
            .last_mut()
            .map(|run| (&mut run.content, &mut run.length));
        match (quoted, last) {
            (Some(quoted), Some((Content::Quote(lines), so_far))) => {
                lines.push(quoted);
                *so_far += 1 + length;
            }
            (None, Some((Content::Paragraph(lines), so_far))) => {
                lines.push(line);
                *so_far += 1 + length;
            }
            (quoted, _) => {
                let content = match quoted {
                    Some(quoted) => Content::Quote(vec![quoted]),
                    None => Content::Paragraph(vec![line]),
                };
                runs.push(Run { content, length });
            }
        }
    }
    runs
}

enum MarkedLine<'a> {
    Heading(u8, &'a str),
    Subtext(&'a str),
    Item {
        nested: bool,
        start: ListStart,
        text: &'a str,
    },
}

impl<'a> MarkedLine<'a> {
    /// The line without its mark.
    fn text(&self) -> &'a str {
        match self {
            Self::Heading(_, text) | Self::Subtext(text) | Self::Item { text, .. } => text,
        }
    }
}

/// The line as a heading, subtext or list item; `None` when it is none.
fn marked_line(line: &str) -> Option<MarkedLine<'_>> {
    /// What follows a mark: at least one space, then something.
    fn after(rest: &str) -> Option<&str> {
        let text = rest.trim_start_matches(' ');
        (text.len() < rest.len() && !text.is_empty()).then_some(text)
    }
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    if hashes > 0 {
        let level = u8::try_from(hashes).ok().filter(|level| *level <= 3)?;
        return after(&line[hashes..]).map(|text| MarkedLine::Heading(level, text));
    }
    if let Some(text) = line.strip_prefix("-#").and_then(after) {
        return Some(MarkedLine::Subtext(text));
    }
    let body = line.trim_start_matches([' ', '\t']);
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let (start, rest) = if digits == 0 {
        (None, body.strip_prefix(['-', '*'])?)
    } else if digits <= 9 {
        let number = body[..digits].parse().ok()?;
        (Some(number), body[digits..].strip_prefix('.')?)
    } else {
        return None;
    };
    Some(MarkedLine::Item {
        nested: body.len() < line.len(),
        start,
        text: after(rest)?,
    })
}

/// How many characters make a line a quote, a heading, subtext or a list
/// item; 0 for a line of text. They are all ASCII.
pub fn line_prefix(line: &str) -> usize {
    if line.starts_with("> ") {
        return 2;
    }
    if line.starts_with(">>> ") {
        return 4;
    }
    marked_line(line).map_or(0, |marked| line.len() - marked.text().len())
}

/// The lines that share a spoiler or a code span with another line. They
/// stay text: cut into a block of its own, such a line would show what the
/// spoiler hides.
fn held_lines(src: &str) -> HashSet<usize> {
    let src: Vec<char> = src.chars().collect();
    let mut held = HashSet::new();
    let mut line = 0;
    let mut spoilers = true;
    let mut i = 0;
    while i < src.len() {
        let mut end = atom_end(&src, i);
        if spoilers && end == i && starts_with(&src, i, "||") {
            match find_closer(&src, i + 2, Mark::Spoiler) {
                None => spoilers = false,
                Some(close) if close > i + 2 => end = close + 2,
                Some(_) => {}
            }
        }
        let end = end.max(i + 1).min(src.len());
        let first = line;
        line += src[i..end].iter().filter(|c| **c == '\n').count();
        if line > first && matches!(src[i], '`' | '|') {
            held.extend(first..=line);
        }
        i = end;
    }
    held
}

/// Where `src` is prose (`proseSpans`): the stretches, in chars, outside
/// code blocks, code spans, links and characters escaped with a backslash.
/// The text of a `[text](url)` is prose too.
pub fn prose_spans(src: &[char]) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    for part in message_parts(src) {
        match part.kind {
            PartKind::Code(_) => continue,
            PartKind::Spoiler(inner) => {
                let from = inner.start;
                let inside = prose_spans(&src[inner]);
                spans.extend(inside.iter().map(|at| from + at.start..from + at.end));
                continue;
            }
            PartKind::Text => {}
        }
        let mut at = part.from;
        // A code span ends within its run.
        for run in line_runs(&string(&src[part.from..part.to])) {
            for span in prose_inline(&src[at..at + run.length]) {
                spans.push(at + span.start..at + span.end);
            }
            at += run.length + 1;
        }
    }
    spans
}

/// `prose_spans` of one run.
fn prose_inline(src: &[char]) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut from = 0;
    let mut i = 0;
    while i < src.len() {
        let masked = masked_link_at(src, i);
        let skipped = if escapes(src, i) {
            Some(2)
        } else if src[i] == '`' {
            let run = run_length(src, i, '`');
            match code_span_end(src, i, run) {
                Some(end) => Some(end - i),
                None => {
                    i += run;
                    continue;
                }
            }
        } else {
            masked
                .as_ref()
                .map(|link| link.len)
                .or_else(|| link_length_at(src, i))
        };
        match skipped {
            Some(length) => {
                if i > from {
                    spans.push(from..i);
                }
                let label = masked.iter().filter(|_| i >= from);
                for span in label.flat_map(|link| prose_inline(link.label)) {
                    spans.push(i + 1 + span.start..i + 1 + span.end);
                }
                i += length;
                from = from.max(i);
            }
            None => {
                // What only looks like an address stays as typed too: a
                // change could make it one.
                if let Some(end) = url_run_end(src, i) {
                    if i > from {
                        spans.push(from..i);
                    }
                    from = from.max(end);
                }
                i += 1;
            }
        }
    }
    if src.len() > from {
        spans.push(from..src.len());
    }
    spans
}

/// The length of the link without a text of its own at `i`, bare or
/// `<url>`.
fn link_length_at(src: &[char], i: usize) -> Option<usize> {
    let angle = (src[i] == '<')
        .then(|| angle_link_at(src, i))
        .flatten()
        .filter(|(raw, _)| safe_href(raw).is_some())
        .map(|(_, len)| len);
    angle.or_else(|| bare_url_at(src, i).map(|(raw, _)| raw.chars().count()))
}

/// Whether the backslash at `i` escapes the character after it.
fn escapes(src: &[char], i: usize) -> bool {
    src[i] == '\\'
        && src
            .get(i + 1)
            .is_some_and(|c| !is_alnum(*c) && !is_space(*c))
}

pub fn parse_inline(src: &str) -> Vec<Inline> {
    inline_at(src, 0, &mut |_, _| {})
}

fn inline(src: &[char], depth: usize, tell: Listener, reading: Reading) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut text = String::new();
    let push = |out: &mut Vec<Inline>, text: &mut String, node: Inline| {
        if !text.is_empty() {
            out.push(Inline::Text(std::mem::take(text)));
        }
        out.push(node);
    };
    let mut unclosed: Vec<Mark> = Vec::new();
    let mut i = 0;
    'outer: while i < src.len() {
        let c = src[i];
        if escapes(src, i) {
            text.push(src[i + 1]);
            i += 2;
            continue;
        }
        if c == '`' {
            let run = run_length(src, i, '`');
            if reading == Reading::Profile && run >= 3 {
                let to = code_span_end(src, i, run).unwrap_or(i + run);
                text.extend(&src[i..to]);
                i = to;
                continue;
            }
            match code_span_end(src, i, run) {
                None => {
                    text.extend(&src[i..i + run]);
                    i += run;
                }
                Some(end) => {
                    tell(i..i + run, Piece::Mark);
                    tell(i + run..end - run, Piece::Code);
                    tell(end - run..end, Piece::Mark);
                    let mut code = string(&src[i + run..end - run]);
                    if code.chars().count() > 2
                        && code.starts_with(' ')
                        && code.ends_with(' ')
                        && !code.trim().is_empty()
                    {
                        code = code[1..code.len() - 1].to_owned();
                    }
                    push(&mut out, &mut text, Inline::Code(code));
                    i = end;
                }
            }
            continue;
        }
        if c == '<' {
            if let Some((node, len)) = token_at(src, i) {
                if reading == Reading::Profile {
                    text.extend(&src[i..i + len]);
                    i += len;
                    continue;
                }
                tell(i..i + len, Piece::Token);
                push(&mut out, &mut text, node);
                i += len;
                continue;
            }
            if let Some((raw, len)) = angle_link_at(src, i)
                && let Some(href) = safe_href(&raw)
            {
                push(
                    &mut out,
                    &mut text,
                    Inline::Link {
                        href,
                        text: raw,
                        suppressed: true,
                    },
                );
                i += len;
                continue;
            }
        }
        if let Some(masked) = masked_link_at(src, i) {
            let mut shown = String::new();
            let label = inline(masked.label, depth + 1, &mut |_, _| {}, Reading::Message);
            text_of(&label, &mut shown);
            let link = Inline::Link {
                href: masked.href,
                text: shown,
                suppressed: masked.suppressed,
            };
            push(&mut out, &mut text, link);
            i += masked.len;
            continue;
        }
        if reading == Reading::Message && c == '@' && (i == 0 || !keyword_before(src[i - 1])) {
            for (word, node) in [("everyone", Inline::Everyone), ("here", Inline::Here)] {
                if starts_with(src, i + 1, word) {
                    let end = i + 1 + word.chars().count();
                    let blocked = src
                        .get(end)
                        .is_some_and(|n| n.is_alphanumeric() || "_@-".contains(*n));
                    if !blocked {
                        tell(i..end, Piece::Keyword);
                        push(&mut out, &mut text, node);
                        i = end;
                        continue 'outer;
                    }
                }
            }
        }
        if let Some((raw, href)) = bare_url_at(src, i) {
            let len = raw.chars().count();
            push(
                &mut out,
                &mut text,
                Inline::Link {
                    href,
                    text: raw,
                    suppressed: false,
                },
            );
            i += len;
            continue;
        }
        if depth < MAX_DEPTH {
            for mark in MARKS {
                if unclosed.contains(&mark) {
                    continue;
                }
                if !starts_with(src, i, mark.text()) || !opens(src, i, mark) {
                    continue;
                }
                let from = i + mark.text().len();
                let close = find_closer(src, from, mark);
                if close.is_none() {
                    unclosed.push(mark);
                }
                let Some(close) = close.filter(|&c| c > from) else {
                    continue;
                };
                let end = close + mark.text().len();
                tell(i..from, Piece::Mark);
                tell(from..close, mark.piece());
                tell(close..end, Piece::Mark);
                let children = inline(
                    &src[from..close],
                    depth + 1,
                    &mut |at, piece| {
                        tell(from + at.start..from + at.end, piece);
                    },
                    reading,
                );
                push(&mut out, &mut text, mark.node(children));
                i = end;
                continue 'outer;
            }
        }
        text.push(c);
        i += 1;
    }
    if !text.is_empty() {
        out.push(Inline::Text(text));
    }
    out
}

fn keyword_before(c: char) -> bool {
    c.is_alphanumeric() || "_@/-".contains(c)
}

fn opens(src: &[char], i: usize, mark: Mark) -> bool {
    let Some(&next) = src.get(i + mark.text().len()) else {
        return false;
    };
    match mark {
        Mark::EmStar => !is_space(next),
        Mark::EmUnderscore => !is_space(next) && (i == 0 || !is_word(src[i - 1])),
        _ => true,
    }
}

/// Where `mark` closes, scanning past escapes, code, links and tokens.
fn find_closer(src: &[char], from: usize, mark: Mark) -> Option<usize> {
    let text = mark.text();
    let single = text.len() == 1;
    let first = text.chars().next().unwrap_or('*');
    let mut j = from;
    while j < src.len() {
        let atom = atom_end(src, j);
        if atom > j {
            j = atom;
            continue;
        }
        if starts_with(src, j, text) {
            if single {
                // A double mark inside an italic is a nested bold or underline.
                if src.get(j + 1) == Some(&first) {
                    j += run_length(src, j, first);
                    continue;
                }
                if mark == Mark::EmStar && j > 0 && is_space(src[j - 1]) {
                    j += 1;
                    continue;
                }
                if mark == Mark::EmUnderscore && src.get(j + 1).is_some_and(|n| is_word(*n)) {
                    j += 1;
                    continue;
                }
                return Some(j);
            }
            if matches!(mark, Mark::Strong | Mark::Underline) {
                // `***a***`: the outer bold closes on the run's last two marks.
                return Some(j + run_length(src, j, first) - 2);
            }
            return Some(j);
        }
        j += 1;
    }
    None
}

/// Where an escape, code, link or token that starts at `i` ends: no mark
/// closes inside one. `i` when none starts there.
fn atom_end(src: &[char], i: usize) -> usize {
    match src[i] {
        '\\' => i + 2,
        '`' => {
            let run = run_length(src, i, '`');
            code_span_end(src, i, run).unwrap_or(i + run)
        }
        _ => {
            let len = token_at(src, i)
                .map(|(_, len)| len)
                .or_else(|| angle_link_at(src, i).map(|(_, len)| len))
                .or_else(|| masked_link_at(src, i).map(|link| link.len))
                .or_else(|| bare_url_at(src, i).map(|(raw, _)| raw.chars().count()));
            i + len.unwrap_or(0)
        }
    }
}

fn run_length(src: &[char], i: usize, ch: char) -> usize {
    src[i..].iter().take_while(|c| **c == ch).count()
}

/// The end of a code span opened by `run` backticks at `i`.
fn code_span_end(src: &[char], i: usize, run: usize) -> Option<usize> {
    let mut j = i + run;
    while j < src.len() {
        let next = (j..src.len()).find(|&k| src[k] == '`')?;
        let len = run_length(src, next, '`');
        if len == run {
            return Some(next + len);
        }
        j = next + len;
    }
    None
}

/// The mention, channel, time or server emoji written in `<…>` at `i`
/// (`tokenAt`), and its length.
pub fn token_at(src: &[char], i: usize) -> Option<(Inline, usize)> {
    if let Some(found) = time_at(src, i).or_else(|| emoji_token_at(src, i)) {
        return Some(found);
    }
    let named = |prefix: &str, node: fn(String) -> Inline| {
        let from = i + prefix.len();
        let (id, end) = starts_with(src, i, prefix).then(|| id_at(src, from))??;
        Some((node(id), end - i))
    };
    named("<@&", Inline::RoleMention)
        .or_else(|| named("<@", Inline::Mention))
        .or_else(|| named("<#", Inline::Channel))
}

/// `<t:unix>` or `<t:unix:style>` at `i`. Discord's other styles are dates
/// and times too.
fn time_at(src: &[char], i: usize) -> Option<(Inline, usize)> {
    if !starts_with(src, i, "<t:") {
        return None;
    }
    let mut end = i + 3;
    end += usize::from(src.get(end) == Some(&'-'));
    let digits = src[end..].iter().take_while(|c| c.is_ascii_digit()).count();
    if !(1..=12).contains(&digits) {
        return None;
    }
    end += digits;
    let at = string(&src[i + 3..end]).parse().ok()?;
    let mut style = TimeStyle::Date;
    if src.get(end) == Some(&':') {
        style = match src.get(end + 1)? {
            't' => TimeStyle::Clock,
            'R' => TimeStyle::Relative,
            'T' | 'd' | 'D' | 'f' | 'F' => TimeStyle::Date,
            _ => return None,
        };
        end += 2;
    }
    (src.get(end) == Some(&'>')).then_some((Inline::Time { at, style }, end + 1 - i))
}

/// `<:name:id>` at `i`: a name of 2 to 32 letters, digits and `_`.
fn emoji_token_at(src: &[char], i: usize) -> Option<(Inline, usize)> {
    if !starts_with(src, i, "<:") {
        return None;
    }
    let from = i + 2;
    let len = src[from..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
        .count();
    if !(2..=32).contains(&len) || src.get(from + len) != Some(&':') {
        return None;
    }
    let (id, end) = id_at(src, from + len + 1)?;
    let emoji = Inline::Emoji {
        id: Uuid::parse_str(&id).ok()?,
        name: string(&src[from..from + len]),
    };
    Some((emoji, end - i))
}

/// The lower-cased UUID at `from` and where its token ends, the `>`
/// included.
fn id_at(src: &[char], from: usize) -> Option<(String, usize)> {
    let groups = [8, 4, 4, 4, 12];
    let mut j = from;
    let mut id = String::new();
    for (n, len) in groups.iter().enumerate() {
        for _ in 0..*len {
            let c = *src.get(j)?;
            if !c.is_ascii_hexdigit() {
                return None;
            }
            id.push(c.to_ascii_lowercase());
            j += 1;
        }
        if n < 4 {
            if src.get(j) != Some(&'-') {
                return None;
            }
            id.push('-');
            j += 1;
        }
    }
    (src.get(j) == Some(&'>')).then_some((id, j + 1))
}

fn url_char(c: char) -> bool {
    !c.is_whitespace() && !"<>\"".contains(c)
}

/// `<http(s)://…>` or `<mailto:…>`: the inner text and the token length.
fn angle_link_at(src: &[char], i: usize) -> Option<(String, usize)> {
    if src.get(i) != Some(&'<') {
        return None;
    }
    let start = i + 1;
    let scheme = ["https://", "http://", "mailto:"]
        .iter()
        .find(|s| starts_with_ci(src, start, s))?;
    let mut j = start + scheme.len();
    let body = j;
    while j < src.len() && url_char(src[j]) {
        j += 1;
    }
    if j == body || src.get(j) != Some(&'>') {
        return None;
    }
    Some((string(&src[start..j]), j + 1 - i))
}

/// White space and characters that draw nothing (`INVISIBLE`): Unicode's
/// `Default_Ignorable_Code_Point` and the empty Braille pattern.
pub fn invisible(c: char) -> bool {
    c.is_whitespace()
        || matches!(c as u32,
            0xAD | 0x34F | 0x61C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F
                | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x2800 | 0x3164
                | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

struct Masked<'a> {
    label: &'a [char],
    href: String,
    suppressed: bool,
    len: usize,
}

/// `[text](url)` or `[text](<url>)` at `i`. Its text is one line without
/// further brackets, shows something, and holds no token and no spoiler:
/// those stay what they are, beside a plain link.
fn masked_link_at(src: &[char], i: usize) -> Option<Masked<'_>> {
    if src.get(i) != Some(&'[') {
        return None;
    }
    let mut end = i + 1;
    loop {
        match *src.get(end)? {
            ']' => break,
            '[' | '\n' => return None,
            '\\' if *src.get(end + 1)? == '\n' => return None,
            '\\' => end += 2,
            _ => end += 1,
        }
    }
    let label = &src[i + 1..end];
    if !starts_with(src, end, "](")
        || label.iter().all(|c| invisible(*c))
        || label
            .windows(2)
            .any(|w| matches!(w, ['|', '|'] | ['<', '@']))
        || (0..label.len()).any(|at| token_at(label, at).is_some())
    {
        return None;
    }
    let suppressed = src.get(end + 2) == Some(&'<');
    let from = end + 2 + usize::from(suppressed);
    let schemes = ["https://", "http://", "mailto:"];
    if !schemes.iter().any(|s| starts_with_ci(src, from, s)) {
        return None;
    }
    let mut open = 0;
    let len = src[from..]
        .iter()
        .take(2048)
        .take_while(|c| {
            match c {
                '(' => open += 1,
                ')' => open -= 1,
                _ => {}
            }
            url_char(**c) && (suppressed || open >= 0)
        })
        .count();
    let close = if suppressed { ">)" } else { ")" };
    if !starts_with(src, from + len, close) {
        return None;
    }
    Some(Masked {
        label,
        href: safe_href(&string(&src[from..from + len]))?,
        suppressed,
        len: from + len + close.len() - i,
    })
}

/// Where what starts like a bare http(s) URL at `i` ends: at the next space.
fn url_run_end(src: &[char], i: usize) -> Option<usize> {
    let c = *src.get(i)?;
    if c != 'h' && c != 'H' {
        return None;
    }
    if i > 0 && is_alnum(src[i - 1]) {
        return None;
    }
    let scheme = ["https://", "http://"]
        .iter()
        .find(|s| starts_with_ci(src, i, s))?;
    let mut j = i + scheme.len();
    let body = j;
    while j < src.len() && j - i < 2048 && url_char(src[j]) {
        j += 1;
    }
    (j > body).then_some(j)
}

/// A bare http(s) URL at `i`, trailing punctuation left out: raw text, href.
fn bare_url_at(src: &[char], i: usize) -> Option<(String, String)> {
    let end = url_run_end(src, i)?;
    let text = trim_url(&src[i..end]);
    let href = safe_href(&text)?;
    Some((text, href))
}

fn trim_url(url: &[char]) -> String {
    let count = |ch: char| url.iter().filter(|c| **c == ch).count() as i64;
    let mut paren = count(')') - count('(');
    let mut bracket = count(']') - count('[');
    let mut end = url.len();
    while end > 0 {
        let c = url[end - 1];
        if ".,:;!?'\"*_~|".contains(c) {
            end -= 1;
            continue;
        }
        if c == ')' && paren > 0 {
            paren -= 1;
            end -= 1;
            continue;
        }
        if c == ']' && bracket > 0 {
            bracket -= 1;
            end -= 1;
            continue;
        }
        break;
    }
    string(&url[..end])
}

/// The link target when it is http(s) with a host, or mailto with a path.
pub fn safe_href(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    match url.scheme() {
        "http" | "https" => url
            .host_str()
            .filter(|h| !h.is_empty())
            .map(|_| url.as_str().to_owned()),
        "mailto" => (!url.path().is_empty()).then(|| url.as_str().to_owned()),
        _ => None,
    }
}

/// The links of a message's text, in order: not what a code block or code span shows, nor a spoiler hides.
pub fn links(src: &str) -> Vec<String> {
    fn inline(nodes: &[Inline], out: &mut Vec<String>) {
        for node in nodes {
            match node {
                Inline::Link { href, .. } => out.push(href.clone()),
                Inline::Strong(c) | Inline::Em(c) | Inline::Underline(c) | Inline::Strike(c) => {
                    inline(c, out);
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for block in parse_message(src) {
        for nodes in block.inline_runs() {
            inline(&nodes, &mut out);
        }
    }
    out
}

/// What stands for a spoiler in plain text.
const HIDDEN: &str = "▒▒▒";

/// `textOf`: inline text without its marks. A spoiler stays hidden as
/// `▒▒▒`, and mentions, channels, times and server emoji stay tokens for
/// `mentions::readable`.
fn text_of(nodes: &[Inline], out: &mut String) {
    for node in nodes {
        match node {
            Inline::Text(t) | Inline::Code(t) | Inline::Link { text: t, .. } => {
                out.push_str(t);
            }
            Inline::Mention(id) => {
                out.push_str("<@");
                out.push_str(id);
                out.push('>');
            }
            Inline::RoleMention(id) => {
                out.push_str("<@&");
                out.push_str(id);
                out.push('>');
            }
            Inline::Channel(id) => out.push_str(&format!("<#{id}>")),
            Inline::Time { at, style } => out.push_str(&format!("<t:{at}:{}>", style.mark())),
            Inline::Emoji { id, name } => out.push_str(&format!("<:{name}:{id}>")),
            Inline::Everyone => out.push_str("@everyone"),
            Inline::Here => out.push_str("@here"),
            Inline::Spoiler(_) => out.push_str(HIDDEN),
            Inline::Strong(c) | Inline::Em(c) | Inline::Underline(c) | Inline::Strike(c) => {
                text_of(c, out);
            }
        }
    }
}

/// `plainLines`: the message's lines as plain text. The formatting marks go,
/// as `text_of` reads them, and so do empty lines.
pub fn plain_lines(src: &str) -> Vec<String> {
    let mut out = String::with_capacity(src.len());
    for block in parse_message(src) {
        match &block {
            Block::CodeBlock { text, .. } => {
                out.push('\n');
                out.push_str(text);
            }
            Block::Spoiler(_) => {
                out.push('\n');
                out.push_str(HIDDEN);
            }
            block => {
                for nodes in block.inline_runs() {
                    out.push('\n');
                    text_of(&nodes, &mut out);
                }
            }
        }
    }
    out.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

/// `plainText`: the message as one line for a reply line, a preview or a
/// notification.
pub fn plain_text(src: &str) -> String {
    let lines = plain_lines(src);
    let words = lines.iter().flat_map(|line| line.split(' '));
    // The server cuts a reply's excerpt with "…", maybe inside a mark that
    // then stays unclosed ("so **halb…"): what is left of it goes too.
    if src.ends_with('…') {
        words.map(drop_cut_marks).collect::<Vec<_>>().join(" ")
    } else {
        words.collect::<Vec<_>>().join(" ")
    }
}

/// `dropCutMarks`: a word of a cut excerpt without an unclosed mark run at
/// its start, or a half closing one before the "…".
fn drop_cut_marks(word: &str) -> String {
    let mark = |c: char| matches!(c, '*' | '_' | '~');
    let rest = word.trim_start_matches(mark);
    let word = if (1..=3).contains(&(word.len() - rest.len())) && !rest.is_empty() {
        rest
    } else {
        word
    };
    match word.strip_suffix('…') {
        Some(body) => format!("{}…", body.trim_end_matches(mark)), // i18n-ok
        None => word.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The blocks as one line, as `tree` in
    /// web/src/messages/markdownTree.ts writes them.
    fn tree(blocks: &[Block]) -> String {
        fn join(parts: impl Iterator<Item = String>) -> String {
            parts.collect::<Vec<_>>().join(" ")
        }
        fn list(start: ListStart, items: impl Iterator<Item = String>) -> String {
            let name = start.map_or("ul".to_owned(), |n| format!("ol{n}"));
            format!("{name}[{}]", join(items.map(|item| format!("[{item}]"))))
        }
        let quoted = |text: &str| serde_json::to_string(text).expect("a JSON string");
        fn inline(nodes: &[Inline], quoted: &dyn Fn(&str) -> String) -> String {
            join(nodes.iter().map(|node| {
                let wrap = |name: &str, c: &[Inline]| format!("{name}[{}]", inline(c, quoted));
                match node {
                    Inline::Text(t) => quoted(t),
                    Inline::Code(t) => format!("code({})", quoted(t)),
                    Inline::Link {
                        href,
                        text,
                        suppressed,
                    } => {
                        let name = if *suppressed { "quietlink" } else { "link" };
                        format!("{name}({href} {})", quoted(text))
                    }
                    Inline::Mention(id) => format!("mention({id})"),
                    Inline::RoleMention(id) => format!("role({id})"),
                    Inline::Channel(id) => format!("channel({id})"),
                    Inline::Time { at, style } => format!("time({at} {})", style.mark()),
                    Inline::Emoji { id, name } => format!("emoji({name} {id})"),
                    Inline::Everyone => "everyone".to_owned(),
                    Inline::Here => "here".to_owned(),
                    Inline::Strong(c) => wrap("strong", c),
                    Inline::Em(c) => wrap("em", c),
                    Inline::Underline(c) => wrap("underline", c),
                    Inline::Strike(c) => wrap("strike", c),
                    Inline::Spoiler(c) => wrap("spoiler", c),
                }
            }))
        }
        let inline = |nodes: &[Inline]| inline(nodes, &quoted);
        join(blocks.iter().map(|block| match block {
            Block::Spoiler(blocks) => format!("spoiler{{{}}}", tree(blocks)),
            Block::Paragraph(c) => format!("paragraph[{}]", inline(c)),
            Block::Quote(c) => format!("quote[{}]", inline(c)),
            Block::Heading(level, c) => format!("h{level}[{}]", inline(c)),
            Block::Subtext(c) => format!("subtext[{}]", inline(c)),
            Block::CodeBlock { lang, text } => {
                let lang = lang.as_deref().unwrap_or_default();
                format!("codeblock({lang} {})", quoted(text))
            }
            Block::List(l) => list(
                l.start,
                l.items.iter().map(|item| {
                    let nested = item
                        .lists
                        .iter()
                        .map(|sub| list(sub.start, sub.items.iter().map(|nodes| inline(nodes))));
                    join(std::iter::once(inline(&item.children)).chain(nested))
                }),
            ),
        }))
    }

    /// "About me" reads as the web client's `parseProfileText` does
    /// (GEL-87, web/src/messages/markdown.test.ts).
    #[test]
    fn reads_the_shared_profile_cases_as_the_web_client_does() {
        #[derive(serde::Deserialize)]
        struct Case {
            what: String,
            source: String,
            tree: String,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/profileText.cases.json"
        ))
        .expect("the shared cases");
        for case in cases {
            let what = &case.what;
            assert_eq!(tree(&parse_profile_text(&case.source)), case.tree, "{what}");
        }
    }

    /// The web client's parser is held to the same trees
    /// (web/src/messages/markdown.test.ts).
    #[test]
    fn reads_the_shared_cases_as_the_web_client_does() {
        #[derive(serde::Deserialize)]
        struct Case {
            what: String,
            source: String,
            tree: String,
            plain: String,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/markdown.cases.json"
        ))
        .expect("the shared cases");
        for case in cases {
            let what = &case.what;
            assert_eq!(tree(&parse_message(&case.source)), case.tree, "{what}");
            assert_eq!(plain_text(&case.source), case.plain, "{what}");
        }
    }

    #[test]
    fn plain_text_drops_the_marks() {
        assert_eq!(
            plain_text("Ich bin dabei. **Film oder Spiel?**"),
            "Ich bin dabei. Film oder Spiel?"
        );
        assert_eq!(plain_text("*a* __b__ ~~c~~ `d` \\*e\\*"), "a b c d *e*");
        assert_eq!(
            plain_text("> zitiert\nund ```rs\nfn x() {}\n``` danach"),
            "zitiert und fn x() {} danach"
        );
        assert_eq!(plain_text("sag ||Snape stirbt|| nicht"), "sag ▒▒▒ nicht");
        let id = "0b9e4a9c-58e2-4f4e-9d65-9b3b0b8c7d11";
        assert_eq!(
            plain_text(&format!("hi <@{id}> <@&{id}> @here <https://a.b/>")),
            format!("hi <@{id}> <@&{id}> @here https://a.b/")
        );
    }

    #[test]
    fn plain_text_drops_the_marks_a_cut_leaves_unclosed() {
        assert_eq!(plain_text("so **halb…"), "so halb…");
        assert_eq!(plain_text("so **halb fertig*…"), "so halb fertig…");
        assert_eq!(plain_text("~~weg__ und _da…"), "weg__ und da…");
        // Only a cut excerpt: a whole message keeps what it typed.
        assert_eq!(plain_text("so **halb"), "so **halb");
        assert_eq!(plain_text("a * b…"), "a * b…");
    }

    fn text(s: &str) -> Inline {
        Inline::Text(s.into())
    }

    #[test]
    fn inline_marks() {
        assert_eq!(
            parse_inline("Ich bin dabei. **Film oder Spiel?**"),
            vec![
                text("Ich bin dabei. "),
                Inline::Strong(vec![text("Film oder Spiel?")])
            ]
        );
        assert_eq!(
            parse_inline("auf *Brettspiele* oder"),
            vec![
                text("auf "),
                Inline::Em(vec![text("Brettspiele")]),
                text(" oder")
            ]
        );
        assert_eq!(
            parse_inline("snake_case_name"),
            vec![text("snake_case_name")]
        );
        assert_eq!(
            parse_inline("***a***"),
            vec![Inline::Strong(vec![Inline::Em(vec![text("a")])])]
        );
        assert_eq!(
            parse_inline("um `20:00` im"),
            vec![text("um "), Inline::Code("20:00".into()), text(" im")]
        );
        assert_eq!(parse_inline("\\*x\\*"), vec![text("*x*")]);
        assert_eq!(
            parse_inline("||geheim||"),
            vec![Inline::Spoiler(vec![text("geheim")])]
        );
    }

    #[test]
    fn links_and_mentions() {
        assert_eq!(
            parse_inline("see https://example.org/a)."),
            vec![
                text("see "),
                Inline::Link {
                    href: "https://example.org/a".into(),
                    text: "https://example.org/a".into(),
                    suppressed: false
                },
                text(").")
            ]
        );
        assert_eq!(
            parse_inline("<https://x.org>"),
            vec![Inline::Link {
                href: "https://x.org/".into(),
                text: "https://x.org".into(),
                suppressed: true
            }]
        );
        let id = "3796349f-6f8f-4bcf-826f-d2237e2fe9d3";
        assert_eq!(
            parse_inline(&format!("hi <@{}>!", id.to_uppercase())),
            vec![text("hi "), Inline::Mention(id.into()), text("!")]
        );
        // A role's token (GEL-107); in code or escaped it is text.
        assert_eq!(
            parse_inline(&format!("an <@&{}>!", id.to_uppercase())),
            vec![text("an "), Inline::RoleMention(id.into()), text("!")]
        );
        assert_eq!(
            parse_inline(&format!("`<@&{id}>` \\<@&{id}>")),
            vec![
                Inline::Code(format!("<@&{id}>")),
                text(&format!(" <@&{id}>"))
            ]
        );
        assert_eq!(
            parse_inline("@everyone mail@here"),
            vec![Inline::Everyone, text(" mail@here")]
        );
        assert_eq!(
            parse_inline("javascript:alert(1)"),
            vec![text("javascript:alert(1)")]
        );
    }

    #[test]
    fn blocks() {
        let blocks = parse_message("Skript:\n```rust\nfn a() {}\n```\nnach");
        assert_eq!(
            blocks,
            vec![
                Block::Paragraph(vec![text("Skript:")]),
                Block::CodeBlock {
                    lang: Some("rust".into()),
                    text: "fn a() {}".into()
                },
                Block::Paragraph(vec![text("nach")]),
            ]
        );
        let quote = parse_message("Regeln:\n> eins\n> zwei\nweiter");
        assert_eq!(
            quote,
            vec![
                Block::Paragraph(vec![text("Regeln:")]),
                Block::Quote(vec![text("eins\nzwei")]),
                Block::Paragraph(vec![text("weiter")]),
            ]
        );
        assert_eq!(
            parse_message(">>> alles\nhier"),
            vec![Block::Quote(vec![text("alles\nhier")])]
        );
        assert_eq!(
            // Blank body: no code block, an inline code span instead.
            parse_message("```   ```"),
            vec![Block::Paragraph(vec![Inline::Code("   ".into())])]
        );
        assert!(parse_message("").is_empty());
    }
}
