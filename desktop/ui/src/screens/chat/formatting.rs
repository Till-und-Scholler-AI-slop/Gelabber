//! The formatting shortcuts and the formatting bar (GEL-333): puts a mark
//! around the selected text of a draft, or takes it away. Port of
//! web/src/messages/formatting.ts; both are held to formatting.cases.json
//! next to it. Positions are chars.

use super::markdown::line_prefix;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Bold,
    Italic,
    Underline,
    Strike,
    Spoiler,
    Code,
    Quote,
}

impl Format {
    pub const ALL: [Self; 7] = [
        Self::Bold,
        Self::Italic,
        Self::Underline,
        Self::Strike,
        Self::Spoiler,
        Self::Code,
        Self::Quote,
    ];

    /// The character its mark is made of; none for a quote, which marks
    /// lines.
    fn mark(self) -> Option<char> {
        match self {
            Self::Bold | Self::Italic => Some('*'),
            Self::Underline => Some('_'),
            Self::Strike => Some('~'),
            Self::Spoiler => Some('|'),
            Self::Code => Some('`'),
            Self::Quote => None,
        }
    }

    /// How much of a run of `run` mark characters is the format's own mark;
    /// 0 where it has none: `*` is italic, `**` bold, `***` both.
    fn width_in(self, run: usize) -> usize {
        match self {
            Self::Code => run,
            Self::Italic => usize::from(run == 1 || run >= 3),
            _ if run >= 2 => 2,
            _ => 0,
        }
    }
}

/// A draft with its selection; a caret where both ends are the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    text: Vec<char>,
    pub start: usize,
    pub end: usize,
}

/// Where a piece of the selection has the mark, and the mark's length there.
enum Found {
    Around(usize),
    /// As its first and last characters.
    Inside(usize),
}

impl Draft {
    pub fn new(text: &str, start: usize, end: usize) -> Self {
        let text: Vec<char> = text.chars().collect();
        let end = end.min(text.len());
        Self {
            start: start.min(end),
            end,
            text,
        }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// Whether something other than space is selected.
    pub fn selects_text(&self) -> bool {
        self.text[self.start..self.end]
            .iter()
            .any(|c| !c.is_whitespace())
    }

    /// Whether all of the selected text has the format.
    pub fn has(&self, format: Format) -> bool {
        let Some(mark) = format.mark() else {
            return self.lines().iter().all(|line| self.quoted(*line));
        };
        let pieces = self.pieces();
        !pieces.is_empty()
            && pieces
                .iter()
                .all(|piece| self.find(*piece, format, mark).is_some())
    }

    /// The draft with the format set, or taken away where all of the
    /// selected text has it. Text stays selected, so a second call undoes
    /// the first; at a bare caret the marks go around it.
    pub fn toggled(&self, format: Format) -> Self {
        let Some(mark) = format.mark() else {
            return self.toggled_quote();
        };
        let pieces = self.pieces();
        if pieces.is_empty() {
            return self.clone();
        }
        let remove = self.has(format);
        // Of several pieces each keeps its own marks inside the selection.
        let several = pieces.len() > 1;
        let mut out = Vec::new();
        let (mut done, mut start, mut end) = (0, 0, 0);
        for (n, (from, to)) in pieces.into_iter().enumerate() {
            let mut added = Vec::new();
            let (mut inner, mut rest) = (from, to);
            let (mut outer, mut next) = (from, to);
            match self.find((from, to), format, mark) {
                Some(Found::Around(width)) if remove => {
                    outer -= width;
                    next += width;
                }
                Some(Found::Inside(width)) if remove => {
                    inner += width;
                    rest -= width;
                }
                Some(_) => {}
                None => added = mark_for(&self.text[from..to], format, mark),
            }
            let selected_marks = if several { 0 } else { added.len() };
            out.extend_from_slice(&self.text[done..outer]);
            if n == 0 {
                start = out.len() + selected_marks;
            }
            out.extend_from_slice(&added);
            out.extend_from_slice(&self.text[inner..rest]);
            out.extend_from_slice(&added);
            end = out.len() - selected_marks;
            done = next;
        }
        out.extend_from_slice(&self.text[done..]);
        Self {
            text: out,
            start,
            end,
        }
    }

    /// The parts of the selection a mark goes around, without the space at
    /// their edges: all of it, or line by line where it holds a heading, a
    /// list item or a quote, whose own mark stays at the line's start.
    fn pieces(&self) -> Vec<(usize, usize)> {
        if self.start == self.end {
            return vec![(self.start, self.end)];
        }
        let lines: Vec<(usize, usize, usize)> = self
            .lines()
            .into_iter()
            .map(|(from, to)| {
                let line: String = self.text[from..to].iter().collect();
                (from, from + line_prefix(&line), to)
            })
            .collect();
        let pieces = if lines.iter().all(|(from, body, _)| from == body) {
            vec![(self.start, self.end)]
        } else {
            lines
                .into_iter()
                .map(|(_, body, to)| (self.start.max(body), self.end.min(to)))
                .collect()
        };
        pieces
            .into_iter()
            .filter_map(|(mut from, mut to)| {
                while from < to && self.text[from].is_whitespace() {
                    from += 1;
                }
                while from < to && self.text[to - 1].is_whitespace() {
                    to -= 1;
                }
                (from < to).then_some((from, to))
            })
            .collect()
    }

    /// The lines the selection touches, without their line breaks.
    fn lines(&self) -> Vec<(usize, usize)> {
        let mut lines = Vec::new();
        let before = self.text[..self.start].iter().rposition(|c| *c == '\n');
        let mut from = before.map_or(0, |at| at + 1);
        loop {
            let stop = self.text[from..].iter().position(|c| *c == '\n');
            let to = stop.map_or(self.text.len(), |at| from + at);
            lines.push((from, to));
            // A selection up to a line's first character leaves that line
            // alone.
            if stop.is_none() || to + 1 >= self.end {
                return lines;
            }
            from = to + 1;
        }
    }

    fn find(&self, (from, to): (usize, usize), format: Format, mark: char) -> Option<Found> {
        let before = |at: usize| self.text[..at].iter().rev().take_while(|c| **c == mark);
        let after = |at: usize| self.text[at..].iter().take_while(|c| **c == mark);
        let around = format.width_in(before(from).count().min(after(to).count()));
        if around > 0 {
            return Some(Found::Around(around));
        }
        let inside = after(from).count().min(before(to).count());
        let own = format.width_in(inside);
        if own == 0 || to - from <= 2 * inside {
            return None;
        }
        // Two marked words are not one marked text.
        self.text[from + inside..to - inside]
            .split(|c| *c != mark)
            .all(|run| format.width_in(run.len()) == 0)
            .then_some(Found::Inside(own))
    }

    fn quoted(&self, (from, to): (usize, usize)) -> bool {
        self.text[from..to].starts_with(&QUOTE)
    }

    fn toggled_quote(&self) -> Self {
        let remove = self.has(Format::Quote);
        let mut out = Vec::new();
        let mut done = 0;
        let (mut start, mut end) = (self.start, self.end);
        for (from, to) in self.lines() {
            out.extend_from_slice(&self.text[done..from]);
            let at = out.len();
            let (cut, added) = match (remove, self.quoted((from, to))) {
                (true, _) => (QUOTE.len(), 0),
                (false, true) => (0, 0),
                (false, false) => (0, QUOTE.len()),
            };
            out.extend_from_slice(&QUOTE[..added]);
            out.extend_from_slice(&self.text[from + cut..to]);
            let moved = |pos: usize| (at + pos - from + added).saturating_sub(cut).max(at);
            if (from..=to).contains(&self.start) {
                start = moved(self.start);
            }
            if self.end >= from {
                end = moved(self.end);
            }
            done = to;
        }
        out.extend_from_slice(&self.text[done..]);
        Self {
            text: out,
            start,
            end,
        }
    }
}

const QUOTE: [char; 2] = ['>', ' '];

/// The mark to put around `inner`: code takes more backticks than it holds
/// in a row.
fn mark_for(inner: &[char], format: Format, mark: char) -> Vec<char> {
    let width = match format {
        Format::Code => {
            let runs = inner.split(|c| *c != mark).map(<[char]>::len);
            runs.max().unwrap_or_default() + 1
        }
        Format::Italic => 1,
        _ => 2,
    };
    vec![mark; width]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Case {
        what: String,
        format: String,
        before: String,
        after: String,
        again: Option<String>,
    }

    /// `‹` and `›` stand for the ends of the selection.
    fn read(marked: &str) -> Draft {
        let at = |mark| marked.chars().position(|c| c == mark).expect("a selection");
        Draft::new(&marked.replace(['‹', '›'], ""), at('‹'), at('›') - 1)
    }

    fn show(draft: &Draft) -> String {
        let part = |from: usize, to: usize| draft.text[from..to].iter().collect::<String>();
        format!(
            "{}‹{}›{}",
            part(0, draft.start),
            part(draft.start, draft.end),
            part(draft.end, draft.text.len())
        )
    }

    #[test]
    fn sets_and_takes_the_marks_as_the_web_client_does() {
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/formatting.cases.json"
        ))
        .expect("the shared cases");
        for case in cases {
            let format = Format::ALL
                .into_iter()
                .find(|f| format!("{f:?}").to_lowercase() == case.format)
                .expect("a known format");
            let set = read(&case.before).toggled(format);
            assert_eq!(show(&set), case.after, "{}", case.what);
            let again = case.again.as_ref().unwrap_or(&case.before);
            assert_eq!(&show(&set.toggled(format)), again, "{}, again", case.what);
        }
    }
}
