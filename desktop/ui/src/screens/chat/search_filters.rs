//! What a search looks for: its words, and the filters set as marks in its
//! field. Filters can also be typed, `from:anna has:image Snacks` (GEL-141;
//! web/src/messages/searchFilters.ts): they become marks. Held to the web
//! client's cases, searchFilters.cases.json.

use std::cmp::{max, min};

use chrono::{Days, NaiveDate};
use gelabber_client::{Message, SearchQuery};
use gelabber_i18n::{chat as texts, intl};
use uuid::Uuid;

use super::calendar;
use super::mentions::{Kind, Member};
use crate::screens::server_settings::roles::fold;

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
    fn word(self) -> &'static str {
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

    pub fn is_in(self, message: &Message) -> bool {
        let typed = |kind: &str| {
            let mut files = message.attachments.iter();
            files.any(|file| file.content_type.starts_with(kind))
        };
        match self {
            Self::File => !message.attachments.is_empty(),
            Self::Image => typed("image/"),
            Self::Video => typed("video/"),
            Self::Link => {
                message.content.contains("https://") || message.content.contains("http://")
            }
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

impl Filter {
    fn key(&self) -> Key {
        match self {
            Self::From(_) => Key::From,
            Self::Mentions(_) => Key::Mentions,
            Self::Has(_) => Key::Has,
            Self::Date(key, _) => *key,
        }
    }

    /// As its mark says it: "Von Jonas", "Nach 28.03.2026".
    pub fn label(&self) -> String {
        let value = match self {
            Self::From(person) | Self::Mentions(person) => person.name.clone(),
            Self::Has(has) => has.label().to_owned(),
            Self::Date(_, day) => {
                intl::format_date(&calendar::date_fields(*day), intl::DateStyle::Medium)
            }
        };
        format!("{} {value}", self.key().label())
    }

    /// Whether this one takes the place of `old`.
    fn replaces(&self, old: &Self) -> bool {
        match (self.key(), old.key()) {
            (Key::Has, _) => self == old,
            (Key::During, old) => old.is_date(),
            (new, old) => new == old || (new.is_date() && old == Key::During),
        }
    }
}

/// Sets `filter` among `marks`, at their end.
pub fn set(marks: &mut Vec<Filter>, filter: Filter) {
    marks.retain(|old| !filter.replaces(old));
    marks.push(filter);
}

/// What `key` says with `value` typed for it.
pub fn value_of(key: Key, value: &str, people: &[Member]) -> Option<Filter> {
    let value = value.trim().trim_matches('"').to_owned();
    let typed = Some(Typed { key, value });
    let piece = Piece {
        start: 0,
        text: "",
        typed,
    };
    piece.filter(people)
}

/// Takes the filters typed into `text` out of it: they become marks. One
/// still being typed at its end is returned, with what is there of it.
pub fn take(
    text: &mut String,
    marks: &mut Vec<Filter>,
    people: &[Member],
) -> Option<(Key, String)> {
    let mut words = Vec::new();
    let mut asked = None;
    let mut took = false;
    for piece in pieces(text) {
        let at_end = piece.end() == text.len();
        match (piece.filter(people), &piece.typed) {
            (Some(filter), _) if !at_end => {
                set(marks, filter);
                took = true;
            }
            (_, Some(typed)) if at_end => {
                asked = Some((typed.key, typed.value.clone()));
                took = true;
            }
            _ => words.push(piece.text),
        }
    }
    if took {
        let mut left = words.join(" ");
        if !left.is_empty() {
            left.push(' ');
        }
        *text = left;
    }
    asked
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
                Some(filter) => search.add(&filter),
            }
        }
        search.q = words.join(" ");
        search
    }

    /// What `text` looks for among what `marks` leave.
    pub fn with(text: &str, marks: &[Filter], people: &[Member]) -> Self {
        let mut search = Self::read(text, people);
        for filter in marks {
            search.add(filter);
        }
        search
    }

    fn add(&mut self, filter: &Filter) {
        match filter {
            Filter::From(person) => self.author = Some(person.id),
            Filter::Mentions(person) => self.mentions = Some(person.id),
            Filter::Has(has) => {
                if !self.has.contains(has) {
                    self.has.push(*has);
                }
            }
            Filter::Date(key, day) => {
                let (key, day) = (*key, *day);
                let next = day + Days::new(1);
                if key != Key::Before {
                    let from = if key == Key::During { day } else { next };
                    self.since = max(self.since, Some(from));
                }
                if key != Key::After {
                    let to = if key == Key::During { next } else { day };
                    self.until = Some(self.until.map_or(to, |until| min(until, to)));
                }
            }
        }
    }

    /// Whether `message` is one of those looked for, for a list that is all
    /// here: the words anywhere in it, those after a minus nowhere.
    pub fn finds(&self, message: &Message) -> bool {
        let said = message.content.to_lowercase();
        let words = pieces(&self.q).into_iter().all(|piece| {
            let word = piece.text.to_lowercase();
            let (wanted, word) = match word.strip_prefix('-') {
                Some(word) if !word.is_empty() => (false, word.to_owned()),
                _ => (true, word),
            };
            said.contains(word.trim_matches('"')) == wanted
        });
        let sent = message
            .created_at
            .with_timezone(&chrono::Local)
            .date_naive();
        words
            && self.author.is_none_or(|id| message.author.id == id)
            && self
                .mentions
                .is_none_or(|id| message.mentions.contains(&id))
            && self.has.iter().all(|has| has.is_in(message))
            && self.since.is_none_or(|day| sent >= day)
            && self.until.is_none_or(|day| sent < day)
    }

    /// With one more kind of content asked for.
    pub fn holding(mut self, has: Option<Has>) -> Self {
        if let Some(has) = has {
            self.add(&Filter::Has(has));
        }
        self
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

/// Those whose name or username has what is typed, ignoring case and
/// accents, best first.
pub fn people_for<'a>(value: &str, people: &'a [Member]) -> Vec<&'a Member> {
    let called = fold(value.strip_prefix('@').unwrap_or(value));
    let rank = |person: &Member| {
        let name = fold(&person.name);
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
        .take(40)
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

    fn cases() -> (Vec<Member>, Cases) {
        let cases: Cases = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/searchFilters.cases.json"
        ))
        .expect("the shared cases");
        let people = cases.people.iter().map(|p| {
            Member::person(p.id, p.name.clone()).with_face(Face {
                username: p.username.clone(),
                avatar: None,
                nickname: None,
                account: None,
                bot: false,
            })
        });
        (people.collect(), cases)
    }

    #[test]
    fn filters_read_as_in_the_web_client() {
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
            let read = Search::read(&format!("from:{value}"), &people);
            assert_eq!(read.author, Some(person));
        }
    }

    #[test]
    fn a_filter_still_typed_is_taken_out_with_its_value() {
        let (people, _) = cases();
        let take = |typed: &str| {
            let (mut text, mut marks) = (typed.to_owned(), Vec::new());
            let asked = take(&mut text, &mut marks, &people);
            (text, marks.len(), asked)
        };
        assert_eq!(take("Snacks"), ("Snacks".into(), 0, None));
        let asked = Some((Key::From, "a".to_owned()));
        assert_eq!(take("Snacks from:a"), ("Snacks ".into(), 0, asked));
        assert_eq!(take("has:link Snacks"), ("Snacks ".into(), 1, None));
        // It names nobody: words.
        let nobody = "from:niemand Snacks";
        assert_eq!(take(nobody), (nobody.into(), 0, None));
        let names = |value: &str| -> Vec<String> {
            let found = people_for(value, &people);
            found.into_iter().map(|p| p.name.clone()).collect()
        };
        assert_eq!(names("be"), ["Ben", "ben", "Anna Berg"]);
        assert_eq!(names("@anna."), ["Anna Berg"]);
        assert_eq!(names("bérg"), ["Anna Berg"]);
        let jose = [Member::person(Uuid::from_u128(1), "José")];
        assert_eq!(people_for("jose", &jose), [&jose[0]]);
    }

    #[test]
    fn a_day_takes_the_place_of_a_range() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
        let mut marks = Vec::new();
        set(&mut marks, Filter::Date(Key::After, day(1)));
        set(&mut marks, Filter::Date(Key::Before, day(9)));
        assert_eq!(marks.len(), 2);
        set(&mut marks, Filter::Date(Key::During, day(4)));
        assert_eq!(marks, [Filter::Date(Key::During, day(4))]);
        set(&mut marks, Filter::Has(Has::Image));
        set(&mut marks, Filter::Has(Has::Link));
        assert_eq!(marks.len(), 3);
    }
}
