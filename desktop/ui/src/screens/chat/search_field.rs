//! The field of the look-up's search: its filters stand in it as marks,
//! "Von Jonas", that a press takes out. What a filter says is picked in the
//! column under the field, in the place of the lists, so that nothing ever
//! covers what is typed.

use chrono::{Days, Local, NaiveDate};
use egui::{Id, Key as Button, Modifiers, Rect, Sense, TextBuffer, Ui, Vec2, pos2, vec2};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::calendar;
use super::lookup;
use super::mentions::{Kind, Member};
use super::search::{Place, SearchState};
use super::search_filters::{self as filters, Filter, Has, Key};
use super::suggest::{self, Suggestion};
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::settings::{controls, prefs};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{self, menu};

const MARK: f32 = 24.0;
const ROW: f32 = 28.0;
/// Less than this and the words start in a row of their own.
const INPUT_MIN: f32 = 88.0;

/// A filter the reader is picking.
pub struct Picking {
    pub key: Key,
    /// What stood in the field: it comes back with the pick.
    pub words: String,
    lit: usize,
    day: Option<NaiveDate>,
}

impl Picking {
    pub fn new(key: Key, words: String) -> Self {
        Self {
            key,
            words,
            lit: 0,
            day: None,
        }
    }
}

pub fn id(channel: Uuid) -> Id {
    Id::unique(("gelabber-lookup-search", channel))
}

/// The field from `at`, `width` wide; its bottom.
pub fn show(
    ui: &mut Ui,
    at: egui::Pos2,
    width: f32,
    channel: Uuid,
    state: &mut SearchState,
    people: &[Member],
) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let id = id(channel);
    let now = ui.input(|i| i.time);
    keys(ui, id, state, people, now);
    let focused = ui.memory(|m| m.has_focus(id));
    let filled = state.in_use() || state.picking.is_some();

    // Where the marks go: after the icon, in as many rows as they need.
    let left = at.x + space::S2 + icons::SM + space::S2;
    let right = at.x + width - if filled { 32.0 } else { space::S2 };
    let mut spots = Vec::new();
    let (mut x, mut row) = (left, 0);
    let pending = state.picking.as_ref().map(|p| p.key.label().to_owned());
    let labels = state.marks.iter().map(Filter::label).chain(pending);
    for label in labels {
        let block = text::line(ui, &label, text::META, c.text, right - left - 16.0);
        let wide = block.width() + 16.0;
        if x > left && x + wide > right {
            (x, row) = (left, row + 1);
        }
        spots.push((label, block, x, row, wide));
        x += wide + space::S1;
    }
    if x > left && right - x < INPUT_MIN {
        (x, row) = (left, row + 1);
    }
    let height = control::MD - ROW + ROW * (row + 1) as f32;
    let field = Rect::from_min_size(at, vec2(width, height));
    let pad = (control::MD - ROW) / 2.0;
    let mid = |row: usize| field.top() + pad + ROW * (row as f32 + 0.5);

    let frame = ui.interact(field, id.with("box"), Sense::CLICK);
    let f = theme.field;
    let border = if focused { f.border_focus } else { f.border };
    let line = widgets::line(ui.ctx(), border);
    let inside = egui::StrokeKind::Inside;
    ui.painter()
        .rect(field, corner(f.radius), f.bg, line, inside);
    if focused {
        widgets::field_focus_ring(ui.painter(), field, f.radius, &theme, false);
    }
    let ink = if focused || filled { c.text } else { c.muted };
    let icon = pos2(field.left() + space::S2, mid(0) - icons::SM / 2.0);
    icons::paint(ui.painter(), Icon::Search, icon, icons::SM, ink);

    let mut dropped = None;
    for (n, (label, block, x, row, wide)) in spots.iter().enumerate() {
        let rect = Rect::from_min_size(pos2(*x, mid(*row) - MARK / 2.0), vec2(*wide, MARK));
        let set = n < state.marks.len();
        let response = ui.interact(
            rect,
            id.with(("mark", n)),
            if set { Sense::click() } else { Sense::hover() },
        );
        if set {
            let spoken = texts::search_filter_remove(label);
            widgets::announce(&response, egui::Role::Button, &spoken);
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        } else {
            widgets::announce(&response, egui::Role::Label, label);
        }
        let fill = if set && response.hovered() {
            c.hover
        } else {
            c.selected
        };
        let round = theme.radius.xs;
        ui.painter().rect_filled(rect, corner(round), fill);
        if response.has_focus() && widgets::keyboard_focus(ui.ctx()) {
            widgets::focus_ring_edge(ui.painter(), rect, round, &theme);
        }
        let color = if set { c.text } else { c.muted };
        block.paint_tinted(
            ui.painter(),
            pos2(rect.left() + 8.0, rect.center().y - block.height() / 2.0),
            Some(color),
        );
        if response.clicked() {
            dropped = Some(n);
        }
    }

    let input = Rect::from_min_max(
        pos2(x, mid(row) - ROW / 2.0),
        pos2(right, mid(row) + ROW / 2.0),
    );
    let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, _wrap: f32| {
        let mut job = text::job(buf.as_str(), text::UI.weight(400.0), c.text, None);
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let edit = ui
        .scope_builder(egui::UiBuilder::new().max_rect(input), |ui| {
            egui::TextEdit::singleline(&mut state.text)
                .id(id)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 5)))
                .desired_width(input.width())
                .min_size(input.size())
                .char_limit(200)
                .layouter(&mut layouter)
                .show(ui)
        })
        .inner;
    let edit = edit.response.response.clone();
    let named = edit.clone();
    named.accessible_name(texts::pane_search_placeholder());
    if state.text.is_empty() && !filled {
        let hint = texts::pane_search_placeholder();
        let hint = Block::single(ui, hint, text::UI.weight(400.0), c.subtle);
        hint.paint(ui.painter(), pos2(x, mid(row) - hint.height() / 2.0));
    }
    if frame.hovered() || edit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    if frame.clicked() {
        state.focus = true;
    }
    if filled {
        let spot = Rect::from_center_size(pos2(field.right() - 18.0, mid(0)), Vec2::splat(28.0));
        let clear = widgets::IconButton::new(Icon::Close, texts::search_clear())
            .icon_size(14.0)
            .plain()
            .id(id.with("clear"))
            .at(spot);
        if ui.add(clear).clicked() {
            state.clear();
            state.focus = true;
            return field.bottom();
        }
    }
    if edit.changed() {
        state.typed(people, now);
    }
    if let Some(n) = dropped {
        state.unmark(n, now);
        state.focus = true;
    }
    field.bottom()
}

/// Puts the keyboard in the field, behind what it holds: a filter picked
/// or given up brought other words into it.
pub fn enter(ctx: &egui::Context, channel: Uuid, state: &SearchState) {
    let id = id(channel);
    let end = egui::text::CCursor::new(state.text.chars().count());
    let mut edit = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let caret = egui::text::CCursorRange::one(end);
    edit.cursor.set_char_range(Some(caret));
    edit.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// The field's keys before it sees them: Backspace at its start takes the
/// last mark out; while a filter is picked ↑ and ↓ light a row, Enter picks
/// it and Esc gives the filter up.
fn keys(ui: &Ui, id: Id, state: &mut SearchState, people: &[Member], now: f64) {
    let had = ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id));
    if !had {
        return;
    }
    let take = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    if state.text.is_empty() && take(Button::Backspace) {
        if state.picking.is_some() {
            state.drop_picking();
        } else if let Some(last) = state.marks.len().checked_sub(1) {
            state.unmark(last, now);
        }
    }
    if state.picking.is_none() {
        return;
    }
    if take(Button::Escape) {
        state.drop_picking();
        state.focus = true;
        return;
    }
    let offers = offers(state, people);
    let (down, up) = (take(Button::ArrowDown), take(Button::ArrowUp));
    let Some(picking) = &mut state.picking else {
        return;
    };
    let last = offers.len().saturating_sub(1);
    if down {
        picking.lit = if picking.lit >= last {
            0
        } else {
            picking.lit + 1
        };
    } else if up {
        picking.lit = picking.lit.checked_sub(1).unwrap_or(last);
    }
    picking.lit = picking.lit.min(last);
    let lit = picking.lit;
    if ui.input_mut(|i| super::consume_plain(i, Button::Enter)) {
        let typed = filters::value_of(picking.key, &state.text, people);
        let filter = offers.into_iter().nth(lit).map(|(_, _, filter)| filter);
        if let Some(filter) = filter.or(typed) {
            state.pick(filter, now);
        }
        state.focus = true;
    }
}

/// What the filter being picked can say, of what is typed for it; a day is
/// picked in the calendar.
fn offers(state: &SearchState, people: &[Member]) -> Vec<(Suggestion, String, Filter)> {
    let Some(picking) = &state.picking else {
        return Vec::new();
    };
    let typed = state.text.trim().trim_matches('"');
    match picking.key {
        Key::From | Key::Mentions => filters::people_for(typed, people)
            .into_iter()
            .map(|person| {
                let look = match &person.kind {
                    Kind::Person(face) => Suggestion::person(person.id, &person.name, face),
                    _ => Suggestion::default(),
                };
                let filter = if picking.key == Key::From {
                    Filter::From(person.clone())
                } else {
                    Filter::Mentions(person.clone())
                };
                (look, person.name.clone(), filter)
            })
            .collect(),
        Key::Has => Has::ALL
            .into_iter()
            .filter(|has| {
                let typed = typed.to_lowercase();
                has.word().starts_with(&typed) || has.label().to_lowercase().starts_with(&typed)
            })
            .map(|has| {
                let look = Suggestion::noted(has.label(), String::new());
                (look, has.label().to_owned(), Filter::Has(has))
            })
            .collect(),
        Key::Before | Key::During | Key::After => Vec::new(),
    }
}

/// What the filter can say, at the cursor.
pub fn pick(
    ui: &mut Ui,
    images: &Images,
    channel: Uuid,
    state: &mut SearchState,
    people: &[Member],
) {
    let now = ui.input(|i| i.time);
    let id = id(channel);
    let Some(picking) = &mut state.picking else {
        return;
    };
    let mut picked = None;
    if picking.key.is_date() {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(space::S3 as i8, 0))
            .show(ui, |ui| picked = day(ui, id, picking));
    } else {
        let lit = picking.lit;
        let offers = offers(state, people);
        if offers.is_empty() {
            lookup::note(ui, texts::search_no_people());
        }
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        let mut over = None;
        for (n, (look, name, filter)) in offers.into_iter().enumerate() {
            let size = vec2(ui.available_width(), suggest::ROW);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let rect = rect.shrink2(vec2(space::S1, 0.0));
            let response = ui.interact(rect, id.with(("offer", n)), Sense::CLICK);
            let on = n == lit;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, on, &name)
            });
            if on {
                ui.scroll_to_rect(rect, None);
            }
            if moved && response.hovered() {
                over = Some(n);
            }
            suggest::paint_row(ui, images, rect, &look, on);
            if response.clicked() {
                picked = Some(filter);
            }
        }
        if let (Some(over), Some(picking)) = (over, &mut state.picking) {
            picking.lit = over;
        }
    }
    if let Some(filter) = picked {
        state.pick(filter, now);
        state.focus = true;
    }
}

/// Before, on or after a day.
fn day(ui: &mut Ui, id: Id, picking: &mut Picking) -> Option<Filter> {
    ui.spacing_mut().item_spacing = vec2(space::S1, space::S2);
    let labels = Key::DATES.map(Key::label);
    let selected = Key::DATES.iter().position(|k| *k == picking.key);
    let selected = selected.unwrap_or(0);
    if let Some(chosen) = controls::chips(ui, id.with("day-kind"), &labels, selected, 28.0) {
        picking.key = Key::DATES[chosen];
    }
    let today = Local::now().date_naive();
    let mut day = picking.day.unwrap_or(today);
    let pressed = calendar::show(ui, &mut day, NaiveDate::MIN..=NaiveDate::MAX);
    picking.day = Some(day);
    let key = picking.key;
    let mut picked = pressed.then_some(Filter::Date(key, day));
    ui.horizontal(|ui| {
        let small = |label| widgets::Button::new(label).ghost().small();
        if ui.add(small(texts::day_today())).clicked() {
            picked = Some(Filter::Date(key, today));
        }
        if ui.add(small(texts::day_yesterday())).clicked() {
            picked = Some(Filter::Date(key, today - Days::new(1)));
        }
    });
    picked
}

/// The one line under the tabs: where is searched, "Filter" and the order.
/// Whether the search covers all of `place`.
pub fn choices(ui: &mut Ui, rect: Rect, place: &Place, state: &mut SearchState) -> bool {
    let remembered = !prefs::get(ui.ctx()).search_conversation_only;
    let mut wide = place.all.is_some() && state.asked_wide.unwrap_or(remembered);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing.x = space::S1;
    let ui = &mut child;
    let id = id(place.channel);
    if let Some(scopes) = place.scopes() {
        let (id, name) = (id.with("scope"), texts::search_scope());
        if let Some(chosen) = menu::choice(ui, id, name, &scopes, usize::from(!wide)) {
            wide = chosen == 0;
            state.asked_wide = None;
            prefs::update(ui.ctx(), |p| p.search_conversation_only = !wide);
        }
    }
    let filter = menu::small_trigger(ui, id.with("filter"), texts::search_filter(), None);
    let asked = menu::menu(ui, &filter, |ui| {
        let kinds = [Key::From, Key::Mentions, Key::Has, Key::During];
        let mut asked = None;
        for key in kinds {
            let label = if key.is_date() {
                texts::search_filter_date()
            } else {
                key.label()
            };
            if menu::entry(ui, None, label).clicked() {
                asked = Some(key);
            }
        }
        asked
    });
    if let Some(key) = asked {
        // The other end of a range, once it has one.
        let has = |of: Key| {
            let marks = &mut state.marks.iter();
            marks.any(|mark| matches!(mark, Filter::Date(key, _) if *key == of))
        };
        let key = match key {
            Key::During if has(Key::After) => Key::Before,
            Key::During if has(Key::Before) => Key::After,
            key => key,
        };
        state.ask_for(key);
        state.focus = true;
    }
    let orders = [texts::search_newest(), texts::search_oldest()];
    let (order, name) = (id.with("order"), texts::search_order());
    let current = usize::from(state.oldest_first);
    let gone = ui.available_width() - menu::small_width(ui, orders[current]);
    ui.add_space(gone.max(0.0));
    if let Some(chosen) = menu::choice(ui, order, name, &orders, current) {
        state.oldest_first = chosen == 1;
    }
    wide
}
