//! Emoji by name in a draft (GEL-344; web/src/messages/emojiCodes.ts): the
//! search behind the `:…` suggestions, and what a draft's `:name:` and
//! emoticons are sent as. The names are the picker's, in German and
//! English, as short codes, and the common codes of other chat apps
//! (assets/emoji/emoji-codes.json, the web's too). A server's own emoji
//! (GEL-349) come first in both.

use std::collections::HashMap;
use std::sync::OnceLock;

use gelabber_client::parse_emoji_token;
use gelabber_i18n::Locale;
use serde_json::Value;
use uuid::Uuid;

use super::markdown::Inline;
use super::mentions::{self, Kind, Member};
use super::{composer, emoji, markdown};
use crate::screens::settings::prefs;

/// `SUGGESTED_MAX`: how many emoji the list shows.
pub const SUGGESTED_MAX: usize = 8;

pub struct Entry {
    emoji: String,
    /// In the five skin tones, light to dark; empty without any.
    skins: Vec<String>,
    german: String,
    english: String,
    /// Its codes and its names in both languages as short codes, and its
    /// search words, each between line breaks: "\nfire\nfeuer\n".
    names: String,
    keywords: String,
}

impl Entry {
    pub fn label(&self) -> &str {
        match gelabber_i18n::get() {
            Locale::De => &self.german,
            Locale::En => &self.english,
        }
    }

    /// `skinIn`: the emoji in `tone`, where it has tones and `shown` takes
    /// that one.
    pub fn in_tone(&self, tone: usize, shown: impl Fn(&str) -> bool) -> &str {
        tone.checked_sub(1)
            .and_then(|at| self.skins.get(at))
            .filter(|skin| shown(skin))
            .unwrap_or(&self.emoji)
    }
}

/// What a `:name:` stands for; `None` where it names more than one emoji.
type Names = HashMap<String, Option<String>>;

struct Index {
    /// One per emoji, without the variants in a skin tone.
    entries: Vec<Entry>,
    /// A toned emoji → the one without a tone.
    base_of: HashMap<String, String>,
    /// The common codes and the names in German and in English.
    german: Names,
    /// The common codes and the English names.
    english: Names,
    /// `:)` → 🙂.
    emoticons: Vec<(String, String)>,
}

/// "thumbs up" → "thumbs_up".
fn name_of(label: &str) -> String {
    emoji::short_name(label).trim_matches(':').to_owned()
}

fn lines(words: impl IntoIterator<Item = String>) -> String {
    let mut out = String::from("\n");
    for word in words {
        out.push_str(&word);
        out.push('\n');
    }
    out
}

fn pairs(object: &Value) -> Vec<(String, String)> {
    object
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
        .collect()
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(build)
}

fn build() -> Index {
    let data = emoji::data_json();
    let names = emoji::english_json();
    let codes: Value = serde_json::from_str(include_str!("../../../assets/emoji/emoji-codes.json"))
        .unwrap_or(Value::Null);
    let mut codes_of: HashMap<String, Vec<String>> = HashMap::new();
    for (code, emoji) in pairs(&codes["codes"]) {
        codes_of.entry(emoji).or_default().push(code);
    }
    let (mut german, mut english) = (Names::new(), Names::new());
    let name = |map: &mut Names, word: &str, emoji: &str| {
        if !word.is_empty() {
            map.entry(word.to_owned())
                .and_modify(|known| *known = known.take().filter(|k| k == emoji))
                .or_insert_with(|| Some(emoji.to_owned()));
        }
    };
    let words = |value: &Value| -> Vec<String> {
        let words = value.as_array().into_iter().flatten();
        words.filter_map(Value::as_str).map(name_of).collect()
    };
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let label_en = |glyph: &Value| {
        let label = &names["emoji"][glyph["emoji"].as_str().unwrap_or_default()][0];
        text(if label.is_string() {
            label
        } else {
            &glyph["label"]
        })
    };
    let mut entries = Vec::new();
    let mut base_of = HashMap::new();
    for e in data["emoji"].as_array().into_iter().flatten() {
        let (emoji, label, english_label) = (text(&e["emoji"]), text(&e["label"]), label_en(e));
        for glyph in std::iter::once(e).chain(emoji::variants(e)) {
            let toned = text(&glyph["emoji"]);
            let (de, en) = (name_of(&text(&glyph["label"])), name_of(&label_en(glyph)));
            name(&mut german, &de, &toned);
            name(&mut german, &en, &toned);
            name(&mut english, &en, &toned);
            base_of.insert(toned, emoji.clone());
        }
        let (de, en) = (name_of(&label), name_of(&english_label));
        let codes = codes_of.remove(&emoji).unwrap_or_default();
        for word in &codes {
            name(&mut german, word, &emoji);
            name(&mut english, word, &emoji);
        }
        let mut keywords = words(&e["keywords"]);
        keywords.extend(words(&names["emoji"][emoji.as_str()][1]));
        let skins = e["skins"].as_array().into_iter().flatten();
        entries.push(Entry {
            skins: skins.map(|skin| text(&skin["emoji"])).collect(),
            names: lines(codes.into_iter().chain([de, en])),
            keywords: lines(keywords),
            german: label,
            english: english_label,
            emoji,
        });
    }
    Index {
        entries,
        base_of,
        german,
        english,
        emoticons: pairs(&codes["emoticons"]),
    }
}

/// `emojiAt`: the `:…` typed at the caret (char index), where it starts and
/// the query. A colon after a space or at the start of a line, so "12:30" is
/// none, and at least two letters, digits or underscores. None in code and
/// after a backslash, where nothing is converted either.
pub fn emoji_at(text: &str, caret: usize) -> Option<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let word = chars[..caret]
        .iter()
        .rev()
        .take_while(|c| c.is_alphanumeric() || **c == '_')
        .count();
    let start = (caret - word).checked_sub(1)?;
    let free = start == 0 || chars[start - 1].is_whitespace() || chars[start - 1] == '(';
    let query: String = chars[start + 1..caret].iter().collect();
    if chars[start] != ':' || word < 2 || !free {
        return None;
    }
    let prose = markdown::prose_spans(&chars)
        .iter()
        .any(|span| span.contains(&start));
    (prose && !composer::in_open_fence(text, caret)).then_some((start, query))
}

/// What a search among the Unicode emoji starts with; a server's own may be
/// called "30".
fn two_letters(query: &str) -> bool {
    query.chars().take(2).filter(|c| c.is_alphabetic()).count() == 2
}

/// `searchEmoji`: the emoji whose names or search words start with `query`,
/// as far as `shown` takes them: those in `used`, in any skin tone, first
/// and in its order, then by exact name, start of a name and search word.
pub fn search(
    query: &str,
    used: &[String],
    mut shown: impl FnMut(&str) -> bool,
) -> Vec<&'static Entry> {
    if !two_letters(query) {
        return Vec::new();
    }
    let word = format!("\n{}", query.to_lowercase());
    let exact = format!("{word}\n");
    let index = index();
    let mut order: HashMap<&str, usize> = HashMap::new();
    for (at, emoji) in used.iter().enumerate() {
        let base = index.base_of.get(emoji).unwrap_or(emoji);
        order.entry(base).or_insert(at);
    }
    let mut found: Vec<_> = index
        .entries
        .iter()
        .filter_map(|entry| {
            let rank = if entry.names.contains(&exact) {
                0
            } else if entry.names.contains(&word) {
                1
            } else if entry.keywords.contains(&word) {
                2
            } else {
                return None;
            };
            let used = order.get(entry.emoji.as_str()).copied();
            Some(((used.unwrap_or(usize::MAX), rank), entry))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .map(|(_, entry)| entry)
        .filter(|entry| shown(&entry.emoji))
        .take(SUGGESTED_MAX)
        .collect()
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether a `:name:` behind `before` is text: behind a word ("12:30:45") or
/// another colon ("std::ring::x").
pub fn blocks_code(before: Option<char>) -> bool {
    before.is_some_and(|c| word_char(c) || c == ':')
}

/// `emojiForDraft`: what a picked `emoji` puts into a draft behind `before`,
/// a server's own as `:name:`, with a space where that would be text.
pub fn for_draft(emoji: &str, before: Option<char>) -> String {
    match parse_emoji_token(emoji) {
        Some((_, name)) if blocks_code(before) => format!(" :{name}:"),
        Some((_, name)) => format!(":{name}:"),
        None => emoji.to_owned(),
    }
}

/// A server's own emoji as they are sent, by their name in lower case.
type Own = HashMap<String, String>;

/// The `:name:` at `i` that stands for one emoji: the emoji and its chars.
fn code_at<'a>(src: &[char], i: usize, own: &'a Own) -> Option<(&'a str, usize)> {
    let name: String = src[i + 1..]
        .iter()
        .take_while(|c| word_char(**c) || "+-".contains(**c))
        .collect();
    let end = i + 1 + name.chars().count();
    if name.is_empty() || src.get(end) != Some(&':') {
        return None;
    }
    let name = name.to_lowercase();
    if let Some(token) = own.get(&name) {
        return Some((token, end + 1 - i));
    }
    let index = index();
    let names = match gelabber_i18n::get() {
        Locale::De => &index.german,
        Locale::En => &index.english,
    };
    Some((names.get(&name)?.as_deref()?, end + 1 - i))
}

/// The emoticon at `i` with a space, the end or punctuation behind it.
fn emoticon_at(src: &[char], i: usize) -> Option<(&'static str, usize)> {
    index().emoticons.iter().find_map(|(typed, emoji)| {
        let len = typed.chars().count();
        let there = src.len() >= i + len && src[i..i + len].iter().copied().eq(typed.chars());
        let ends = src
            .get(i + len)
            .is_none_or(|c| c.is_whitespace() || ".,!?".contains(*c));
        (there && ends).then_some((emoji.as_str(), len))
    })
}

/// `convertEmoji`: `text` as it is sent. Every `:name:` that stands for one
/// emoji becomes it, and with `emoticons` so do ":)" and its like between
/// spaces. A server's `own` come before any other of the same name. Code,
/// links, what a backslash escapes and a server's emoji already written as
/// `<:name:id>` stay as typed.
fn convert(text: &str, emoticons: bool, own: &Own) -> String {
    if !text.contains([':', ';', '<']) {
        return text.to_owned();
    }
    let src: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for span in markdown::prose_spans(&src) {
        let mut i = span.start;
        while i < span.end {
            if let Some((Inline::Emoji { .. }, len)) = markdown::token_at(&src, i) {
                i += len;
                continue;
            }
            let before = i.checked_sub(1).map(|b| src[b]);
            // A colon that closed another `:name:` blocks none.
            let free = copied == i || !blocks_code(before);
            let code = (src[i] == ':' && free)
                .then(|| code_at(&src, i, own))
                .flatten()
                .filter(|(_, len)| i + len <= span.end);
            let found = code.or_else(|| {
                (emoticons && before.is_none_or(char::is_whitespace))
                    .then(|| emoticon_at(&src, i))
                    .flatten()
            });
            match found {
                Some((emoji, len)) => {
                    out.extend(&src[copied..i]);
                    out.push_str(emoji);
                    i += len;
                    copied = i;
                }
                None => i += 1,
            }
        }
    }
    out.extend(&src[copied..]);
    out
}

/// What a draft is sent as, in every field that sends message text: its
/// `@Name`s as tokens (`mentions::to_wire`), its `:name:`s as emoji, those
/// among `members` first.
pub fn draft_to_wire(
    ctx: &egui::Context,
    draft: &str,
    members: &[Member],
    picked: &HashMap<String, Uuid>,
) -> String {
    // Every frame asks, mostly about nothing typed.
    if draft.is_empty() {
        return String::new();
    }
    let wire = mentions::to_wire(draft, members, picked);
    let own = members
        .iter()
        .filter(|m| matches!(m.kind, Kind::Emoji { .. }))
        .map(|m| (m.name.to_lowercase(), m.token()))
        .collect();
    convert(&wire, prefs::get(ctx).emoticons, &own)
}

#[cfg(test)]
mod tests {
    use gelabber_i18n::on_this_thread;

    use super::*;
    use crate::screens::chat::markdown::{Block, Inline, parse_message};

    fn convert(text: &str, emoticons: bool) -> String {
        super::convert(text, emoticons, &Own::new())
    }

    fn found(query: &str, used: &[&str]) -> Vec<&'static str> {
        let used: Vec<String> = used.iter().map(|e| (*e).to_owned()).collect();
        search(query, &used, |_| true)
            .into_iter()
            .map(|e| e.emoji.as_str())
            .collect()
    }

    #[test]
    fn typed_after_a_colon() {
        let at = |text: &str| emoji_at(text, text.chars().count());
        assert_eq!(at(":gr"), Some((0, "gr".into())));
        assert_eq!(at("Hi :grü"), Some((3, "grü".into())));
        assert_eq!(at("Hi\n:daumen_h"), Some((3, "daumen_h".into())));
        assert_eq!(at("`a` :gri"), Some((4, "gri".into())));
        for none in ["", ":", ":g", "12:30", "a:gri", ":gri:", ":gri n", "\\:gri"] {
            assert_eq!(at(none), None, "{none}");
        }
        // In code nothing is converted, so nothing is offered either.
        assert_eq!(emoji_at("`a :gri`", 7), None);
        assert_eq!(at("```\n :gri"), None);
    }

    const ID: Uuid = Uuid::from_u128(0x0f8fad5b_d9cb_469f_a165_70867728950e);

    /// GEL-349: a server's own `:name:` is sent as its token, before a
    /// Unicode emoji of that name, in prose only; a token stays as it is.
    #[test]
    fn a_servers_emoji_is_sent_as_its_token() {
        let members = [Member {
            id: ID,
            name: "Fire".into(),
            kind: Kind::Emoji { url: "/e".into() },
        }];
        let token = format!("<:Fire:{ID}>");
        let ctx = egui::Context::default();
        let sent = |text: &str| draft_to_wire(&ctx, text, &members, &HashMap::new());
        assert_eq!(
            sent("Hi :fire::FIRE: :tada:"),
            format!("Hi {token}{token} 🎉")
        );
        let written = format!("<:fire:{ID}> <:heart:{ID}>");
        for kept in ["`:fire:`", "\\:fire:", "10:fire:", &written] {
            assert_eq!(sent(kept), kept);
        }
        // And back for an edit, but for where it would be sent as text.
        let back = |text: &str| mentions::from_wire(text, &members);
        assert_eq!(back(&format!("a {token}{token}")), "a :Fire::Fire:");
        assert_eq!(back(&format!("<:old:{ID}>")), ":Fire:");
        assert_eq!(back(&format!("12{token}")), format!("12{token}"));
        let unknown = format!("<:weg:{}>", Uuid::nil());
        assert_eq!(back(&unknown), unknown);
        // A pick is put into a draft so that it is sent as one.
        assert_eq!(for_draft(&token, Some('a')), " :Fire:");
        assert_eq!(for_draft(&token, Some(' ')), ":Fire:");
        assert_eq!(for_draft("🔥", Some('a')), "🔥");
    }

    #[test]
    fn the_search_knows_both_languages() {
        for locale in [Locale::De, Locale::En] {
            let _locale = on_this_thread(locale);
            assert_eq!(found("gri", &[])[..2], ["😀", "😃"]);
            assert_eq!(found("gri", &[]).len(), SUGGESTED_MAX);
            assert!(found("daumen_h", &[]).contains(&"👍"));
            assert!(found("thumbs_u", &[]).contains(&"👍"));
            assert!(found("Konfetti", &[]).contains(&"🎉"));
            assert!(found("tad", &[]).contains(&"🎉"));
            assert!(found("qqq", &[]).is_empty());
        }
    }

    /// Used ones in any skin tone, then the exact name, the start of a
    /// name, search words; each emoji once.
    #[test]
    fn the_search_ranks_its_matches() {
        let fire = found("fire", &[]);
        let at = |emoji| fire.iter().position(|e| *e == emoji).expect(emoji);
        assert_eq!(at("🔥"), 0);
        assert!(at("🚒") < at("🎆"));
        assert_eq!(found("fire", &["🧨", "🍎", "🚒"])[..3], ["🧨", "🚒", "🔥"]);
        let wave = found("wave", &[]);
        assert_eq!(wave.iter().filter(|e| e.starts_with('👋')).count(), 1);
        assert_eq!(found("hand", &["👏🏽", "👋🏿", "👏"])[..2], ["👏", "👋"]);
        let shown = search("fire", &[], |emoji| emoji != "🔥");
        assert!(shown.iter().all(|e| e.emoji != "🔥"));
    }

    #[test]
    fn a_complete_name_is_sent_as_its_emoji() {
        let _locale = on_this_thread(Locale::De);
        for (typed, sent) in [
            ("Hi :smile:", "Hi 😄"),
            (":smile::heart: :+1:!", "😄❤️ 👍!"),
            ("(:Daumen_Hoch:) :thumbs_up:", "(👍) 👍"),
            ("> :fire:\n||:fire:||", "> 🔥\n||🔥||"),
        ] {
            assert_eq!(convert(typed, false), sent);
        }
        for kept in [
            ":gibtsnicht:",
            ":smil:",
            ":smile",
            // A search word, not a name.
            ":fröhlich:",
            // 👨‍🚀 in German, 🧑‍🚀 in English.
            ":astronaut:",
            "10:100:20",
            "std::ring::x",
            "\\:smile:",
            "https://example.org/:smile:/a",
            // No address as typed; with the emoji it would be one, code
            // and all.
            "https://a.de)```:smile:`_`",
        ] {
            assert_eq!(convert(kept, false), kept);
        }
        drop(_locale);
        // German names count only in the German interface.
        let _locale = on_this_thread(Locale::En);
        assert_eq!(convert(":daumen_hoch:", false), ":daumen_hoch:");
        assert_eq!(convert(":astronaut:", false), "🧑‍🚀");
        assert_eq!(convert(":waving_hand_light_skin_tone:", false), "👋🏻");
    }

    #[test]
    fn the_common_codes_stand_for_one_emoji_in_both_languages() {
        let codes: Value =
            serde_json::from_str(include_str!("../../../assets/emoji/emoji-codes.json"))
                .expect("codes");
        let codes = pairs(&codes["codes"]);
        assert!(codes.len() > 100);
        for locale in [Locale::De, Locale::En] {
            let _locale = on_this_thread(locale);
            for (code, emoji) in &codes {
                assert_eq!(&convert(&format!(":{code}:"), false), emoji, "{code}");
            }
        }
    }

    #[test]
    fn emoticons_convert_between_spaces_where_that_is_on() {
        let text = ":) :D ;) :( <3";
        assert_eq!(convert(text, false), text);
        assert_eq!(convert(text, true), "🙂 😄 😉 🙁 ❤️");
        assert_eq!(
            convert("Ja :). Nein :(\nund <3!", true),
            "Ja 🙂. Nein 🙁\nund ❤️!"
        );
        for kept in ["(siehe 1:)", "x<3", "<30", ":Da", ":))", "\\:)", "`:)`"] {
            assert_eq!(convert(kept, true), kept);
        }
    }

    /// The line marks and a link's own text (GEL-333) read as they are
    /// drawn.
    #[test]
    fn lists_headings_and_link_texts_are_prose() {
        let _locale = on_this_thread(Locale::De);
        for (typed, sent) in [
            (
                "# :fire:\n- :tada:\n  1. :+1:\n-# :heart:",
                "# 🔥\n- 🎉\n  1. 👍\n-# ❤️",
            ),
            // Lines that share a code span are no list.
            ("- a ` b\n- :fire: ` c", "- a ` b\n- :fire: ` c"),
            ("# a ` b\nc\n\n:fire:", "# a ` b\nc\n\n🔥"),
            (
                "[:fire: `:fire:`](https://a.de/:fire:/b)",
                "[🔥 `:fire:`](https://a.de/:fire:/b)",
            ),
        ] {
            assert_eq!(convert(typed, false), sent);
        }
    }

    /// The texts of the code in `text`, as it is drawn.
    fn code_in(text: &str) -> Vec<String> {
        fn inline(nodes: &[Inline], out: &mut Vec<String>) {
            for node in nodes {
                match node {
                    Inline::Code(code) => out.push(code.clone()),
                    Inline::Strong(c)
                    | Inline::Em(c)
                    | Inline::Underline(c)
                    | Inline::Strike(c)
                    | Inline::Spoiler(c) => inline(c, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        for block in parse_message(text) {
            if let Block::CodeBlock { text, .. } = &block {
                out.push(text.clone());
            }
            for nodes in block.inline_runs() {
                inline(&nodes, &mut out);
            }
        }
        out
    }

    /// Code stays as typed, however it is nested, quoted or left open.
    #[test]
    fn code_is_never_converted() {
        assert_eq!(
            convert("`:smile:` ```\n:smile:\n``` :smile:", true),
            "`:smile:` ```\n:smile:\n``` 😄"
        );
        let pieces = [
            "- ",
            "# ",
            "1. ",
            "-# ",
            "[",
            "](https://a.de)",
            "`",
            "``",
            "```",
            "\n",
            "> ",
            ">>> ",
            "\\",
            "**",
            "_",
            " ",
            "a",
            ":smile:",
            ":)",
            "||",
            "https://a.de/`",
        ];
        // A fixed sequence (a linear congruential generator), so a failure
        // comes back.
        let mut seed: u64 = 344;
        let mut next = |below: usize| {
            seed = (seed * 1_103_515_245 + 12_345) % (1 << 31);
            (seed >> 8) as usize % below
        };
        let mut with_code = 0;
        for _ in 0..5_000 {
            let text: String = (0..=next(24)).map(|_| pieces[next(pieces.len())]).collect();
            let before = code_in(&text);
            if before
                .iter()
                .any(|c| c.contains(":smile:") || c.contains(":)"))
            {
                with_code += 1;
            }
            assert_eq!(code_in(&convert(&text, true)), before, "{text:?}");
        }
        assert!(with_code > 250, "{with_code}");
    }
}
