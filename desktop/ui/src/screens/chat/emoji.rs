//! The emoji picker: search, the categories, the skin tone (emoji_tone.rs)
//! and one grid through "Häufig verwendet" (emoji_usage.rs), the server's own
//! emoji (GEL-349) and every category, of which only the rows in view are
//! drawn. [`body`] is all of it in a place of the caller's (the composer's
//! tray, tray.rs), [`show`] a popover at the control that opened it. Arrow
//! keys move over the sections (components/emojiGrid.ts), Enter picks, Shift
//! keeps it open.
//! The data is web/src/messages/emoji-data.json, one entry per emoji with
//! its skin tones inside; in English the names, search words and categories
//! come from emoji-names.en.json (components/emojiNames.ts), German where it
//! has no entry.
//! The same data finds the emoji in a message's text (GEL-177): a message
//! of only emoji is drawn large, and each emoji names itself on hover
//! (messages/emojiText.ts, messages/emojiTitles.ts).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use egui::{Color32, Rect, Sense, TextBuffer, Ui, Vec2, pos2, vec2};
use gelabber_client::{ServerEmoji, same_reaction};
use gelabber_i18n::{Locale, emoji as texts};
use serde_json::Value;
use uuid::Uuid;

use super::own_emoji::{self, OwnEmoji};
use super::{emoji_tone, emoji_usage};
use crate::icons::{self, Icon};
use crate::text::{Block, META, TextStyle, UI};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Popover, scroll};

/// An emoji as it is drawn and inserted.
struct Glyph {
    /// A server's own one as its token `<:name:id>`.
    emoji: String,
    label: String,
    /// Where the picture of a server's own one is.
    picture: Option<String>,
}

impl Glyph {
    fn own(emoji: &ServerEmoji) -> Self {
        Self {
            emoji: emoji.token(),
            label: emoji.code(),
            picture: Some(emoji.url.clone()),
        }
    }
}

/// One emoji with its variants in a skin tone.
struct Entry {
    /// Its position in `glyphs`. The five skin tones, light to dark, and
    /// then the variants in two tones follow it.
    glyph: usize,
    variants: usize,
    /// Emoji, label and keywords, lower-cased, for the search.
    haystack: String,
    group: usize,
}

impl Entry {
    fn variants(&self) -> std::ops::RangeInclusive<usize> {
        self.glyph + 1..=self.glyph + self.variants
    }

    /// `skinIn`: its glyph in `tone`, where it has tones and the fonts here
    /// draw that one.
    fn in_tone(&self, tone: usize, drawable: &[bool]) -> usize {
        let toned = self.glyph + tone;
        if self.variants > 0 && drawable[toned] {
            toned
        } else {
            self.glyph
        }
    }
}

struct Data {
    version: String,
    cldr: String,
    groups: Vec<String>,
    entries: Vec<Entry>,
    /// Every emoji, the toned ones too.
    glyphs: Vec<Glyph>,
    /// Emoji → position in `glyphs`.
    index: HashMap<String, usize>,
    /// The longest emoji, in chars: a lookup tries no longer prefix.
    longest: usize,
    /// The chars an emoji starts with: other text is passed at once.
    starts: HashSet<char>,
}

/// The picker's data in the interface's language. The glyphs and groups
/// are in the same order in both, so the drawable check carries over a
/// language switch.
fn data() -> &'static Data {
    static GERMAN: OnceLock<Data> = OnceLock::new();
    static ENGLISH: OnceLock<Data> = OnceLock::new();
    match gelabber_i18n::get() {
        Locale::De => GERMAN.get_or_init(|| load(&Value::Null)),
        Locale::En => ENGLISH.get_or_init(|| load(&english_json())),
    }
}

/// emoji-data.json.
pub(super) fn data_json() -> Value {
    serde_json::from_str(include_str!("../../../assets/emoji/emoji-data.json"))
        .unwrap_or(Value::Null)
}

/// emoji-names.en.json.
pub(super) fn english_json() -> Value {
    serde_json::from_str(include_str!("../../../assets/emoji/emoji-names.en.json"))
        .unwrap_or(Value::Null)
}

/// `variantsOf`: an entry of emoji-data.json's skin tones, light to dark,
/// then its variants in two tones.
pub(super) fn variants(entry: &Value) -> impl Iterator<Item = &Value> {
    ["skins", "mixed"]
        .into_iter()
        .flat_map(|kind| entry[kind].as_array().into_iter().flatten())
}

/// `names`: emoji-names.en.json (`{groups: {de: en}, emoji: {e: [label,
/// keywords]}}`), or null for German.
fn load(names: &Value) -> Data {
    let raw = data_json();
    let mut groups: Vec<String> = Vec::new();
    let mut entries = Vec::new();
    let mut glyphs = Vec::new();
    let glyph = |of: &Value| {
        let emoji = of["emoji"].as_str().unwrap_or_default();
        let label = names["emoji"][emoji][0].as_str();
        Glyph {
            label: label
                .or(of["label"].as_str())
                .unwrap_or_default()
                .to_owned(),
            emoji: emoji.to_owned(),
            picture: None,
        }
    };
    for e in raw["emoji"].as_array().into_iter().flatten() {
        let base = glyph(e);
        let english = &names["emoji"][base.emoji.as_str()][1];
        let keywords = if english.is_array() {
            english
        } else {
            &e["keywords"]
        };
        let group_name = e["group"].as_str().unwrap_or_default();
        let group_name = names["groups"][group_name]
            .as_str()
            .unwrap_or(group_name)
            .to_owned();
        let group = match groups.iter().position(|g| *g == group_name) {
            Some(i) => i,
            None => {
                groups.push(group_name);
                groups.len() - 1
            }
        };
        let keywords: Vec<&str> = keywords
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let haystack =
            format!("{} {} {}", base.emoji, base.label, keywords.join(" ")).to_lowercase();
        entries.push(Entry {
            glyph: glyphs.len(),
            variants: variants(e).count(),
            haystack,
            group,
        });
        glyphs.push(base);
        glyphs.extend(variants(e).map(glyph));
    }
    let index = glyphs
        .iter()
        .enumerate()
        .map(|(i, g)| (g.emoji.clone(), i))
        .collect();
    let longest = glyphs
        .iter()
        .map(|g| g.emoji.chars().count())
        .max()
        .unwrap_or(0);
    let starts = glyphs
        .iter()
        .filter_map(|g| g.emoji.chars().next())
        .collect();
    Data {
        index,
        longest,
        starts,
        version: raw["version"].as_str().unwrap_or_default().to_owned(),
        cldr: raw["cldr"].as_str().unwrap_or_default().to_owned(),
        groups,
        entries,
        glyphs,
    }
}

/// Where the emoji's names come from, for the settings' "Über".
pub fn licence() -> String {
    let d = data();
    texts::picker_licence(&d.version, &d.cldr)
}

/// The emoji's name in the interface's language, if the data knows it.
pub(super) fn label_of(emoji: &str) -> Option<&'static str> {
    let d = data();
    d.index.get(emoji).map(|&i| d.glyphs[i].label.as_str())
}

/// The most emoji a message may hold and still be drawn large (web
/// `JUMBO_MAX`).
pub const JUMBO_MAX: usize = 27;

/// The byte length of the longest emoji of the shipped data that `text`
/// starts with. ZWJ sequences, skin tones, flags, keycaps and tag flags are
/// one emoji each; a lone skin tone, a lone regional indicator or `❤`
/// without U+FE0F are none (the data lists only fully-qualified emoji).
pub(super) fn emoji_len(text: &str) -> Option<usize> {
    let d = data();
    if !d.starts.contains(&text.chars().next()?) {
        return None;
    }
    let ends: Vec<usize> = text
        .char_indices()
        .skip(1)
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .take(d.longest)
        .collect();
    ends.into_iter()
        .rev()
        .find(|&end| d.index.contains_key(&text[..end]))
}

/// How many emoji `text` is made of when it holds only emoji and ' ',
/// '\n', '\r', '\t'; `None` when it holds anything else or no emoji (the
/// web's `onlyEmojiCount`).
pub(super) fn only_emoji(text: &str) -> Option<usize> {
    let mut rest = text;
    let mut count = 0;
    while let Some(c) = rest.chars().next() {
        let len = if matches!(c, ' ' | '\n' | '\r' | '\t') {
            c.len_utf8()
        } else {
            count += 1;
            emoji_len(rest)?
        };
        rest = &rest[len..];
    }
    (count > 0).then_some(count)
}

/// "thumbs up" → ":thumbs_up:"; "" when nothing but separators is left
/// (the web's `shortName`).
pub(super) fn short_name(label: &str) -> String {
    let mut words = String::new();
    let mut gap = false;
    for c in label.to_lowercase().chars() {
        if !c.is_alphanumeric() {
            gap = true;
            continue;
        }
        if gap && !words.is_empty() {
            words.push('_');
        }
        gap = false;
        words.push(c);
    }
    if words.is_empty() {
        words
    } else {
        format!(":{words}:")
    }
}

/// An emoji's tooltip in a message: its name in the interface's language
/// as a short code.
pub(super) fn title_of(emoji: &str) -> Option<String> {
    label_of(emoji)
        .map(short_name)
        .filter(|name| !name.is_empty())
}

/// What the picker asks for after a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerEvent {
    /// `keep_open`: picked with Shift held, the caller leaves it open.
    Picked {
        emoji: String,
        keep_open: bool,
    },
    Closed,
}

#[derive(Default)]
pub struct PickerState {
    /// The control that opened it.
    anchor: Option<Rect>,
    /// What had the keyboard as it opened.
    opener: Option<egui::Id>,
    /// Only a row of what this account reacts with, and "Mehr".
    short: bool,
    /// Its button is at the row's end, so it opens to the left, over the
    /// conversation, and stays there when "Mehr" makes it higher.
    at_end: bool,
    query: String,
    /// What the grid shows the matches of.
    searched: String,
    tone_open: bool,
    mounted: bool,
    /// Which glyphs the fonts here can draw, checked once.
    drawable: Vec<bool>,
    /// The frequently used emoji, taken once when the picker opens: with
    /// Shift it stays open, and a section that reordered under the pointer
    /// would send the next click to another emoji.
    frequent: Option<Vec<String>>,
    /// The focused cell, counted across the sections; `None`: the search
    /// field.
    active: Option<usize>,
    /// Where the grid is scrolled to, and how far it goes.
    scrolled: f32,
    scroll_end: f32,
}

impl PickerState {
    /// The picker for a reaction as it opens: one row, all of it a click on.
    pub fn short() -> Self {
        Self {
            short: true,
            at_end: true,
            ..Self::default()
        }
    }

    /// Whether the skin tones are open: Esc closes them, not the picker.
    pub fn tone_open(&self) -> bool {
        self.tone_open
    }
}

/// What the draft over its tray asks of the picker in it: `:herz` filters
/// the grid as its search does.
#[derive(Clone, Copy, Debug, Default)]
pub struct Typed<'a> {
    pub query: Option<&'a str>,
    /// Enter there, with Shift or without: the first match.
    pub enter: Option<bool>,
    /// ↓ there: into the grid.
    pub down: bool,
}

/// One section of the grid.
struct Section<'a> {
    /// Its icon in the bar and its heading; a search's matches have none.
    heading: Option<(Icon, &'a str)>,
    cells: Vec<&'a Glyph>,
}

impl Section<'_> {
    fn is_frequent(&self) -> bool {
        matches!(self.heading, Some((Icon::Clock, _)))
    }
}

/// The icons of the data's groups, in their order.
const GROUP_ICONS: [Icon; 9] = [
    Icon::Smile,
    Icon::Users,
    Icon::Leaf,
    Icon::Cup,
    Icon::Car,
    Icon::Ball,
    Icon::Bulb,
    Icon::Heart,
    Icon::Flag,
];

/// What the grid shows without a search: the frequently used emoji as they
/// were used, in their own tone, then every group in `tone`. Only emoji the
/// data knows and this device draws: a history from older data or another
/// emoji font leaves no empty box.
fn browse<'a>(
    d: &'a Data,
    frequent: &[String],
    tone: usize,
    drawable: &[bool],
) -> Vec<Section<'a>> {
    let used = frequent
        .iter()
        .filter_map(|e| d.index.get(e))
        .filter(|&&i| drawable[i])
        .map(|&i| &d.glyphs[i])
        .collect();
    let mut sections = vec![Section {
        heading: Some((Icon::Clock, texts::picker_frequent())),
        cells: used,
    }];
    sections.extend(
        GROUP_ICONS
            .into_iter()
            .zip(&d.groups)
            .map(|(icon, name)| Section {
                heading: Some((icon, name)),
                cells: Vec::new(),
            }),
    );
    for e in d.entries.iter().filter(|e| drawable[e.glyph]) {
        sections[1 + e.group]
            .cells
            .push(&d.glyphs[e.in_tone(tone, drawable)]);
    }
    sections.retain(|section| !section.cells.is_empty());
    sections
}

/// `findGlyphs`: every emoji whose name and search words hold all terms of
/// `query`, in `tone`. Where a term is a word of a skin tone's name ("winken
/// dunkle"), the variants named so, the ones in two tones too.
fn find<'a>(d: &'a Data, query: &str, tone: usize, drawable: &[bool]) -> Vec<&'a Glyph> {
    let query = query.to_lowercase();
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut found = Vec::new();
    for e in d.entries.iter().filter(|e| drawable[e.glyph]) {
        let others: Vec<&str> = terms
            .iter()
            .copied()
            .filter(|term| !e.haystack.contains(term))
            .collect();
        if others.is_empty() {
            found.push(&d.glyphs[e.in_tone(tone, drawable)]);
            continue;
        }
        found.extend(
            e.variants()
                .filter(|&i| drawable[i])
                .map(|i| &d.glyphs[i])
                .filter(|glyph| {
                    let name = format!("{} {}", glyph.emoji, glyph.label).to_lowercase();
                    let words: Vec<&str> = name
                        .split(|c: char| c.is_whitespace() || ",:".contains(c))
                        .collect();
                    others
                        .iter()
                        .all(|term| words.iter().any(|word| word.starts_with(term)))
                        && others.iter().any(|term| words.contains(term))
                }),
        );
    }
    found
}

/// The server's own emoji whose names hold `query`, ignoring case: those that
/// start with it first.
fn find_own<'a>(own: &'a [Glyph], query: &str) -> Vec<&'a Glyph> {
    let query = query.trim().replace(':', "").to_lowercase();
    let name = |glyph: &Glyph| glyph.label.trim_matches(':').to_lowercase();
    let (starts, rest): (Vec<&Glyph>, Vec<&Glyph>) = own
        .iter()
        .filter(|glyph| name(glyph).contains(&query))
        .partition(|glyph| name(glyph).starts_with(&query));
    starts.into_iter().chain(rest).collect()
}

/// A cell's side, as wide as the row leaves it at least, and between cells.
const CELL: f32 = 36.0;
const GAP: f32 = 2.0;
const ROW_HEIGHT: f32 = CELL + GAP;
/// A line of 16px, 4px above it and 4px below.
const HEADING_HEIGHT: f32 = 24.0;

/// Cells per row in `width`.
fn columns(width: f32) -> usize {
    (((width + GAP) / (CELL + GAP)).floor() as usize).max(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Heading,
    /// The cells from `first` on.
    Cells {
        first: usize,
        len: usize,
    },
}

/// One row of the grid: of which section, and how far down.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    section: usize,
    top: f32,
    kind: RowKind,
}

impl Row {
    fn height(self) -> f32 {
        match self.kind {
            RowKind::Heading => HEADING_HEIGHT,
            RowKind::Cells { .. } => ROW_HEIGHT,
        }
    }

    fn bottom(self) -> f32 {
        self.top + self.height()
    }

    fn holds(self, index: usize) -> bool {
        matches!(self.kind, RowKind::Cells { first, len } if (first..first + len).contains(&index))
    }
}

/// `gridRows` (components/emojiGrid.ts): the rows of `sections` (with a
/// heading or not, and their cells), which each start a new row of `cols`.
fn grid_rows(cols: usize, sections: impl IntoIterator<Item = (bool, usize)>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut start = 0;
    for (section, (heading, size)) in sections.into_iter().enumerate() {
        let cells = (0..size).step_by(cols).map(|offset| RowKind::Cells {
            first: start + offset,
            len: cols.min(size - offset),
        });
        for kind in heading.then_some(RowKind::Heading).into_iter().chain(cells) {
            let top = rows.last().map_or(0.0, |row| row.bottom());
            rows.push(Row { section, top, kind });
        }
        start += size;
    }
    rows
}

/// The section at the top edge of the grid scrolled to `scrolled`; at its
/// end the last one, which may be too short to get there.
fn section_in_view(rows: &[Row], scrolled: f32, scroll_end: f32) -> Option<usize> {
    if scroll_end > 0.0 && scrolled >= scroll_end - 1.0 {
        return rows.last().map(|row| row.section);
    }
    rows.iter()
        .find(|row| row.bottom() > scrolled + 1.0)
        .map(|row| row.section)
}

/// Where an arrow key moves the focused cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    To(usize),
    /// Up out of the first row: back to the search field.
    Search,
    Stay,
}

/// `gridStep` (components/emojiGrid.ts): up or down goes to the same column
/// of the next row of cells, or to its last cell when that row is shorter.
fn grid_step(key: egui::Key, index: usize, rows: &[Row]) -> Step {
    let lines: Vec<(usize, usize)> = rows
        .iter()
        .filter_map(|row| match row.kind {
            RowKind::Cells { first, len } => Some((first, len)),
            RowKind::Heading => None,
        })
        .collect();
    let Some(at) = lines
        .iter()
        .position(|&(first, len)| (first..first + len).contains(&index))
    else {
        return Step::Stay;
    };
    let total = lines.last().map_or(0, |(first, len)| first + len);
    let target = match key {
        egui::Key::ArrowLeft if index > 0 => return Step::To(index - 1),
        egui::Key::ArrowRight if index + 1 < total => return Step::To(index + 1),
        egui::Key::ArrowUp if at == 0 => return Step::Search,
        egui::Key::ArrowUp => at - 1,
        egui::Key::ArrowDown => at + 1,
        _ => return Step::Stay,
    };
    lines.get(target).map_or(Step::Stay, |&(first, len)| {
        Step::To(first + (index - lines[at].0).min(len - 1))
    })
}

/// Where the grid scrolls to for the cell `at`, reached from `from`: no
/// further than it takes to see its row, and the heading over it except on
/// the way down, where that came first.
fn reveal(rows: &[Row], at: usize, from: Option<usize>, scrolled: f32, height: f32) -> f32 {
    let Some(row) = rows.iter().position(|row| row.holds(at)) else {
        return scrolled;
    };
    let down = from
        .and_then(|from| rows.iter().position(|row| row.holds(from)))
        .is_some_and(|from| from < row);
    let over = row.checked_sub(1).map(|above| rows[above]);
    let top = match over {
        Some(over) if !down && over.kind == RowKind::Heading => over.top,
        _ => rows[row].top,
    };
    scrolled.min(top).max(rows[row].bottom() - height)
}

/// Emoji newer than the system font draws as boxes: those stay out.
pub(super) fn drawable(ctx: &egui::Context, emoji: &str) -> bool {
    let Some(first) = emoji.chars().next() else {
        return false;
    };
    if !emoji.contains('\u{200d}') && (first as u32) < 0x1f000 {
        return true;
    }
    let font = egui::FontId::new(24.0, egui::FontFamily::Proportional);
    ctx.fonts_mut(|f| f.has_glyph(&font, first))
}

/// A section's heading with its text at `min`.
fn heading(ui: &Ui, min: egui::Pos2, name: &str) {
    let block = Block::single(ui, name, META, Theme::of(ui.ctx()).c.muted);
    block.paint(ui.painter(), min);
    let rect = Rect::from_min_size(min, block.size());
    let resp = ui.interact(rect, ui.scope_id().with(("heading", name)), Sense::hover());
    crate::widgets::announce(&resp, egui::Role::Heading, name);
}

/// A cell of the grid or of the skin tones: the emoji in the middle of `r`,
/// with the fill and the pointer of a button under it.
fn paint_cell(ui: &Ui, r: Rect, resp: &egui::Response, emoji: &str, fill: Color32) {
    paint_button(ui, r, resp, fill);
    let glyph = Block::single(ui, emoji, GLYPH, Theme::of(ui.ctx()).c.text);
    glyph.paint(ui.painter(), r.center() - glyph.size() / 2.0);
}

fn paint_button(ui: &Ui, r: Rect, resp: &egui::Response, fill: Color32) {
    let theme = Theme::of(ui.ctx());
    let fill = if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        theme.c.hover
    } else {
        fill
    };
    ui.painter().rect_filled(r, corner(theme.radius.sm), fill);
}

/// The ring of a control inside the picker.
fn ring(ui: &Ui, r: Rect, resp: &egui::Response) {
    if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring_edge(ui.painter(), r, theme.radius.sm, &theme);
    }
}

/// The picker's hand in every skin tone.
const HANDS: [&str; 1 + emoji_tone::TONES] = ["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"];

/// `EmojiToneButton`: a hand in the chosen tone, which opens all six.
fn tone_button(ui: &mut Ui, rect: Rect, id: egui::Id, me: Uuid, open: &mut bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let tone = emoji_tone::get(ui.ctx(), me);
    let name = format!("{}: {}", texts::picker_tone(), texts::tones()[tone]);
    let button = ui.interact(rect, id, Sense::click());
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    paint_button(ui, rect, &button, Color32::TRANSPARENT);
    let hand = Block::single(ui, HANDS[tone], crate::text::glyph(18.0), c.text);
    hand.paint(ui.painter(), rect.center() - hand.size() / 2.0);
    ring(ui, rect, &button);
    if button.clicked() {
        *open = !*open;
    }
    if !*open {
        Tooltip::new(texts::picker_tone()).on_hover(&button, Side::Above);
        return;
    }
    let chosen = Popover::new(("emoji-tone", id), rect)
        .padding(8.0)
        .align_end()
        .show(ui.ctx(), |ui| {
            let mut chosen = None;
            ui.spacing_mut().item_spacing.x = GAP;
            ui.horizontal(|ui| {
                for (option, (hand, label)) in HANDS.into_iter().zip(texts::tones()).enumerate() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(CELL), Sense::click());
                    let current = option == tone;
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, current, label)
                    });
                    if current {
                        crate::widgets::popover::autofocus(&resp);
                    }
                    let fill = if current {
                        c.selected
                    } else {
                        Color32::TRANSPARENT
                    };
                    paint_cell(ui, r, &resp, hand, fill);
                    ring(ui, r, &resp);
                    Tooltip::new(label).on_hover(&resp, Side::Above);
                    if resp.clicked() {
                        chosen = Some(option);
                    }
                }
            });
            chosen
        });
    // A choice closes it, as Esc and a press outside do.
    if chosen == Some(None) {
        return;
    }
    if let Some(Some(tone)) = chosen {
        emoji_tone::choose(ui.ctx(), me, tone);
    }
    *open = false;
    ui.memory_mut(|m| m.request_focus(id));
}

/// The category buttons side by side in `bar`; returns the one clicked.
fn group_buttons(
    ui: &Ui,
    bar: Rect,
    id: egui::Id,
    sections: &[Section],
    in_view: Option<usize>,
) -> Option<usize> {
    let c = Theme::of(ui.ctx()).c;
    let width = bar.width() / sections.len() as f32;
    let mut clicked = None;
    for (n, section) in sections.iter().enumerate() {
        let Some((icon, name)) = section.heading else {
            continue;
        };
        let at = pos2(bar.left() + (n as f32 + 0.5) * width, bar.center().y);
        let rect = Rect::from_center_size(at, vec2(width.min(GROUP), GROUP));
        let resp = ui.interact(rect, id.with(icon), Sense::click());
        let current = in_view == Some(n);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, name));
        let fill = if current {
            c.selected
        } else {
            Color32::TRANSPARENT
        };
        paint_button(ui, rect, &resp, fill);
        let color = if current || resp.hovered() {
            c.text
        } else {
            c.muted
        };
        icons::paint_centered(ui.painter(), icon, rect, icons::MD, color);
        ring(ui, rect, &resp);
        Tooltip::new(name).on_hover(&resp, Side::Above);
        if resp.clicked() {
            clicked = Some(n);
        }
    }
    clicked
}

/// The search of a picker in `r`, its icon before it: a quiet field, as it
/// stands in another one or in a menu.
pub(super) fn search_field(
    ui: &mut Ui,
    r: Rect,
    id: egui::Id,
    text: &mut String,
    (name, hint): (&str, &str),
    max: usize,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let focused = ui.memory(|m| m.has_focus(id));
    ui.painter()
        .rect_filled(r, corner(theme.radius.sm), c.surface);
    if focused {
        crate::widgets::field_focus_ring(ui.painter(), r, theme.radius.sm, &theme, false);
    }
    let icon = Rect::from_min_size(r.min, vec2(30.0, r.height()));
    icons::paint_centered(ui.painter(), Icon::Search, icon, icons::SM, c.muted);
    let field = r.with_min_x(icon.right());
    let color = c.text;
    let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, _w: f32| {
        let mut job = crate::text::job(buf.as_str(), crate::text::BODY, color, None);
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let hint = crate::screens::shell::common::line(
        ui,
        hint,
        crate::text::BODY,
        c.subtle,
        field.width() - 8.0,
    );
    let top = r.center().y - hint.height() / 2.0;
    if text.is_empty() {
        hint.paint(ui.painter(), pos2(field.left(), top));
    }
    let line = Rect::from_min_max(
        pos2(field.left(), top),
        pos2(field.right() - 8.0, r.bottom()),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(line), |ui| {
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .desired_width(line.width())
            .char_limit(max)
            .layouter(&mut layouter)
            .show(ui)
            .response
            .response
            .accessible_name(name)
    });
    // The room around the line is the field's too.
    let around = ui.interact(r, id.with("around"), Sense::hover());
    if around.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        if ui.input(|i| i.pointer.primary_pressed()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
}

const GLYPH: TextStyle = crate::text::glyph(24.0);
/// A server's own emoji in its cell.
const PICTURE: f32 = 26.0;
/// The line with the search.
pub(super) const LINE: f32 = 32.0;
/// A category's button.
const GROUP: f32 = 30.0;
/// Between the lines over the grid.
pub(super) const LINE_GAP: f32 = 8.0;
/// From here the categories stand beside the search.
const WIDE: f32 = 580.0;
/// From here they have a line of their own; lower, the grid needs it.
const TALL: f32 = 250.0;

/// Enter (`Some(false)`) or Shift+Enter (`Some(true)`), consumed.
fn consume_enter(input: &mut egui::InputState) -> Option<bool> {
    // Shift first: the plain pattern would match Shift+Enter too.
    if input.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter) {
        Some(true)
    } else if input.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
        Some(false)
    } else {
        None
    }
}

/// The picker for the account `me` (whose frequently used emoji it shows)
/// with the server's `own` emoji, which are picked as their token, in `area`
/// on a surface in `ground`. The caller counts the use, the picker does not.
/// `marked`: the emoji given already, which the grid shows as picked
/// (GEL-100). Returns what was picked, and whether Shift keeps it open.
#[allow(clippy::too_many_arguments)]
pub fn body(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    area: Rect,
    ground: Color32,
    me: Uuid,
    own: OwnEmoji,
    marked: &[String],
    typed: Typed,
    state: &mut PickerState,
) -> Option<(String, bool)> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let d = data();
    let cols = columns(area.width());
    let ranked = state
        .frequent
        .get_or_insert_with(|| emoji_usage::ranked(ui.ctx(), me, None, emoji_usage::FREQUENT_MAX))
        .clone();
    let own_glyphs: Vec<Glyph> = own.list.iter().map(Glyph::own).collect();
    let mut picked: Option<(String, bool)> = None;

    let input_id = egui::Id::unique(("gelabber-emoji-search", id));
    // The keys are read before the search field is shown, so it does not
    // also take them; they act once the cells are known.
    let focused = ui.memory(|m| m.focused());
    if focused.is_some() && state.active.is_some() {
        // Another control took the keyboard (Tab, a click).
        state.active = None;
    }
    let (mut search_down, mut search_enter) = (typed.down, typed.enter);
    let (mut grid_keys, mut grid_enter) = (Vec::new(), None);
    if focused == Some(input_id) {
        ui.input_mut(|i| {
            search_down = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
            search_enter = consume_enter(i);
        });
    } else if state.active.is_some() && focused.is_none() && !state.tone_open {
        // Not while the skin tones are open: their keys are their own.
        ui.input_mut(|i| {
            for key in [
                egui::Key::ArrowLeft,
                egui::Key::ArrowRight,
                egui::Key::ArrowUp,
                egui::Key::ArrowDown,
            ] {
                if i.consume_key(egui::Modifiers::NONE, key) {
                    grid_keys.push(key);
                }
            }
            grid_enter = consume_enter(i);
        });
    }
    if search_down || !grid_keys.is_empty() {
        // The arrows are the picker's: egui would also move the keyboard to
        // the next widget that way at the frame's end.
        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }

    if state.drawable.len() != d.glyphs.len() {
        state.drawable = d.glyphs.iter().map(|g| drawable(ui, &g.emoji)).collect();
    }
    let tone = emoji_tone::get(ui.ctx(), me);
    // What was used most is a row at the top, not a page of it.
    let ranked = &ranked[..ranked.len().min(if cols < 12 { 2 * cols } else { cols })];
    let mut browsed = browse(d, ranked, tone, &state.drawable);
    if !own_glyphs.is_empty() {
        let section = Section {
            heading: Some((Icon::Image, texts::picker_server())),
            cells: own_glyphs.iter().collect(),
        };
        let used = matches!(browsed.first(), Some(first) if first.is_frequent());
        browsed.insert(usize::from(used), section);
    }

    // The line over the grid: the search, the categories where they fit
    // beside it, the skin tone.
    let line = Rect::from_min_size(area.min, vec2(area.width(), LINE));
    let groups = GROUP * browsed.len() as f32;
    let wide = area.width() >= WIDE;
    let tone_rect = Rect::from_min_max(pos2(line.right() - LINE, line.top()), line.max);
    let bar = if wide {
        let right = tone_rect.left() - 4.0;
        Some(Rect::from_min_max(
            pos2(right - groups, line.top()),
            pos2(right, line.bottom()),
        ))
    } else {
        (area.height() >= TALL).then(|| {
            Rect::from_min_size(
                pos2(area.left(), line.bottom() + LINE_GAP / 2.0),
                vec2(area.width(), GROUP),
            )
        })
    };
    let search_right = match bar {
        Some(bar) if wide => bar.left() - LINE_GAP,
        _ => tone_rect.left() - 4.0,
    };
    let before = state.query.clone();
    search_field(
        ui,
        line.with_max_x(search_right),
        input_id,
        &mut state.query,
        (texts::picker_search(), texts::picker_search()),
        usize::MAX,
    );
    if !state.mounted {
        state.mounted = true;
        ui.memory_mut(|m| m.request_focus(input_id));
    }
    tone_button(
        ui,
        tone_rect,
        egui::Id::unique(("gelabber-emoji-tone-button", id)),
        me,
        &mut state.tone_open,
    );

    let headed = browsed.iter().map(|section| (true, section.cells.len()));
    let browsed_rows = grid_rows(cols, headed);
    let mut scroll_to = None;
    let query = |state: &PickerState| match typed.query {
        Some(typed) if state.query.trim().is_empty() => typed.to_owned(),
        _ => state.query.trim().to_owned(),
    };
    let wanted = query(state);
    if state.query != before || state.searched != wanted {
        // Another search starts at its first match.
        state.active = None;
        scroll_to = Some(0.0);
    }
    let mut jump = None;
    if let Some(bar) = bar {
        let in_view = wanted
            .is_empty()
            .then(|| section_in_view(&browsed_rows, state.scrolled, state.scroll_end))
            .flatten();
        let bar_id = egui::Id::unique(("gelabber-emoji-groups", id));
        jump = group_buttons(ui, bar, bar_id, &browsed, in_view);
    }
    if let Some(section) = jump {
        // A category ends a search, and the arrows go on there.
        state.query.clear();
        scroll_to = browsed_rows
            .iter()
            .find(|row| row.section == section)
            .map(|row| row.top);
    }
    let wanted = query(state);
    state.searched.clone_from(&wanted);
    let (sections, rows) = if wanted.is_empty() {
        (browsed, browsed_rows)
    } else {
        let mut cells = find_own(&own_glyphs, &wanted);
        cells.extend(find(d, &wanted, tone, &state.drawable));
        let rows = grid_rows(cols, [(false, cells.len())]);
        let found = Section {
            heading: None,
            cells,
        };
        (vec![found], rows)
    };
    let cells: Vec<&Glyph> = sections
        .iter()
        .flat_map(|section| section.cells.iter().copied())
        .collect();

    // The keys read above, now that the cells are known.
    state.active = state.active.filter(|&i| i < cells.len());
    let was_active = state.active;
    let leave_field = |ui: &Ui| {
        ui.memory_mut(|m| {
            if let Some(focused) = m.focused() {
                m.surrender_focus(focused);
            }
        });
    };
    if let Some(section) = jump {
        state.active = Some(sections[..section].iter().map(|s| s.cells.len()).sum());
        leave_field(ui);
    }
    if search_down && !cells.is_empty() {
        state.active = Some(0);
        leave_field(ui);
    }
    if let (Some(shift), Some(first)) = (search_enter, cells.first()) {
        picked = Some((first.emoji.clone(), shift));
    }
    for key in grid_keys {
        let Some(at) = state.active else { break };
        match grid_step(key, at, &rows) {
            Step::To(n) => state.active = Some(n),
            Step::Search => {
                state.active = None;
                ui.memory_mut(|m| m.request_focus(input_id));
            }
            Step::Stay => {}
        }
    }
    if let (Some(shift), Some(at)) = (grid_enter, state.active) {
        picked = Some((cells[at].emoji.clone(), shift));
    }

    let top = match bar {
        Some(bar) if !wide => bar.bottom() + LINE_GAP / 2.0,
        _ => line.bottom() + LINE_GAP,
    };
    // One height whatever is found, so nothing moves while typing.
    let view = Rect::from_min_max(
        pos2(area.left(), top),
        area.max.max(pos2(area.right(), top)),
    );
    if cells.is_empty() {
        let none = Block::single(ui, texts::picker_none(), UI, c.muted);
        none.paint(ui.painter(), view.center() - none.size() / 2.0);
        let resp = ui.interact(view, input_id.with("none"), Sense::hover());
        crate::widgets::announce(&resp, egui::Role::Status, texts::picker_none());
    }
    let total = rows.last().map_or(0.0, |row| row.bottom());
    state.scroll_end = (total - view.height()).max(0.0);
    if let Some(at) = state.active
        && state.active != was_active
        && jump.is_none()
    {
        scroll_to = Some(reveal(&rows, at, was_active, state.scrolled, view.height()));
    }
    let mut scroller = egui::ScrollArea::vertical()
        .id_salt(("gelabber-emoji-grid", id))
        .max_height(view.height())
        .auto_shrink(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(offset) = scroll_to {
        scroller = scroller.vertical_scroll_offset(offset.clamp(0.0, state.scroll_end));
    }
    let cell_id = egui::Id::unique(("gelabber-emoji", id));
    let active = state.active;
    let mut clicked_cell = None;
    let cell = vec2(
        (area.width() - (cols as f32 - 1.0) * GAP) / cols as f32,
        CELL,
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view));
    let scrolled = scroll::soft(&mut child, scroller, ground, 0.0, |ui| {
        ui.set_width(area.width());
        ui.set_height(total);
        let origin = ui.max_rect().min;
        let shown = ui.clip_rect().y_range();
        let first = rows.partition_point(|row| origin.y + row.bottom() <= shown.min);
        for row in rows[first..]
            .iter()
            .take_while(|row| origin.y + row.top < shown.max)
        {
            let top = origin.y + row.top;
            let RowKind::Cells { first, len } = row.kind else {
                if let Some((_, name)) = sections[row.section].heading {
                    heading(ui, pos2(origin.x + 4.0, top + 4.0), name);
                }
                continue;
            };
            for (column, glyph) in cells[first..first + len].iter().enumerate() {
                let n = first + column;
                let left = origin.x + column as f32 * (cell.x + GAP);
                let r = Rect::from_min_size(pos2(left, top), cell);
                let resp = ui.interact(r, cell_id.with(n), Sense::click());
                let Glyph { emoji, label, .. } = glyph;
                let given = marked.iter().any(|m| same_reaction(m, emoji));
                paint_glyph(ui, own.images, r, &resp, glyph, given);
                if active == Some(n) {
                    crate::widgets::focus_ring_edge(ui.painter(), r, theme.radius.sm, &theme);
                }
                Tooltip::new(label).on_hover(&resp, Side::Above);
                if resp.clicked() {
                    picked = Some((emoji.clone(), clicked_with_shift(ui)));
                    clicked_cell = Some(n);
                }
            }
        }
    })
    .state
    .clamped_offset()
    .y;
    if scrolled != state.scrolled {
        // The bar above was drawn for the place before.
        state.scrolled = scrolled;
        ui.ctx().request_repaint();
    }
    if clicked_cell.is_some() {
        // The click took the keyboard from the search field: the arrows go
        // on from the clicked cell (Shift kept it open).
        state.active = clicked_cell;
    }
    picked
}

/// The button of `glyph` in `r`; `given` already, it looks chosen.
fn paint_glyph(
    ui: &Ui,
    images: &crate::images::Images,
    r: Rect,
    resp: &egui::Response,
    glyph: &Glyph,
    given: bool,
) {
    let label = &glyph.label;
    resp.widget_info(|| {
        let role = egui::Role::Button;
        if given {
            egui::WidgetInfo::selected(role, true, true, label)
        } else {
            egui::WidgetInfo::labeled(role, true, label)
        }
    });
    let fill = if given {
        Theme::of(ui.ctx()).c.selected
    } else {
        Color32::TRANSPARENT
    };
    match &glyph.picture {
        Some(url) => {
            paint_button(ui, r, resp, fill);
            let place = Rect::from_center_size(r.center(), Vec2::splat(PICTURE));
            own_emoji::paint(ui.painter(), images, url, place);
        }
        None => paint_cell(ui, r, resp, &glyph.emoji, fill),
    }
}

/// The popover's content: nine cells wide.
const PANEL: Vec2 = vec2(9.0 * (CELL + GAP) - GAP, 336.0);
/// The row it opens as for a reaction: [`QUICK`]'s number, and "Mehr".
const SHORT_WIDTH: f32 = (QUICK.len() + 1) as f32 * (CELL + GAP) - GAP;
/// Its padding and its border on both sides.
const PANEL_EDGE: f32 = 2.0 * 9.0;

/// The picker, named `title`, in a popover at the control that opened it.
/// The caller counts the use, as with [`body`].
pub fn show(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    title: &str,
    me: Uuid,
    own: OwnEmoji,
    marked: &[String],
    state: &mut PickerState,
) -> Option<PickerEvent> {
    let anchor = *state.anchor.get_or_insert_with(|| {
        // The keyboard comes back to where it was.
        state.opener = ctx
            .memory(|m| m.focused())
            .filter(|_| crate::widgets::keyboard_focus(ctx));
        crate::widgets::opener::place(ctx)
    });
    // Its Esc closes the skin tones, not the picker.
    let tone_open = state.tone_open;
    let mut picked = None;
    let room = ctx.content_rect().height() - 2.0 * 8.0 - PANEL_EDGE;
    let width = PANEL_EDGE + if state.short { SHORT_WIDTH } else { PANEL.x };
    let mut popover = Popover::new(("emoji", id), anchor)
        .padding(8.0)
        .min_width(width)
        .max_width(width);
    if state.at_end {
        popover = popover.align_end();
    }
    let open = popover.show(ctx, |ui| {
        if state.short {
            let panel = crate::widgets::float::panel(ui.ctx());
            let named = ui.interact(panel, ui.scope_id().with("name"), Sense::hover());
            crate::widgets::announce(&named, egui::Role::Dialog, title);
            picked = short_row(ui, me, own, marked, state);
            return;
        }
        let size = vec2(PANEL.x, PANEL.y.min(room));
        let (area, resp) = ui.allocate_exact_size(size, Sense::hover());
        crate::widgets::announce(&resp, egui::Role::Dialog, title);
        let ground = Theme::of(ui.ctx()).c.elevated;
        let typed = Typed::default();
        picked = body(ui, id, area, ground, me, own, marked, typed, state);
    });
    let closed = open.is_none() && !tone_open;
    let done = match picked {
        Some((_, keep_open)) => !keep_open,
        None => closed && ctx.input(|i| i.key_pressed(egui::Key::Escape)),
    };
    if let Some(opener) = state.opener.filter(|_| done) {
        ctx.memory_mut(|m| m.request_focus(opener));
    }
    if let Some((emoji, keep_open)) = picked {
        return Some(PickerEvent::Picked { emoji, keep_open });
    }
    closed.then_some(PickerEvent::Closed)
}

/// The reactions before anyone gave one, and the row's rest after few.
pub(super) const QUICK: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🎉"];

/// What `me` reacts with most, then the usual ones, `n` in all.
pub(super) fn quick(ctx: &egui::Context, me: Uuid, n: usize) -> Vec<String> {
    let mut quick = emoji_usage::ranked(ctx, me, Some(emoji_usage::Use::Reaction), n);
    quick.retain(|emoji| data().index.contains_key(emoji) && drawable(ctx, emoji));
    for usual in QUICK {
        if !quick.iter().any(|q| same_reaction(q, usual)) {
            quick.push(usual.to_owned());
        }
    }
    quick.truncate(n);
    quick
}

/// One row to react from, and "Mehr", which opens all of it. So does typing.
fn short_row(
    ui: &mut Ui,
    me: Uuid,
    own: OwnEmoji,
    marked: &[String],
    state: &mut PickerState,
) -> Option<(String, bool)> {
    let quick = quick(ui.ctx(), me, QUICK.len());
    let (row, _) = ui.allocate_exact_size(vec2(SHORT_WIDTH, CELL), Sense::hover());
    let id = ui.scope_id().with("short");
    let place = |n: usize| {
        let left = row.left() + n as f32 * (CELL + GAP);
        Rect::from_min_size(pos2(left, row.top()), Vec2::splat(CELL))
    };
    let mut picked = None;
    for (n, emoji) in quick.into_iter().enumerate() {
        let r = place(n);
        let resp = ui.interact(r, id.with(n), Sense::click());
        crate::widgets::popover::focus_first(&resp);
        let given = marked.iter().any(|m| same_reaction(m, &emoji));
        let glyph = Glyph {
            label: label_of(&emoji).unwrap_or(&emoji).to_owned(),
            emoji,
            picture: None,
        };
        paint_glyph(ui, own.images, r, &resp, &glyph, given);
        ring(ui, r, &resp);
        Tooltip::new(&glyph.label).on_hover(&resp, Side::Above);
        if resp.clicked() {
            picked = Some((glyph.emoji, clicked_with_shift(ui)));
        }
    }
    let r = place(QUICK.len());
    let more = ui.interact(r, id.with("more"), Sense::click());
    let name = texts::picker_more();
    more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    paint_button(ui, r, &more, Color32::TRANSPARENT);
    let c = Theme::of(ui.ctx()).c;
    let ink = if more.hovered() { c.text } else { c.muted };
    icons::paint_centered(ui.painter(), Icon::Plus, r, icons::MD, ink);
    ring(ui, r, &more);
    Tooltip::new(name).on_hover(&more, Side::Above);
    // The key that opened it is not typed into it.
    let opening = crate::widgets::popover::opening(ui.ctx());
    let typed: String = ui.input(|i| {
        i.events
            .iter()
            .filter(|_| !opening)
            .filter_map(|event| match event {
                egui::Event::Text(text) if !text.trim().is_empty() => Some(text.as_str()),
                _ => None,
            })
            .collect()
    });
    if more.clicked() || !typed.is_empty() {
        state.short = false;
        state.query = typed;
        ui.ctx().request_repaint();
    }
    picked
}

/// Whether the click that ended in this frame had Shift held: from the
/// release itself, which carries the modifiers of that moment; the
/// frame's modifiers may already have moved on.
fn clicked_with_shift(ui: &Ui) -> bool {
    ui.input(|i| {
        i.events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                    ..
                } => Some(modifiers.shift),
                _ => None,
            })
            .unwrap_or(i.modifiers.shift)
    })
}

#[cfg(test)]
mod tests {
    use egui::{Key, Modifiers};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_i18n::{Locale, on_this_thread};
    use uuid::Uuid;

    use super::*;

    type Picker = (PickerState, Vec<PickerEvent>, Vec<ServerEmoji>);

    /// The picker as the composer opens it, every emoji drawable (CI has
    /// no colour emoji font, and the real check would hide most cells).
    fn picker(frequent: &[&str], query: &str) -> Harness<'static, Picker> {
        picker_with(frequent, query, Vec::new())
    }

    /// [`picker`] in a server with emoji of its own.
    fn picker_with(
        frequent: &[&str],
        query: &str,
        own: Vec<ServerEmoji>,
    ) -> Harness<'static, Picker> {
        let state = PickerState {
            query: query.to_owned(),
            drawable: vec![true; data().glyphs.len()],
            frequent: Some(frequent.iter().map(|e| (*e).to_owned()).collect()),
            ..PickerState::default()
        };
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            // Every emoji counts as drawable here, also those this
            // machine's emoji font lacks.
            .allow_missing_glyphs()
            .build_ui_state(
                |ui, (state, events, own): &mut Picker| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                    let ctx = ui.ctx().clone();
                    let me = Uuid::from_u128(1);
                    let own = OwnEmoji {
                        list: own,
                        images: crate::images::tests::none(),
                    };
                    if let Some(event) = show(&ctx, "test", "Emoji einfügen", me, own, &[], state)
                    {
                        events.push(event);
                    }
                },
                (state, Vec::new(), own),
            );
        harness.run();
        harness
    }

    fn press(harness: &mut Harness<'static, Picker>, keys: &[Key]) {
        for key in keys {
            harness.key_press(*key);
            harness.run();
        }
    }

    fn picked(emoji: &str, keep_open: bool) -> PickerEvent {
        PickerEvent::Picked {
            emoji: emoji.to_owned(),
            keep_open,
        }
    }

    fn rows_of(sizes: &[usize], heading: bool) -> Vec<Row> {
        grid_rows(8, sizes.iter().map(|size| (heading, *size)))
    }

    /// The web runs the same table (components/emojiGrid.test.ts).
    #[test]
    fn grid_steps_by_rows_across_the_sections() {
        use Step::{Search, Stay, To};
        let table = [
            (&[3, 20][..], Key::ArrowDown, 1, To(4)),
            (&[3, 20], Key::ArrowDown, 2, To(5)),
            (&[3, 20], Key::ArrowUp, 10, To(2)),
            (&[3, 20], Key::ArrowUp, 3, To(0)),
            (&[3, 20], Key::ArrowUp, 0, Search),
            (&[3, 20], Key::ArrowDown, 18, To(22)),
            (&[3, 20], Key::ArrowDown, 20, Stay),
            (&[3, 20], Key::ArrowRight, 2, To(3)),
            (&[3, 20], Key::ArrowRight, 22, Stay),
            (&[3, 20], Key::ArrowLeft, 3, To(2)),
            (&[3, 20], Key::ArrowLeft, 0, Stay),
            (&[0, 20], Key::ArrowUp, 5, Search),
            (&[0, 20], Key::ArrowDown, 5, To(13)),
            (&[3, 20], Key::Enter, 1, Stay),
            (&[0, 0], Key::ArrowDown, 0, Stay),
            (&[8, 3, 8], Key::ArrowDown, 7, To(10)),
            (&[8, 3, 8], Key::ArrowDown, 10, To(13)),
        ];
        for (sizes, key, index, step) in table {
            for heading in [false, true] {
                assert_eq!(
                    grid_step(key, index, &rows_of(sizes, heading)),
                    step,
                    "{sizes:?} {key:?} {index}"
                );
            }
        }
    }

    #[test]
    fn the_section_at_the_top_edge_is_in_view() {
        // Headings at 0, 62 and 124; the end at 186.
        let rows = rows_of(&[3, 8, 1], true);
        let at = |scrolled| section_in_view(&rows, scrolled, 200.0);
        assert_eq!(at(0.0), Some(0));
        assert_eq!(at(60.0), Some(0));
        assert_eq!(at(62.0), Some(1));
        // The last one though its heading is not at the top.
        assert_eq!(at(200.0), Some(2));
        assert_eq!(section_in_view(&[], 0.0, 0.0), None);
    }

    /// The web runs the same cases (messages/emojiData.test.ts).
    #[test]
    fn each_emoji_is_listed_once_with_its_skin_tones() {
        let _german = on_this_thread(Locale::De);
        let d = data();
        let toned = |emoji: &str| {
            emoji
                .chars()
                .any(|c| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c))
        };
        assert!(d.entries.iter().all(|e| !toned(&d.glyphs[e.glyph].emoji)));
        let people = d.groups.iter().position(|g| g == "Menschen und Körper");
        let people = d.entries.iter().filter(|e| Some(e.group) == people);
        assert_eq!(people.count(), 390);
        assert_eq!((d.glyphs.len(), d.index.len()), (3963, 3963));
        assert_eq!(d.groups.len(), GROUP_ICONS.len());
    }

    #[test]
    fn the_search() {
        let _german = on_this_thread(Locale::De);
        let d = data();
        let without = |query: &str, tone: usize, missing: &str| -> Vec<&str> {
            let drawable: Vec<bool> = d.glyphs.iter().map(|g| g.emoji != missing).collect();
            let found = find(d, query, tone, &drawable);
            found.iter().map(|g| g.emoji.as_str()).collect()
        };
        let found = |query: &str, tone: usize| without(query, tone, "");
        // Once, in the chosen tone.
        assert_eq!(found("winkende hand", 0), ["👋"]);
        assert_eq!(found("winkende hand", 4), ["👋🏾"]);
        assert_eq!(found("konfettibombe", 4), ["🎉"]);
        assert_eq!(without("winkende hand", 4, "👋🏾"), ["👋"]);
        assert!(without("winkende hand", 4, "👋").is_empty());
        // The variant a skin tone's name asks for, two tones too.
        assert_eq!(found("winkende hand dunkle", 2), ["👋🏿"]);
        assert_eq!(found("👋🏿", 0), ["👋🏿"]);
        assert_eq!(found("handschlag mittlere dunkle", 2), ["🫱🏽‍🫲🏿", "🫱🏿‍🫲🏽"]);
        // A part of "Hautfarbe" on the way to another word asks for none.
        assert!(found("ha", 0).iter().all(|e| !e.contains('\u{1f3fb}')));
    }

    /// Whether the grid has the frequently used emoji.
    fn has_section(harness: &Harness<'static, Picker>) -> bool {
        harness
            .query_by_role_and_label(egui::accesskit::Role::Heading, "Häufig verwendet")
            .is_some()
    }

    #[test]
    fn a_new_user_has_no_section() {
        let _german = on_this_thread(Locale::De);
        let harness = picker(&[], "");
        assert!(!has_section(&harness));
        assert!(
            harness
                .query_by_role_and_label(egui::accesskit::Role::Button, "grinsendes Gesicht")
                .is_some()
        );
    }

    /// GEL-349: the server's own emoji follow those used most, with a
    /// category of their own, and are picked as their token; the search finds them by a part of
    /// their name, before the others.
    #[test]
    fn the_servers_emoji_come_before_the_others() {
        use crate::screens::chat::own_emoji::tests::emoji;
        let _german = on_this_thread(Locale::De);
        let own = || {
            vec![
                emoji(1, "Herzblatt"),
                emoji(2, "party"),
                emoji(3, "mein_HERZ"),
            ]
        };
        let mut harness = picker_with(&["🎉"], "", own());
        let headings: Vec<_> = harness
            .query_all_by_role(egui::accesskit::Role::Heading)
            .filter_map(|node| node.accesskit_node().label())
            .take(3)
            .collect();
        assert_eq!(headings[..2], ["Häufig verwendet", "Emojis dieses Servers"]);
        button(&harness, "Emojis dieses Servers");
        button(&harness, ":party:").click();
        harness.run();
        assert_eq!(harness.state().1, [picked(&own()[1].token(), false)]);

        let mut harness = picker_with(&[], "herz", own());
        press(
            &mut harness,
            &[Key::ArrowDown, Key::Enter, Key::ArrowRight, Key::Enter],
        );
        press(&mut harness, &[Key::ArrowRight, Key::Enter]);
        let [first, second, third] = &harness.state().1[..] else {
            panic!("not three picks");
        };
        assert_eq!(*first, picked(&own()[0].token(), false));
        assert_eq!(*second, picked(&own()[2].token(), false));
        let PickerEvent::Picked { emoji, .. } = third else {
            panic!("closed");
        };
        assert!(emoji_len(emoji).is_some(), "{emoji}");
        // Without any there is neither the section nor its category.
        let harness = picker(&[], "");
        assert!(harness.query_by_label("Emojis dieses Servers").is_none());
    }

    #[test]
    fn the_section_comes_first_in_the_order_given() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&["🎉", "👍"], "");
        assert!(has_section(&harness));
        press(&mut harness, &[Key::ArrowDown, Key::Enter]);
        assert_eq!(harness.state().1, [picked("🎉", false)]);
        press(&mut harness, &[Key::ArrowRight, Key::Enter]);
        assert_eq!(
            harness.state().1,
            [picked("🎉", false), picked("👍", false)]
        );
    }

    #[test]
    fn frequent_cells_are_known_and_drawable() {
        let _german = on_this_thread(Locale::De);
        let thumbs = data().index["👍"];
        let mut harness = picker(&["nope", "👍"], "");
        harness.state_mut().0.drawable[thumbs] = false;
        harness.run();
        assert!(!has_section(&harness));
        harness.state_mut().0.drawable[thumbs] = true;
        harness.run();
        assert!(has_section(&harness));
        press(&mut harness, &[Key::ArrowDown, Key::Enter]);
        press(&mut harness, &[Key::ArrowRight, Key::Enter]);
        assert_eq!(
            harness.state().1,
            [picked("👍", false), picked("😀", false)]
        );
    }

    #[test]
    fn the_section_hides_while_filtering() {
        let _german = on_this_thread(Locale::De);
        let harness = picker(&["👍"], "herz");
        assert!(!has_section(&harness));
    }

    #[test]
    fn arrow_keys_walk_the_grid_and_enter_picks() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&[], "");
        press(&mut harness, &[Key::ArrowDown, Key::ArrowRight, Key::Enter]);
        assert_eq!(harness.state().1, [picked("😃", false)]);
        press(&mut harness, &[Key::ArrowDown, Key::Enter]);
        assert_eq!(
            harness.state().1,
            [picked("😃", false), picked("🫠", false)]
        );
    }

    #[test]
    fn arrow_up_from_the_first_row_returns_to_the_search_field() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&[], "");
        press(&mut harness, &[Key::ArrowDown]);
        assert_eq!(harness.state().0.active, Some(0));
        press(&mut harness, &[Key::ArrowUp]);
        assert_eq!(harness.state().0.active, None);
        let search = egui::Id::unique(("gelabber-emoji-search", "test"));
        assert_eq!(harness.ctx.memory(|m| m.focused()), Some(search));
    }

    #[test]
    fn shift_enter_and_shift_click_keep_the_picker_open() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&[], "");
        press(&mut harness, &[Key::ArrowDown]);
        harness.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
        harness.run();
        let cell = |h: &Harness<'static, Picker>| {
            h.get_by_role_and_label(
                egui::accesskit::Role::Button,
                "grinsendes Gesicht mit großen Augen",
            )
            .click_modifiers(Modifiers::SHIFT)
        };
        cell(&harness);
        harness.run();
        harness
            .get_by_role_and_label(
                egui::accesskit::Role::Button,
                "grinsendes Gesicht mit großen Augen",
            )
            .click();
        harness.run();
        assert_eq!(
            harness.state().1,
            [picked("😀", true), picked("😃", true), picked("😃", false)]
        );
    }

    #[test]
    fn the_arrows_go_on_from_a_clicked_cell() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&[], "");
        harness
            .get_by_role_and_label(
                egui::accesskit::Role::Button,
                "grinsendes Gesicht mit großen Augen",
            )
            .click_modifiers(Modifiers::SHIFT);
        harness.run();
        assert_eq!(harness.state().0.active, Some(1));
        press(&mut harness, &[Key::ArrowRight, Key::Enter]);
        assert_eq!(harness.state().1, [picked("😃", true), picked("😄", false)]);
    }

    /// Enter belongs to the control that has the keyboard: after Tab from
    /// the search field it is the next control's, and picks no emoji.
    #[test]
    fn enter_on_another_control_picks_nothing() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&[], "");
        let search = egui::Id::unique(("gelabber-emoji-search", "test"));
        assert_eq!(harness.ctx.memory(|m| m.focused()), Some(search));
        press(&mut harness, &[Key::Tab]);
        let focused = harness.ctx.memory(|m| m.focused());
        assert!(focused.is_some_and(|id| id != search), "{focused:?}");
        press(&mut harness, &[Key::Enter]);
        assert!(
            !harness
                .state()
                .1
                .iter()
                .any(|event| matches!(event, PickerEvent::Picked { .. })),
            "{:?}",
            harness.state().1
        );
    }

    #[test]
    fn enter_in_the_search_field_picks_the_first_match() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&[], "daumen hoch");
        press(&mut harness, &[Key::Enter]);
        assert_eq!(harness.state().1, [picked("👍", false)]);
        let mut harness = picker(&["🎉"], "zzzzqq");
        press(&mut harness, &[Key::Enter]);
        assert!(harness.state().1.is_empty());
        // With an empty search the first cell shown is the first frequent one.
        let mut harness = picker(&["🎉"], "");
        press(&mut harness, &[Key::Enter]);
        assert_eq!(harness.state().1, [picked("🎉", false)]);
    }

    #[test]
    fn escape_closes() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&[], "");
        press(&mut harness, &[Key::Escape]);
        assert_eq!(harness.state().1, [PickerEvent::Closed]);
        let mut harness = picker(&[], "");
        press(&mut harness, &[Key::ArrowDown, Key::Escape]);
        assert_eq!(harness.state().1, [PickerEvent::Closed]);
    }

    fn button<'a>(harness: &'a Harness<'static, Picker>, name: &'a str) -> egui_kittest::Node<'a> {
        harness.get_by_role_and_label(egui::accesskit::Role::Button, name)
    }

    /// The marked category.
    fn in_view(harness: &Harness<'static, Picker>) -> Option<&'static str> {
        data().groups.iter().map(String::as_str).find(|name| {
            button(harness, name).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
        })
    }

    #[test]
    fn a_category_is_one_click_away_and_marked() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&[], "herz");
        assert_eq!(in_view(&harness), None);
        button(&harness, "Essen und Trinken").click();
        harness.run();
        // It ended the search, and the arrows go on there.
        assert_eq!(in_view(&harness), Some("Essen und Trinken"));
        press(&mut harness, &[Key::ArrowRight, Key::Enter]);
        assert_eq!(harness.state().1, [picked("🍈", false)]);
        press(&mut harness, &[Key::ArrowUp]);
        assert_eq!(in_view(&harness), Some("Tiere und Natur"));
        button(&harness, "Flaggen").click();
        harness.run();
        assert_eq!(in_view(&harness), Some("Flaggen"));
    }

    #[test]
    fn the_grid_scrolls_through_every_category() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&["🎉"], "");
        press(&mut harness, &[Key::ArrowDown]);
        let cells = data().entries.len() + 1;
        let seen = |h: &Harness<'static, Picker>, name: &str| {
            let role = egui::accesskit::Role::Button;
            h.query_by_role_and_label(role, name).is_some()
        };
        assert!(!seen(&harness, "Flagge: Wales"));
        // Every row down, and the focused cell stays in view.
        for _ in 0..cells.div_ceil(columns(PANEL.x)) + 10 {
            press(&mut harness, &[Key::ArrowDown]);
            let (state, ..) = harness.state();
            let rows = state.active.expect("a cell");
            assert!(rows < cells);
        }
        assert!(seen(&harness, "Flagge: Wales"));
        assert_eq!(in_view(&harness), Some("Flaggen"));
    }

    #[test]
    fn the_chosen_tone_applies_and_is_kept() {
        let config = crate::platform::paths::testing::TempConfig::new("picker-tone");
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&["👍🏿"], "");
        button(&harness, "Hautfarbe: Standard").click();
        harness.run();
        // Esc closes the six tones first.
        press(&mut harness, &[Key::Escape]);
        assert!(harness.query_by_label("Mittel").is_none());
        assert_eq!(harness.state().1, []);
        button(&harness, "Hautfarbe: Standard").click();
        harness.run();
        button(&harness, "Mittel").click();
        harness.run();
        button(&harness, "Hautfarbe: Mittel");
        assert!(harness.query_by_label("Mitteldunkel").is_none());
        harness.state_mut().0.query = "winkende".into();
        harness.run();
        button(&harness, "winkende Hand: mittlere Hautfarbe").click();
        harness.run();
        // What was used most stays as it was used.
        harness.state_mut().0.query.clear();
        harness.run();
        button(&harness, "Daumen hoch: dunkle Hautfarbe").click();
        harness.run();
        assert_eq!(
            harness.state().1,
            [picked("👋🏽", false), picked("👍🏿", false)]
        );
        assert_eq!(
            emoji_tone::get(&egui::Context::default(), Uuid::from_u128(1)),
            3
        );
        drop(config);
    }

    #[test]
    fn emoji_have_their_names() {
        let _german = on_this_thread(Locale::De);
        assert_eq!(label_of("👍"), Some("Daumen hoch"));
        assert_eq!(
            label_of("🫱🏽‍🫲🏿"),
            Some("Handschlag: mittlere Hautfarbe, dunkle Hautfarbe")
        );
        assert_eq!(label_of("nope"), None);
    }

    /// In English the names, search words and categories come from
    /// emoji-names.en.json, in the same order as the German ones.
    #[test]
    fn english_names_and_search_words() {
        let (de_groups, de_label) = {
            let _german = on_this_thread(Locale::De);
            let d = data();
            (d.groups.clone(), d.glyphs[0].label.clone())
        };
        let _english = on_this_thread(Locale::En);
        let d = data();
        assert_eq!(de_groups[0], "Gesichter und Gefühle");
        assert_eq!(d.groups[0], "Smileys & Emotion");
        assert_eq!(d.groups.len(), de_groups.len());
        assert_eq!(d.glyphs[0].emoji, "😀");
        assert_eq!(de_label, "grinsendes Gesicht");
        assert_eq!(d.glyphs[0].label, "grinning face");
        assert!(d.entries[0].haystack.contains("happy"));
    }

    /// The plan's shared table (GEL-177), also run by the web
    /// (web/src/messages/emojiText.test.ts): text and how many emoji it is
    /// made of, `None` when it holds anything else.
    const ONLY_EMOJI: &[(&str, Option<usize>)] = &[
        ("👍", Some(1)),
        ("👍 🎉\n😂", Some(3)),
        ("  👍\t", Some(1)),
        ("👨\u{200D}👩\u{200D}👧\u{200D}👦", Some(1)),
        ("👍\u{1F3FD}", Some(1)),
        ("\u{1F1E9}\u{1F1EA}\u{1F1EB}\u{1F1F7}", Some(2)),
        ("1\u{FE0F}\u{20E3}", Some(1)),
        (
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
            Some(1),
        ),
        ("\u{2764}\u{FE0F}", Some(1)),
        ("👍 ok", None),
        ("1", None),
        ("", None),
        ("   ", None),
        ("\u{2764}", None),
        ("\u{1F3FD}", None),
        ("\u{1F1E9}", None),
        ("👍\u{200D}", None),
        ("👍\u{1F3FD}\u{1F3FD}", None),
    ];

    #[test]
    fn a_message_of_only_emoji_is_counted() {
        for (text, count) in ONLY_EMOJI {
            assert_eq!(only_emoji(text), *count, "{text:?}");
        }
        assert_eq!(only_emoji(&"👍".repeat(27)), Some(27));
        assert_eq!(only_emoji(&"👍".repeat(28)), Some(28));
    }

    #[test]
    fn sequences_are_one_emoji() {
        let family = "👨\u{200D}👩\u{200D}👧\u{200D}👦";
        assert_eq!(emoji_len(&format!("{family} x")), Some(family.len()));
        assert_eq!(emoji_len("👍🏽"), Some("👍🏽".len()));
        assert_eq!(emoji_len("🇩🇪🇫🇷"), Some("🇩🇪".len()));
        for text in ["\u{1F3FD}", "\u{1F1E9}", "1", "\u{2764}", ""] {
            assert_eq!(emoji_len(text), None, "{text:?}");
        }
    }

    #[test]
    fn names_read_as_short_codes() {
        assert_eq!(short_name("thumbs up"), ":thumbs_up:");
        assert_eq!(short_name("flag: Germany"), ":flag_germany:");
        assert_eq!(
            short_name("Gesicht mit Freudentränen"),
            ":gesicht_mit_freudentränen:"
        );
        assert_eq!(short_name("keycap: 1"), ":keycap_1:");
        assert_eq!(
            short_name("thumbs up: medium skin tone"),
            ":thumbs_up_medium_skin_tone:"
        );
        assert_eq!(short_name(""), "");
        assert_eq!(short_name("!!!"), "");
        let family = "👨\u{200D}👩\u{200D}👧\u{200D}👦";
        {
            let _german = on_this_thread(Locale::De);
            assert_eq!(title_of("👍"), Some(":daumen_hoch:".into()));
            assert_eq!(
                title_of(family),
                Some(":familie_mann_frau_mädchen_und_junge:".into())
            );
            assert_eq!(title_of("x"), None);
        }
        let _english = on_this_thread(Locale::En);
        assert_eq!(title_of("👍"), Some(":thumbs_up:".into()));
    }
}
