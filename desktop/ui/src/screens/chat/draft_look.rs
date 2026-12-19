//! What a draft shows while it is written (GEL-336; port of
//! web/src/messages/draftLook.ts, both held to draftLook.cases.json): its
//! Markdown formatted with the marks muted, and each mention, channel and
//! time as one unit. The text stays the source. Positions are chars.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use egui::cache::{ComputerMut, FrameCache};
use egui::text::LayoutJob;
use egui::{Color32, FontFamily, Galley, Pos2, Rect, Shape, Stroke};
use uuid::Uuid;

use super::composer::CONTENT_MAX;
use super::markdown::{self, Piece};
use super::mentions::{self, Member, Named};
use crate::text::TextStyle;
use crate::theme::{Theme, corner};

/// A longer draft is a pasted file, not a message: it stays plain.
const MAX: usize = 4 * CONTENT_MAX as usize;

/// What the names of a draft stand for.
#[derive(Clone, Copy)]
pub struct Names<'a> {
    pub members: &'a [Member],
    /// Who was picked for a name (`to_wire`).
    pub picked: &'a HashMap<String, Uuid>,
    /// Whether the author may use `@everyone` and `@here`.
    pub keywords: bool,
}

impl<'a> Names<'a> {
    pub fn of(self, text: &'a str) -> Draft<'a> {
        Draft { text, names: self }
    }
}

#[derive(Clone, Copy)]
pub struct Draft<'a> {
    pub text: &'a str,
    pub names: Names<'a>,
}

impl Hash for Draft<'_> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.text.hash(h);
        self.names.keywords.hash(h);
        if self.text.contains(['@', '#']) {
            for m in self.names.members {
                (m.id, &m.name, m.is_channel()).hash(h);
            }
            let mut picked: Vec<_> = self.names.picked.iter().collect();
            picked.sort();
            picked.hash(h);
        }
    }
}

impl Draft<'_> {
    /// Its look, kept while it is on screen.
    pub fn look(self, ctx: &egui::Context) -> Arc<Look> {
        #[derive(Default)]
        struct Looker;
        impl ComputerMut<Draft<'_>, Arc<Look>> for Looker {
            fn compute(&mut self, draft: Draft) -> Arc<Look> {
                Arc::new(draft.looked())
            }
        }
        ctx.memory_mut(|m| {
            m.caches
                .cache::<FrameCache<Arc<Look>, Looker>>()
                .get(self)
                .clone()
        })
    }

    fn looked(self) -> Look {
        if self.text.len() > MAX && self.text.chars().count() > MAX {
            return Look::plain(self.text);
        }
        let Names {
            members,
            picked,
            keywords,
        } = self.names;
        let named = mentions::named_in(self.text, members, picked);
        Look::new(self.text, &named, keywords)
    }
}

/// A set of the bits below.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Styles(u8);

impl Styles {
    const STRONG: Self = Self(1);
    const EM: Self = Self(1 << 1);
    const UNDERLINE: Self = Self(1 << 2);
    const STRIKE: Self = Self(1 << 3);
    const SPOILER: Self = Self(1 << 4);
    const CODE: Self = Self(1 << 5);
    const MARK: Self = Self(1 << 6);
    const UNIT: Self = Self(1 << 7);

    fn has(self, style: Self) -> bool {
        self.0 & style.0 != 0
    }

    fn add(&mut self, style: Self) {
        self.0 |= style.0;
    }
}

struct Run {
    styles: Styles,
    chars: Range<usize>,
    bytes: Range<usize>,
}

/// A draft as runs of one style, which cover it.
pub struct Look {
    pub text: String,
    runs: Vec<Run>,
    /// What the caret and an edit take as one: mentions, channels, times.
    pub units: Vec<Range<usize>>,
}

impl Look {
    fn plain(text: &str) -> Self {
        let run = Run {
            styles: Styles::default(),
            chars: 0..text.chars().count(),
            bytes: 0..text.len(),
        };
        Self {
            text: text.to_owned(),
            runs: vec![run],
            units: Vec::new(),
        }
    }

    fn new(text: &str, named: &[Named], keywords: bool) -> Self {
        let mut chars: Vec<char> = text.chars().collect();
        mentions::stand_in(&mut chars, named);
        let mut styles = vec![Styles::default(); chars.len()];
        let mut units: Vec<Range<usize>> = Vec::new();
        let mut paint = |at: Range<usize>, style: Styles| {
            if style == Styles::UNIT {
                units.push(at.clone());
            }
            styles[at].iter_mut().for_each(|s| s.add(style));
        };
        for name in named {
            paint(name.at.clone(), Styles::UNIT);
        }
        markdown::parse_told(&chars, &mut |at, piece| {
            let style = match piece {
                Piece::Mark => Styles::MARK,
                Piece::Strong => Styles::STRONG,
                Piece::Em => Styles::EM,
                Piece::Underline => Styles::UNDERLINE,
                Piece::Strike => Styles::STRIKE,
                Piece::Spoiler => Styles::SPOILER,
                Piece::Code => Styles::CODE,
                Piece::Token => Styles::UNIT,
                Piece::Keyword if keywords => Styles::UNIT,
                Piece::Keyword => return,
            };
            paint(at, style);
        });
        units.sort_by_key(|unit| unit.start);

        let mut runs: Vec<Run> = Vec::new();
        let mut starts = units.iter().map(|unit| unit.start).peekable();
        for (i, ((byte, c), mut style)) in text.char_indices().zip(styles).enumerate() {
            if style.has(Styles::MARK) {
                style = Styles::MARK;
            }
            let unit = starts.next_if_eq(&i).is_some();
            let end = byte + c.len_utf8();
            match runs.last_mut() {
                Some(run) if run.styles == style && !unit => {
                    run.chars.end = i + 1;
                    run.bytes.end = end;
                }
                _ => runs.push(Run {
                    styles: style,
                    chars: i..i + 1,
                    bytes: byte..end,
                }),
            }
        }
        Self {
            text: text.to_owned(),
            runs,
            units,
        }
    }

    /// The draft to lay out in a field `wrap` wide: every run keeps the
    /// size and the line height of `base`.
    pub fn job(&self, theme: &Theme, base: TextStyle, wrap: f32) -> LayoutJob {
        let c = &theme.c;
        let mut job = crate::text::job("", base, c.text, Some(wrap));
        job.keep_trailing_whitespace = true;
        if !self.runs.is_empty() {
            job.sections.clear();
        }
        for Run { styles, bytes, .. } in &self.runs {
            let mut style = base;
            if styles.has(Styles::STRONG) {
                style = style.weight(700.0);
            }
            if styles.has(Styles::EM) {
                style = style.italic();
            }
            let mut color = c.text;
            if styles.has(Styles::MARK) {
                color = c.muted;
            } else if styles.has(Styles::UNIT) {
                style = style.weight(600.0);
                color = c.accent_text;
            }
            let mut format = style.format(color);
            if styles.has(Styles::CODE) {
                format.font_id.family = FontFamily::Monospace;
                format.coords = Default::default();
            }
            if styles.has(Styles::UNDERLINE) {
                format.underline = Stroke::new(1.0, color);
            }
            if styles.has(Styles::STRIKE) {
                format.strikethrough = Stroke::new(1.0, color);
            }
            job.append(&self.text[bytes.clone()], 0.0, format);
        }
        job
    }

    /// What lies under the text: the units' chips and the tints of code
    /// and spoilers, for the draft's `galley` drawn at `at`.
    pub fn under(&self, theme: &Theme, galley: &Galley, at: Pos2) -> Shape {
        let c = &theme.c;
        let tint = |base: Color32, alpha| {
            Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha)
        };
        let mut shapes = Vec::new();
        let mut boxes = |chars: &Range<usize>, [before, after]: [f32; 2], radius, fill| {
            for (row, left, right) in super::content::extents(galley, (chars.start, chars.end)) {
                let row = galley.rows[row].rect();
                let rect = Rect::from_min_max(
                    egui::pos2(left - before, row.top() + 2.0),
                    egui::pos2(right + after, row.bottom() - 2.0),
                );
                shapes.push(Shape::rect_filled(
                    rect.translate(at.to_vec2()),
                    corner(radius),
                    fill,
                ));
            }
        };
        for (style, fill) in [
            (Styles::SPOILER, tint(c.text, 20)),
            (Styles::CODE, tint(c.text, 20)),
        ] {
            for chars in self.stretches(style) {
                boxes(&chars, [0.0; 2], 3.0, fill);
            }
        }
        for (i, unit) in self.units.iter().enumerate() {
            // Two units side by side keep a gap.
            let touches =
                |at: usize, other: Option<&Range<usize>>, edge: fn(&Range<usize>) -> usize| {
                    if other.is_some_and(|other| edge(other) == at) {
                        -0.5
                    } else {
                        2.0
                    }
                };
            let before = i.checked_sub(1).and_then(|i| self.units.get(i));
            let pads = [
                touches(unit.start, before, |u| u.end),
                touches(unit.end, self.units.get(i + 1), |u| u.start),
            ];
            boxes(unit, pads, 4.0, tint(c.accent, 46));
        }
        Shape::Vec(shapes)
    }

    /// The stretches of the draft that have `style`, whatever else they have.
    fn stretches(&self, style: Styles) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for run in self.runs.iter().filter(|run| run.styles.has(style)) {
            match out.last_mut() {
                Some(last) if last.end == run.chars.start => last.end = run.chars.end,
                _ => out.push(run.chars.clone()),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Case {
        what: String,
        #[serde(default)]
        names: Vec<String>,
        keywords: Option<bool>,
        runs: Vec<(String, String)>,
    }

    /// In the order of the bits.
    const STYLES: [&str; 8] = [
        "strong",
        "em",
        "underline",
        "strike",
        "spoiler",
        "code",
        "mark",
        "unit",
    ];

    fn shown(look: &Look) -> Vec<(String, String)> {
        let styles = |run: &Run| {
            let all = STYLES.iter().enumerate();
            let has = all.filter(|(bit, _)| run.styles.has(Styles(1 << bit)));
            has.map(|(_, name)| *name).collect::<Vec<_>>().join(" ")
        };
        look.runs
            .iter()
            .map(|run| (styles(run), look.text[run.bytes.clone()].to_owned()))
            .collect()
    }

    #[test]
    fn looks_as_in_the_web_client() {
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/draftLook.cases.json"
        ))
        .expect("the shared cases");
        for case in cases {
            let draft: String = case.runs.iter().map(|(_, text)| text.as_str()).collect();
            let named: Vec<Named> = case
                .names
                .iter()
                .flat_map(|name| draft.match_indices(name.as_str()))
                .map(|(byte, name)| {
                    let from = draft[..byte].chars().count();
                    Named {
                        at: from..from + name.chars().count(),
                        token: String::new(),
                    }
                })
                .collect();
            let look = Look::new(&draft, &named, case.keywords.unwrap_or(true));
            assert_eq!(shown(&look), case.runs, "{}", case.what);
        }
    }

    /// A unit on screen is what is sent as a mention: of two people with
    /// one name only who was picked, and none in code.
    #[test]
    fn units_are_what_is_sent_as_a_mention() {
        let members = [(1, "Ada"), (2, "Tom"), (3, "Tom")]
            .map(|(id, name)| Member::person(Uuid::from_u128(id), name));
        let units = |picked: &HashMap<String, Uuid>| {
            let names = Names {
                members: &members,
                picked,
                keywords: false,
            };
            names.of("@Ada @Ada `@Ada` @Tom @everyone").looked().units
        };
        assert_eq!(units(&HashMap::new()), [0..4, 5..9]);
        let picked = HashMap::from([("Tom".to_owned(), Uuid::from_u128(3))]);
        assert_eq!(units(&picked), [0..4, 5..9, 17..21]);
    }

    #[test]
    fn a_pasted_file_stays_plain() {
        let picked = HashMap::new();
        let names = Names {
            members: &[],
            picked: &picked,
            keywords: true,
        };
        let draft = |chars: usize| format!("**a** @here{}", " ".repeat(chars - 11));
        assert_eq!(names.of(&draft(MAX)).looked().units.len(), 1);
        let long = draft(MAX + 1);
        assert_eq!(shown(&names.of(&long).looked()), [(String::new(), long)]);
    }

    /// Bold text is set bold, and every run keeps the field's size and line
    /// height: the caret does not jump while a mark is typed.
    #[test]
    fn formatting_changes_neither_the_size_nor_the_line() {
        let base = TextStyle::new(14.5, 400.0, 1.5);
        let theme = Theme::dark();
        let look = Look::new("a **b**\n# c\n`d`", &[], false);
        let job = look.job(&theme, base, 100.0);
        assert_eq!(job.text, look.text);
        let of = |text: &str| {
            let at = look.text.find(text).expect(text);
            let mut sections = job.sections.iter();
            let found = sections.find(|s| (s.byte_range.start.0..s.byte_range.end.0).contains(&at));
            &found.expect("a section").format
        };
        assert_eq!(*of("b"), base.weight(700.0).format(theme.c.text));
        assert_eq!(*of("**"), base.format(theme.c.muted));
        for section in &job.sections {
            assert_eq!(section.format.font_id.size, base.size);
            assert_eq!(section.format.line_height, Some(base.line_px()));
        }
    }
}
