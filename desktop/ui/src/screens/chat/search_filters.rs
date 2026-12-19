//! The filters typed into the search field (GEL-141;
//! web/src/messages/searchFilters.ts): `from:anna has:image Snacks`. The
//! field's text is the only place they are kept: the filter row and the
//! suggestions write into it. Held to the web client's cases,
//! searchFilters.cases.json.

use std::cmp::{max, min};

use chrono::{Days, NaiveDate};
use gelabber_client::SearchQuery;
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::calendar;
use super::mentions::{Kind, Member};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    From,
    Mentions,
    Has,
    Before,
    During,
    After,
}

impl Key {
    pub const ALL: [Self; 6] = [
        Self::From,
        Self::Mentions,
        Self::Has,
        Self::Before,
        Self::During,
        Self::After,
    ];
    pub const DATES: [Self; 3] = [Self::Before, Self::During, Self::After];

    /// As it is typed, before its colon.
    pub fn word(self) -> &'static str {
        match self {
            Self::From => "from",
            Self::Mentions => "mentions",
            Self::Has => "has",
            Self::Before => "before",
            Self::During => "during",
            Self::After => "after",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::From => texts::search_filter_from(),
            Self::Mentions => texts::search_filter_mentions(),
            Self::Has => texts::search_filter_has(),
            Self::Before => texts::search_filter_before(),
            Self::During => texts::search_filter_during(),
            Self::After => texts::search_filter_after(),
        }
    }

    pub fn is_date(self) -> bool {
        Self::DATES.contains(&self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Has {
    File,
    Image,
    Video,
    Link,
}

impl Has {
    pub const ALL: [Self; 4] = [Self::File, Self::Image, Self::Video, Self::Link];

    /// As it is typed and sent.
    pub fn word(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Image => "image",
            Self::Video => "video",
            Self::Link => "link",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::File => texts::search_has_file(),
            Self::Image => texts::search_has_image(),
            Self::Video => texts::search_has_video(),
            Self::Link => texts::search_has_link(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    From(Member),
    Mentions(Member),
    Has(Has),
    /// [`Key::is_date`] and a day of the reader's calendar.
    Date(Key, NaiveDate),
}

/// `key:value` as typed, whatever the value says.
#[derive(Clone, Debug, PartialEq)]
struct Typed {
    key: Key,
    value: String,
}

struct Piece<'a> {
    /// In bytes of the text.
    start: usize,
    text: &'a str,
    typed: Option<Typed>,
}

impl Piece<'_> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn filter(&self, people: &[Member]) -> Option<Filter> {
        let Typed { key, value } = self.typed.as_ref()?;
        Some(match key {
            Key::From => Filter::From(person_called(value, people)?.clone()),
            Key::Mentions => Filter::Mentions(person_called(value, people)?.clone()),
            Key::Has => Filter::Has(
                Has::ALL
                    .into_iter()
                    .find(|has| has.word().eq_ignore_ascii_case(value))?,
            ),
            Key::Before | Key::During | Key::After => Filter::Date(*key, day_of(value)?),
        })
    }
}

/// Up to the end of the quoted text `rest` begins with.
fn quoted(rest: &str) -> Option<usize> {
    Some(rest.strip_prefix('"')?.find('"')? + 2)
}

fn until_space(rest: &str) -> usize {
    rest.find(char::is_whitespace).unwrap_or(rest.len())
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(skip) = text[start..].find(|c: char| !c.is_whitespace()) {
        start += skip;
        let rest = &text[start..];
        let key = Key::ALL.into_iter().find(|key| {
            let word = key.word();
            rest.get(..word.len())
                .is_some_and(|typed| typed.eq_ignore_ascii_case(word))
                && rest[word.len()..].starts_with(':')
        });
        let (len, typed) = if let Some(key) = key {
            let value = &rest[key.word().len() + 1..];
            let value = &value[..quoted(value).unwrap_or_else(|| until_space(value))];
            let len = key.word().len() + 1 + value.len();
            let value = value.replace('"', "");
            (len, Some(Typed { key, value }))
        } else {
            let minus = usize::from(rest.starts_with('-'));
            let phrase = quoted(&rest[minus..]).map(|len| minus + len);
            (phrase.unwrap_or_else(|| until_space(rest)), None)
        };
        out.push(Piece {
            start,
            text: &rest[..len],
            typed,
        });
        start += len;
    }
    out
}

fn username(person: &Member) -> Option<&str> {
    match &person.kind {
        Kind::Person(face) => face.username.as_deref(),
        _ => None,
    }
}

/// By username, else id, else the name when nobody else has it.
fn person_called<'a>(value: &str, people: &'a [Member]) -> Option<&'a Member> {
    let called = value.strip_prefix('@').unwrap_or(value).to_lowercase();
    if called.is_empty() {
        return None;
    }
    let id = Uuid::try_parse(&called).ok();
    let mut named = people.iter().filter(|p| p.name.to_lowercase() == called);
    let only = named.next().filter(|_| named.next().is_none());
    people
        .iter()
        .find(|p| username(p) == Some(&called))
        .or_else(|| people.iter().find(|p| Some(p.id) == id))
        .or(only)
}

/// What names `person` in the field: the shortest that reads as them.
pub fn person_value(person: &Member, people: &[Member]) -> String {
    if let Some(username) = username(person) {
        return username.to_owned();
    }
    let name = &person.name;
    let reads = !name.contains('"') && person_called(name, people).map(|p| p.id) == Some(person.id);
    if !reads {
        person.id.to_string()
    } else if name.contains(char::is_whitespace) {
        format!("\"{name}\"")
    } else {
        name.clone()
    }
}

/// `2026-03-01` or `1.3.2026`, when the calendar has that day.
fn day_of(value: &str) -> Option<NaiveDate> {
    let number = |text: &str, digits: std::ops::RangeInclusive<usize>| {
        (digits.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<u32>().ok())?
    };
    let parts =
        |mark| -> Option<[&str; 3]> { value.split(mark).collect::<Vec<_>>().try_into().ok() };
    let (year, month, day) = if let Some([y, m, d]) = parts('-') {
        (number(y, 4..=4)?, number(m, 2..=2)?, number(d, 2..=2)?)
    } else {
        let [d, m, y] = parts('.')?;
        (number(y, 4..=4)?, number(m, 1..=2)?, number(d, 1..=2)?)
    };
    NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, month, day).filter(|_| year >= 1000)
}

/// What a search looks for; the days are the reader's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    pub q: String,
    author: Option<Uuid>,
    mentions: Option<Uuid>,
    has: Vec<Has>,
    /// From this day on.
    since: Option<NaiveDate>,
    /// Up to this day, without it.
    until: Option<NaiveDate>,
}

impl Search {
    /// What `text` looks for. A filter that says nothing is left out while
    /// it is typed at the end, and is words anywhere else.
    pub fn read(text: &str, people: &[Member]) -> Self {
        let mut search = Self::default();
        let mut words = Vec::new();
        for piece in pieces(text) {
            match piece.filter(people) {
                None if piece.typed.is_some() && piece.end() == text.len() => {}
                None => words.push(piece.text),
                Some(Filter::From(person)) => search.author = Some(person.id),
                Some(Filter::Mentions(person)) => search.mentions = Some(person.id),
                Some(Filter::Has(has)) => {
                    if !search.has.contains(&has) {
                        search.has.push(has);
                    }
                }
                Some(Filter::Date(key, day)) => {
                    let next = day + Days::new(1);
                    if key != Key::Before {
                        let from = if key == Key::During { day } else { next };
                        search.since = max(search.since, Some(from));
                    }
                    if key != Key::After {
                        let to = if key == Key::During { next } else { day };
                        search.until = Some(search.until.map_or(to, |until| min(until, to)));
                    }
                }
            }
        }
        search.q = words.join(" ");
        search
    }

    /// `text` as a server before v0.24 takes it, which has no filters
    /// (remove in v0.25).
    pub fn words(text: &str) -> Self {
        Self {
            q: text.trim().to_owned(),
            ..Self::default()
        }
    }

    /// Whether there is anything to ask the server for.
    pub fn looks_for(&self) -> bool {
        *self != Self::default()
    }

    pub fn query(&self, oldest_first: bool) -> SearchQuery {
        let midnight = |day: Option<NaiveDate>| {
            calendar::instant(day?, "00:00").map(|at| at.with_timezone(&chrono::Utc))
        };
        SearchQuery {
            q: self.q.clone(),
            author: self.author,
            mentions: self.mentions,
            has: self.has.iter().map(|has| has.word()).collect(),
            since: midnight(self.since),
            until: midnight(self.until),
            oldest_first,
        }
    }
}

/// The filters `text` has, in its order.
pub fn filters_in(text: &str, people: &[Member]) -> Vec<Filter> {
    pieces(text)
        .iter()
        .filter_map(|p| p.filter(people))
        .collect()
}

/// `text` without the filters `drop` names.
fn without(text: &str, drop: impl Fn(&Typed) -> bool) -> String {
    let kept = pieces(text)
        .into_iter()
        .filter(|piece| !piece.typed.as_ref().is_some_and(&drop));
    kept.map(|piece| piece.text).collect::<Vec<_>>().join(" ")
}

/// Whether a new `key:value` takes the place of `old`.
fn replaces(key: Key, value: &str, old: &Typed) -> bool {
    match key {
        Key::Has => old.key == Key::Has && (old.value.is_empty() || old.value == value),
        Key::During => old.key.is_date(),
        _ => old.key == key || (key.is_date() && old.key == Key::During),
    }
}

/// `text` with the filter `key` set, at its end. Without a value it is to be
/// typed there.
pub fn put(text: &str, key: Key, value: &str) -> String {
    let rest = without(text, |old| replaces(key, value, old));
    let gap = if rest.is_empty() { "" } else { " " };
    let end = if value.is_empty() { "" } else { " " };
    format!("{rest}{gap}{}:{value}{end}", key.word())
}

pub fn drop_filters(text: &str, keys: &[Key]) -> String {
    without(text, |typed| keys.contains(&typed.key))
}

/// What the suggestions are for.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// The word at the caret may become a filter; every one for "".
    Key(String),
    /// The filter at the caret; `done` once its value is one.
    Value { key: Key, value: String, done: bool },
}

fn piece_at(text: &str, caret: usize) -> Option<Piece<'_>> {
    let at = text
        .char_indices()
        .nth(caret)
        .map_or(text.len(), |(byte, _)| byte);
    pieces(text)
        .into_iter()
        .find(|piece| piece.start < at && at <= piece.end())
}

/// What is suggested at `caret`, in characters.
pub fn asked_at(text: &str, caret: usize, people: &[Member]) -> Option<Asked> {
    if text.trim().is_empty() {
        return Some(Asked::Key(String::new()));
    }
    let piece = piece_at(text, caret)?;
    let done = piece.filter(people).is_some();
    if let Some(Typed { key, value }) = piece.typed {
        return Some(Asked::Value { key, value, done });
    }
    let word = piece.text;
    let ends = text[..piece.end()].chars().count() == caret;
    (ends && word.chars().count() >= 2 && word.chars().all(char::is_alphabetic))
        .then(|| Asked::Key(word.to_lowercase()))
}

/// `text` with `key:value` in place of what is typed at `caret`.
pub fn pick_at(text: &str, caret: usize, key: Key, value: &str) -> String {
    let rest = piece_at(text, caret).map_or_else(
        || text.to_owned(),
        |piece| format!("{}{}", &text[..piece.start], &text[piece.end()..]),
    );
    put(rest.trim(), key, value)
}

/// Those whose name or username has what is typed, best first.
pub fn people_for<'a>(value: &str, people: &'a [Member]) -> Vec<&'a Member> {
    let called = value.strip_prefix('@').unwrap_or(value).to_lowercase();
    let rank = |person: &Member| {
        let name = person.name.to_lowercase();
        if name.starts_with(&called) {
            Some(0)
        } else if name.contains(&called) {
            Some(1)
        } else {
            username(person)?.starts_with(&called).then_some(2)
        }
    };
    let mut found: Vec<_> = people.iter().filter_map(|p| Some((rank(p)?, p))).collect();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .take(8)
        .map(|(_, person)| person)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::super::mentions::Face;
    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        people: Vec<Person>,
        reads: Vec<Read>,
        tokens: Vec<Token>,
        puts: Vec<Put>,
    }

    #[derive(Deserialize)]
    struct Person {
        id: Uuid,
        name: String,
        username: Option<String>,
    }

    #[derive(Deserialize)]
    struct Read {
        text: String,
        q: String,
        author: Option<Uuid>,
        mentions: Option<Uuid>,
        #[serde(default)]
        has: Vec<String>,
        since: Option<NaiveDate>,
        until: Option<NaiveDate>,
    }

    #[derive(Deserialize)]
    struct Token {
        person: Uuid,
        value: String,
    }

    #[derive(Deserialize)]
    struct Put {
        text: String,
        key: String,
        value: String,
        then: String,
    }

    fn cases() -> (Vec<Member>, Cases) {
        let cases: Cases = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/searchFilters.cases.json"
        ))
        .expect("the shared cases");
        let people = cases.people.iter().map(|p| {
            Member::person(p.id, p.name.clone()).with_face(Face {
                username: p.username.clone(),
                avatar: None,
            })
        });
        (people.collect(), cases)
    }

    fn key(word: &str) -> Key {
        Key::ALL.into_iter().find(|key| key.word() == word).unwrap()
    }

    #[test]
    fn filters_read_and_write_as_in_the_web_client() {
        let (people, cases) = cases();
        for case in cases.reads {
            let has = case.has.iter();
            let wanted = Search {
                q: case.q,
                author: case.author,
                mentions: case.mentions,
                has: has
                    .map(|word| Has::ALL.into_iter().find(|h| h.word() == word).unwrap())
                    .collect(),
                since: case.since,
                until: case.until,
            };
            assert_eq!(Search::read(&case.text, &people), wanted, "{}", case.text);
        }
        for Token { person, value } in cases.tokens {
            let of = people.iter().find(|p| p.id == person).unwrap();
            assert_eq!(person_value(of, &people), value);
            let read = Search::read(&format!("from:{value}"), &people);
            assert_eq!(read.author, Some(person));
        }
        for case in cases.puts {
            assert_eq!(put(&case.text, key(&case.key), &case.value), case.then);
        }
    }

    #[test]
    fn suggestions_are_for_what_is_typed_at_the_caret() {
        let (people, _) = cases();
        let asked = |text: &str| asked_at(text, text.chars().count(), &people);
        assert_eq!(asked(""), Some(Asked::Key(String::new())));
        assert_eq!(asked("Grüße Fr"), Some(Asked::Key("fr".into())));
        assert_eq!(asked("a"), None);
        assert_eq!(asked("Snacks "), None);
        let value = |key, value: &str, done| {
            let value = value.to_owned();
            Some(Asked::Value { key, value, done })
        };
        assert_eq!(
            asked_at("from:a Snacks", 6, &people),
            value(Key::From, "a", false)
        );
        assert_eq!(asked("has:link"), value(Key::Has, "link", true));
        assert_eq!(pick_at("Größe fr", 8, Key::From, ""), "Größe from:");
        assert_eq!(
            pick_at("from:a Snacks", 6, Key::From, "ben"),
            "Snacks from:ben "
        );
        let names = |value: &str| -> Vec<String> {
            let found = people_for(value, &people);
            found.into_iter().map(|p| p.name.clone()).collect()
        };
        assert_eq!(names("be"), ["Ben", "ben", "Anna Berg"]);
        assert_eq!(names("@anna."), ["Anna Berg"]);
    }

    #[test]
    fn a_day_begins_at_the_reader_s_midnight() {
        let query = Search::read("after:2026-02-28", &[]).query(false);
        let since = query.since.unwrap().with_timezone(&chrono::Local);
        assert_eq!(since.naive_local().to_string(), "2026-03-01 00:00:00");
    }
}
