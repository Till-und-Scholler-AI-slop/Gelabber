//! The emoji picker (components/EmojiPicker.tsx in a wide `Modal`):
//! search, category, "Häufig verwendet" (emoji_usage.rs), the 8-column
//! grid of 80 at a time, "Weitere Emojis anzeigen". Arrow keys move over
//! both parts (components/emojiGrid.ts), Enter picks, Shift keeps it open.
//! The data is web/src/messages/emoji-data.json; in English the names,
//! search words and categories come from emoji-names.en.json
//! (components/emojiNames.ts), German where it has no entry.
//! The same data finds the emoji in a message's text (GEL-177): a message
//! of only emoji is drawn large, and each emoji names itself on hover
//! (messages/emojiText.ts, messages/emojiTitles.ts).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, TextBuffer, Ui, Vec2, pos2, vec2};
use gelabber_i18n::{Locale, emoji as texts};
use serde_json::Value;
use uuid::Uuid;

use super::emoji_usage;

use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Modal, ModalWidth};

struct Entry {
    emoji: String,
    /// Emoji, label and keywords, lower-cased, for the search.
    haystack: String,
    label: String,
    group: usize,
}

struct Data {
    version: String,
    cldr: String,
    groups: Vec<String>,
    entries: Vec<Entry>,
    /// Emoji → position in `entries`.
    index: HashMap<String, usize>,
    /// The longest emoji, in chars: a lookup tries no longer prefix.
    longest: usize,
    /// The chars an emoji starts with: other text is passed at once.
    starts: HashSet<char>,
}

/// The picker's data in the interface's language. The entries and groups
/// are in the same order in both, so a chosen group and the drawable
/// check carry over a language switch.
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

/// `names`: emoji-names.en.json (`{groups: {de: en}, emoji: {e: [label,
/// keywords]}}`), or null for German.
fn load(names: &Value) -> Data {
    let raw = data_json();
    let mut groups: Vec<String> = Vec::new();
    let mut entries = Vec::new();
    for e in raw["emoji"].as_array().into_iter().flatten() {
        let emoji = e["emoji"].as_str().unwrap_or_default().to_owned();
        let english = &names["emoji"][emoji.as_str()];
        let (label, keywords) = match english.as_array() {
            Some(pair) => (&pair[0], &pair[1]),
            None => (&e["label"], &e["keywords"]),
        };
        let label = label.as_str().unwrap_or_default().to_owned();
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
        let haystack = format!("{emoji} {label} {}", keywords.join(" ")).to_lowercase();
        entries.push(Entry {
            emoji,
            haystack,
            label,
            group,
        });
    }
    let index = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.emoji.clone(), i))
        .collect();
    let longest = entries
        .iter()
        .map(|e| e.emoji.chars().count())
        .max()
        .unwrap_or(0);
    let starts = entries
        .iter()
        .filter_map(|e| e.emoji.chars().next())
        .collect();
    Data {
        index,
        longest,
        starts,
        version: raw["version"].as_str().unwrap_or_default().to_owned(),
        cldr: raw["cldr"].as_str().unwrap_or_default().to_owned(),
        groups,
        entries,
    }
}

/// The emoji's name in the interface's language, if the data knows it.
pub(super) fn label_of(emoji: &str) -> Option<&'static str> {
    let d = data();
    d.index.get(emoji).map(|&i| d.entries[i].label.as_str())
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
    query: String,
    group: Option<usize>,
    limit: usize,
    group_open: bool,
    mounted: bool,
    /// Which entries the fonts here can draw, checked once.
    drawable: Vec<bool>,
    /// The frequently used emoji, taken once when the picker opens: with
    /// Shift it stays open, and a section that reordered under the pointer
    /// would send the next click to another emoji.
    frequent: Option<Vec<String>>,
    /// The focused cell, counted across both sections; `None`: the search
    /// field.
    active: Option<usize>,
}

/// Where an arrow key moves the focused cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    To(usize),
    /// Up out of the first row: back to the search field.
    Search,
    Stay,
}

/// `gridStep` (components/emojiGrid.ts): cells are numbered across
/// `sections` (cells per section, in order); each section starts a new row
/// and fills rows of `cols`, its last row may be short. Up or down goes to
/// the same column of the next row, or to its last cell when that row is
/// shorter.
fn grid_step(key: egui::Key, index: usize, sections: &[usize], cols: usize) -> Step {
    let total: usize = sections.iter().sum();
    if index >= total || cols == 0 {
        return Step::Stay;
    }
    match key {
        egui::Key::ArrowLeft if index > 0 => Step::To(index - 1),
        egui::Key::ArrowRight if index + 1 < total => Step::To(index + 1),
        egui::Key::ArrowUp | egui::Key::ArrowDown => {
            // Every row as its first cell and its length; an empty section
            // has none.
            let mut rows = Vec::new();
            let mut start = 0;
            for &size in sections {
                for offset in (0..size).step_by(cols) {
                    rows.push((start + offset, cols.min(size - offset)));
                }
                start += size;
            }
            let Some(row) = rows
                .iter()
                .position(|&(first, len)| (first..first + len).contains(&index))
            else {
                return Step::Stay;
            };
            let column = index - rows[row].0;
            let target = if key == egui::Key::ArrowUp {
                row.checked_sub(1)
            } else {
                Some(row + 1)
            };
            match target.and_then(|t| rows.get(t)) {
                Some(&(first, len)) => Step::To(first + column.min(len - 1)),
                None if key == egui::Key::ArrowUp => Step::Search,
                None => Step::Stay,
            }
        }
        _ => Step::Stay,
    }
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

/// Tailwind `text-sm font-medium`: 14px / 20px.
const LABEL: TextStyle = TextStyle::new(14.0, 500.0, 20.0 / 14.0);
const INPUT: TextStyle = TextStyle::new(14.0, 400.0, 1.5);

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

/// Shows the picker for the account `me` (whose frequently used emoji it
/// shows); the caller counts the use, the picker does not.
pub fn show(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    title: &str,
    me: Uuid,
    state: &mut PickerState,
) -> Option<PickerEvent> {
    let theme = Theme::of(ctx);
    let c = theme.c;
    if state.limit == 0 {
        state.limit = 80;
    }
    let ranked = state
        .frequent
        .get_or_insert_with(|| emoji_usage::ranked(ctx, me, None, emoji_usage::FREQUENT_MAX))
        .clone();
    let mut picked: Option<(String, bool)> = None;
    let output = Modal::new(("emoji", id), title)
        .width(ModalWidth::Wide)
        .show(
            ctx,
            |ui| {
                let d = data();
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 12.0;
                crate::text::label(ui, texts::picker_search(), LABEL, c.text);
                let input_id = egui::Id::unique(("gelabber-emoji-search", id));
                // The keys are read before the search field is shown, so it
                // does not also take them; they act once the cells are known.
                let focused = ui.memory(|m| m.focused());
                if focused.is_some() && state.active.is_some() {
                    // Another control took the keyboard (Tab, a click).
                    state.active = None;
                }
                let (mut search_down, mut search_enter) = (false, None);
                let (mut grid_keys, mut grid_enter) = (Vec::new(), None);
                if focused == Some(input_id) {
                    ui.input_mut(|i| {
                        search_down = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
                        search_enter = consume_enter(i);
                    });
                } else if state.active.is_some() && focused.is_none() && !state.group_open {
                    // Not while the category list is open: its keys are its own.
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
                    // The arrows are the picker's: egui would also move the
                    // keyboard to the next widget that way at the frame's end.
                    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                }
                let (r, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
                let search_focused = ui.memory(|m| m.has_focus(input_id));
                crate::widgets::field_box(ui.painter(), r, &theme, search_focused, false);
                let color = c.text;
                let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, _w: f32| {
                    let mut job = crate::text::job(buf.as_str(), INPUT, color, None);
                    job.keep_trailing_whitespace = true;
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let before = state.query.clone();
                ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(1.0)), |ui| {
                    egui::TextEdit::singleline(&mut state.query)
                        .id(input_id)
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(8)))
                        .desired_width(r.width() - 2.0)
                        .layouter(&mut layouter)
                        .show(ui)
                        .response
                        .response
                        // The label above names the field (`<label for>`).
                        .accessible_name(texts::picker_search())
                });
                if !state.mounted {
                    state.mounted = true;
                    ui.memory_mut(|m| m.request_focus(input_id));
                }
                if state.query != before {
                    state.limit = 80;
                    state.active = None;
                }
                crate::text::label(ui, texts::picker_group(), LABEL, c.text);
                let (sel, _) = ui.allocate_exact_size(vec2(width, 37.0), Sense::hover());
                let resp = ui.interact(
                    sel,
                    egui::Id::unique(("gelabber-emoji-group", id)),
                    Sense::click(),
                );
                let sel_focused = resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx());
                crate::widgets::field_box(ui.painter(), sel, &theme, sel_focused, false);
                let current = state
                    .group
                    .map_or(texts::picker_all_groups(), |g| d.groups[g].as_str());
                Block::single(ui, current, INPUT, c.text)
                    .paint(ui.painter(), pos2(sel.left() + 13.0, sel.top() + 8.0));
                crate::icons::paint(
                    ui.painter(),
                    crate::icons::Icon::Chevron,
                    pos2(sel.right() - 18.0, sel.center().y - 6.0),
                    12.0,
                    c.text,
                );
                if resp.clicked() {
                    state.group_open = !state.group_open;
                }
                if state.group_open {
                    let mut choose = None;
                    let options: Vec<Option<usize>> = std::iter::once(None)
                        .chain((0..d.groups.len()).map(Some))
                        .collect();
                    if let Some(()) = crate::widgets::Popover::new(("emoji-group", id), sel)
                        .min_width(width)
                        .select_list()
                        .show(ctx, |ui| {
                            for option in &options {
                                let label = option
                                    .map_or(texts::picker_all_groups(), |g| d.groups[g].as_str());
                                if crate::widgets::menu_item(ui, None, label, false).clicked() {
                                    choose = Some(*option);
                                }
                            }
                        })
                    {
                    } else {
                        state.group_open = false;
                    }
                    if let Some(g) = choose {
                        state.group = g;
                        state.limit = 80;
                        state.group_open = false;
                        state.active = None;
                    }
                }
                if state.drawable.len() != d.entries.len() {
                    state.drawable = d.entries.iter().map(|e| drawable(ui, &e.emoji)).collect();
                }
                let terms: Vec<String> = state
                    .query
                    .trim()
                    .to_lowercase()
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect();
                let matches: Vec<&Entry> = d
                    .entries
                    .iter()
                    .zip(&state.drawable)
                    .filter(|(_, ok)| **ok)
                    .map(|(e, _)| e)
                    .filter(|e| state.group.is_none_or(|g| e.group == g))
                    .filter(|e| terms.iter().all(|t| e.haystack.contains(t.as_str())))
                    .collect();
                crate::text::label(
                    ui,
                    &texts::picker_found(matches.len() as u64),
                    TextStyle::new(12.0, 400.0, 16.0 / 12.0),
                    c.muted,
                );
                let cols = 8usize;
                let cell = vec2((width - 7.0 * 4.0) / cols as f32, 44.0);
                let shown = &matches[..matches.len().min(state.limit)];
                // Only emoji the data knows and this device draws: a history
                // from older data or another emoji font leaves no empty box.
                // A search or a category asks for something else.
                let frequent: Vec<&Entry> =
                    if state.query.trim().is_empty() && state.group.is_none() {
                        ranked
                            .iter()
                            .filter_map(|e| d.index.get(e))
                            .filter(|&&i| state.drawable.get(i).copied().unwrap_or(false))
                            .map(|&i| &d.entries[i])
                            .collect()
                    } else {
                        Vec::new()
                    };
                let cells: Vec<&Entry> = frequent.iter().chain(shown).copied().collect();
                // The keys read above, now that the cells are known.
                state.active = state.active.filter(|&i| i < cells.len());
                let mut scroll_to = None;
                if search_down && !cells.is_empty() {
                    state.active = Some(0);
                    scroll_to = Some(0);
                    ui.memory_mut(|m| m.surrender_focus(input_id));
                }
                if let (Some(shift), Some(first)) = (search_enter, cells.first()) {
                    picked = Some((first.emoji.clone(), shift));
                }
                for key in grid_keys {
                    let Some(at) = state.active else { break };
                    match grid_step(key, at, &[frequent.len(), shown.len()], cols) {
                        Step::To(n) => {
                            state.active = Some(n);
                            scroll_to = Some(n);
                        }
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
                let rows_h = |n: usize| {
                    let rows = n.div_ceil(cols);
                    rows as f32 * 44.0 + rows.saturating_sub(1) as f32 * 4.0
                };
                let max_h = (ctx.content_rect().height() * 0.4).floor();
                let cell_id = egui::Id::unique(("gelabber-emoji", id));
                let active = state.active;
                let mut clicked_cell = None;
                egui::ScrollArea::vertical()
                    .id_salt(("gelabber-emoji-grid", id))
                    .max_height(max_h)
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let mut section = |ui: &mut Ui, part: &[&Entry], first: usize| {
                            let (grid, _) = ui.allocate_exact_size(
                                vec2(width, rows_h(part.len())),
                                Sense::hover(),
                            );
                            for (i, e) in part.iter().enumerate() {
                                let n = first + i;
                                let col = (i % cols) as f32;
                                let row = (i / cols) as f32;
                                let r = Rect::from_min_size(
                                    pos2(
                                        grid.left() + col * (cell.x + 4.0),
                                        grid.top() + row * 48.0,
                                    ),
                                    cell,
                                );
                                if scroll_to == Some(n) {
                                    ui.scroll_to_rect(r, None);
                                }
                                if !ui.is_rect_visible(r) {
                                    continue;
                                }
                                // An emoji can be in both sections.
                                let resp = ui.interact(r, cell_id.with(n), Sense::click());
                                resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, &e.label)
                                });
                                if resp.hovered() {
                                    let fill = if theme.is_dark() { c.surface } else { c.panel };
                                    ui.painter().rect_filled(r, corner(4.0), fill);
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let glyph = Block::single(
                                    ui,
                                    &e.emoji,
                                    TextStyle::new(24.0, 400.0, 32.0 / 24.0),
                                    c.text,
                                );
                                glyph.paint(ui.painter(), r.center() - glyph.size() / 2.0);
                                if active == Some(n) {
                                    crate::widgets::focus_ring_edge(ui.painter(), r, 4.0, &theme);
                                }
                                let resp = resp.on_hover_text(&e.label);
                                if resp.clicked() {
                                    picked = Some((e.emoji.clone(), clicked_with_shift(ui)));
                                    clicked_cell = Some(n);
                                }
                            }
                        };
                        if !frequent.is_empty() {
                            let heading = crate::text::label(
                                ui,
                                texts::picker_frequent(),
                                TextStyle::new(12.0, 500.0, 16.0 / 12.0),
                                c.muted,
                            );
                            crate::widgets::announce(
                                &heading,
                                egui::Role::Heading,
                                texts::picker_frequent(),
                            );
                            ui.add_space(8.0);
                            section(ui, &frequent, 0);
                            ui.add_space(8.0);
                        }
                        section(ui, shown, frequent.len());
                    });
                if clicked_cell.is_some() {
                    // The click took the keyboard from the search field: the
                    // arrows go on from the clicked cell (Shift kept it open).
                    state.active = clicked_cell;
                }
                if matches.len() > state.limit {
                    let label = Block::single(
                        ui,
                        texts::picker_more(),
                        TextStyle::new(14.0, 400.0, 20.0 / 14.0),
                        c.text,
                    );
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
                    ui.painter().rect(
                        r,
                        corner(4.0),
                        Color32::TRANSPARENT,
                        Stroke::new(1.0, c.text),
                        StrokeKind::Inside,
                    );
                    label.paint(
                        ui.painter(),
                        pos2(r.center().x - label.width() / 2.0, r.top() + 9.0),
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        state.limit += 80;
                    }
                }
                let note = texts::picker_licence(&d.version, &d.cldr);
                let block =
                    Block::single(ui, &note, TextStyle::new(12.0, 400.0, 16.0 / 12.0), c.muted);
                let (r, resp) = ui
                    .allocate_exact_size(Vec2::new(block.width(), block.height()), Sense::click());
                block.paint(ui.painter(), r.min);
                crate::widgets::link::underline(
                    ui.painter(),
                    TextStyle::new(12.0, 400.0, 16.0 / 12.0),
                    r.top(),
                    r.left(),
                    r.right(),
                    c.muted,
                );
                if resp.clicked() {
                    crate::platform::open_link(ui.ctx(), "https://www.unicode.org/license.txt");
                }
            },
            None,
        );
    if let Some((emoji, keep_open)) = picked {
        return Some(PickerEvent::Picked { emoji, keep_open });
    }
    if output.close_requested && !state.group_open {
        return Some(PickerEvent::Closed);
    }
    None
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
    use egui_kittest::kittest::Queryable;
    use gelabber_i18n::{Locale, on_this_thread};
    use uuid::Uuid;

    use super::*;

    type Picker = (PickerState, Vec<PickerEvent>);

    /// The picker as the composer opens it, every emoji drawable (CI has
    /// no colour emoji font, and the real check would hide most cells).
    fn picker(frequent: &[&str], query: &str) -> Harness<'static, Picker> {
        let state = PickerState {
            query: query.to_owned(),
            drawable: vec![true; data().entries.len()],
            frequent: Some(frequent.iter().map(|e| (*e).to_owned()).collect()),
            ..PickerState::default()
        };
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            // Every emoji counts as drawable here, also those this
            // machine's emoji font lacks.
            .allow_missing_glyphs()
            .build_ui_state(
                |ui, (state, events): &mut Picker| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                    let ctx = ui.ctx().clone();
                    if let Some(event) =
                        show(&ctx, "test", "Emoji einfügen", Uuid::from_u128(1), state)
                    {
                        events.push(event);
                    }
                },
                (state, Vec::new()),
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

    #[test]
    fn grid_steps_by_rows_across_both_sections() {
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
        ];
        for (sections, key, index, step) in table {
            assert_eq!(
                grid_step(key, index, sections, 8),
                step,
                "{sections:?} {key:?} {index}"
            );
        }
    }

    #[test]
    fn a_new_user_has_no_section() {
        let _german = on_this_thread(Locale::De);
        let harness = picker(&[], "");
        assert!(harness.query_by_label("Häufig verwendet").is_none());
        assert!(
            harness
                .query_by_role_and_label(egui::accesskit::Role::Button, "grinsendes Gesicht")
                .is_some()
        );
    }

    #[test]
    fn the_section_comes_first_in_the_order_given() {
        let _german = on_this_thread(Locale::De);
        let mut harness = picker(&["🎉", "👍"], "");
        assert!(harness.query_by_label("Häufig verwendet").is_some());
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
        assert!(harness.query_by_label("Häufig verwendet").is_none());
        harness.state_mut().0.drawable[thumbs] = true;
        harness.run();
        assert!(harness.query_by_label("Häufig verwendet").is_some());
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
        assert!(harness.query_by_label("Häufig verwendet").is_none());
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
            [picked("😃", false), picked("🙃", false)]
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

    #[test]
    fn emoji_have_their_names() {
        let _german = on_this_thread(Locale::De);
        assert_eq!(label_of("👍"), Some("Daumen hoch"));
        assert_eq!(label_of("nope"), None);
    }

    /// In English the names, search words and categories come from
    /// emoji-names.en.json, in the same order as the German ones.
    #[test]
    fn english_names_and_search_words() {
        let (de_groups, de_label) = {
            let _german = on_this_thread(Locale::De);
            let d = data();
            (d.groups.clone(), d.entries[0].label.clone())
        };
        let _english = on_this_thread(Locale::En);
        let d = data();
        assert_eq!(de_groups[0], "Gesichter und Gefühle");
        assert_eq!(d.groups[0], "Smileys & Emotion");
        assert_eq!(d.groups.len(), de_groups.len());
        assert_eq!(d.entries[0].emoji, "😀");
        assert_eq!(de_label, "grinsendes Gesicht");
        assert_eq!(d.entries[0].label, "grinning face");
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
