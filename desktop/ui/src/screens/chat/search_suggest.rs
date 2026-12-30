//! What the search field suggests under it (GEL-141;
//! components/SearchField.tsx): the filters, and for one being typed its
//! people, its kinds of content or a day.

use chrono::{Days, Local, NaiveDate};
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{Context, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_i18n::chat as texts;

use super::calendar;
use super::mentions::{Kind, Member};
use super::search_filters::{self as filters, Asked, Has, Key};
use super::suggest::{self, Suggestion};
use crate::images::Images;
use crate::screens::settings::controls;
use crate::theme::{Theme, space};
use crate::widgets::{Button, Popover};

const WIDTH: f32 = 280.0;
const DAY_WIDTH: f32 = 300.0;

#[derive(Default)]
pub struct Suggest {
    /// The row an arrow key or the pointer lit.
    active: Option<usize>,
    /// The text Esc closed the list for.
    dismissed: Option<String>,
    /// Where the list is: a press there takes the focus off the field, yet
    /// leaves it open.
    open: Option<Rect>,
    /// The day picked in the calendar, before "Übernehmen".
    day: Option<NaiveDate>,
}

struct Row {
    look: Suggestion,
    name: String,
    /// The field's text once it is picked.
    then: String,
}

enum Shown {
    /// `first`: the first row answers Enter, as a value is wanted. A word
    /// only may become a filter.
    Rows {
        rows: Vec<Row>,
        first: bool,
    },
    Day(Key),
    NoPeople,
}

/// Sets the field's text, with the caret at its end and the keyboard in it.
pub fn write(ctx: &Context, field: Id, text: &mut String, to: String) {
    let mut state = TextEditState::load(ctx, field).unwrap_or_default();
    let end = CCursor::new(to.chars().count());
    state.cursor.set_char_range(Some(CCursorRange::one(end)));
    state.store(ctx, field);
    ctx.memory_mut(|m| m.request_focus(field));
    *text = to;
}

fn caret(ctx: &Context, field: Id, text: &str) -> usize {
    TextEditState::load(ctx, field)
        .and_then(|state| state.cursor.char_range())
        .map_or_else(|| text.chars().count(), |range| range.primary.index.0)
}

fn shown(text: &str, caret: usize, people: &[Member]) -> Option<Shown> {
    let starts = |typed: &str, word: &str, label: &str| {
        word.starts_with(typed) || label.to_lowercase().starts_with(typed)
    };
    let row = |look, name: &str, key, value: &str| Row {
        look,
        name: name.to_owned(),
        then: filters::pick_at(text, caret, key, value),
    };
    let (rows, first): (Vec<Row>, bool) = match filters::asked_at(text, caret, people)? {
        Asked::Key(word) => {
            let keys = Key::ALL.into_iter();
            let keys = keys.filter(|key| starts(&word, key.word(), key.label()));
            let rows = keys.map(|key| {
                let look = Suggestion::noted(key.label(), format!("{}:", key.word()));
                row(look, key.label(), key, "")
            });
            (rows.collect(), false)
        }
        Asked::Value { key, value, done } => {
            let rows: Vec<Row> = match key {
                Key::From | Key::Mentions => filters::people_for(&value, people)
                    .into_iter()
                    .map(|person| {
                        let value = filters::person_value(person, people);
                        row(look_of(person), &person.name, key, &value)
                    })
                    .collect(),
                Key::Has => Has::ALL
                    .into_iter()
                    .filter(|has| starts(&value.to_lowercase(), has.word(), has.label()))
                    .map(|has| {
                        let look = Suggestion::noted(has.label(), has.word().to_owned());
                        row(look, has.label(), key, has.word())
                    })
                    .collect(),
                Key::Before | Key::During | Key::After => {
                    return (!done).then_some(Shown::Day(key));
                }
            };
            if done && rows.len() <= 1 {
                return None;
            }
            if rows.is_empty() && key != Key::Has {
                return Some(Shown::NoPeople);
            }
            (rows, true)
        }
    };
    (!rows.is_empty()).then_some(Shown::Rows { rows, first })
}

fn look_of(person: &Member) -> Suggestion {
    let Kind::Person(face) = &person.kind else {
        return Suggestion::default();
    };
    Suggestion::person(person.id, &person.name, face)
}

impl Suggest {
    fn shown(&self, ctx: &Context, field: Id, text: &str, people: &[Member]) -> Option<Shown> {
        let held = self.open.is_some_and(|rect| {
            ctx.input(|i| i.pointer.interact_pos())
                .is_some_and(|at| rect.contains(at))
        });
        if self.dismissed.as_deref() == Some(text) {
            return None;
        }
        let focused = ctx.memory(|m| m.has_focus(field) || m.had_focus_last_frame(field));
        let shown = shown(text, caret(ctx, field, text), people)?;
        // The calendar takes the keyboard itself.
        let stays = self.open.is_some() && matches!(shown, Shown::Day(_));
        (focused || held || stays).then_some(shown)
    }

    fn lit(&self, rows: &[Row], first: bool) -> Option<usize> {
        self.active
            .or(first.then_some(0))
            .map(|lit| lit.min(rows.len() - 1))
    }

    /// Takes the list's keys before the field sees them: ↑ ↓, Enter and Tab
    /// for the lit row, and Esc. Whether the text changed.
    pub fn keys(&mut self, ui: &Ui, field: Id, text: &mut String, people: &[Member]) -> bool {
        let ctx = ui.ctx();
        if !ctx.memory(|m| m.has_focus(field) || m.had_focus_last_frame(field)) {
            return false;
        }
        let Some(shown) = self.shown(ctx, field, text, people) else {
            return false;
        };
        let wanted = !matches!(shown, Shown::Rows { first: false, .. });
        let plain = egui::Modifiers::NONE;
        if wanted && ui.input_mut(|i| i.consume_key(plain, egui::Key::Escape)) {
            self.dismissed = Some(text.clone());
            ctx.memory_mut(|m| m.request_focus(field));
            return false;
        }
        let Shown::Rows { rows, first } = shown else {
            return false;
        };
        let lit = self.lit(&rows, first);
        let (down, up) = ui.input_mut(|i| {
            (
                i.consume_key(plain, egui::Key::ArrowDown),
                i.consume_key(plain, egui::Key::ArrowUp),
            )
        });
        if down {
            self.active = Some(lit.map_or(0, |lit| (lit + 1) % rows.len()));
        } else if up {
            self.active =
                Some(lit.map_or(rows.len() - 1, |lit| (lit + rows.len() - 1) % rows.len()));
        }
        let Some(lit) = lit else {
            return false;
        };
        let tab = ui.input_mut(|i| i.consume_key(plain, egui::Key::Tab));
        if tab {
            // egui read the Tab before the pass.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        if !tab && !ui.input_mut(|i| super::consume_plain(i, egui::Key::Enter)) {
            return false;
        }
        self.pick(ctx, field, text, rows[lit].then.clone());
        true
    }

    fn pick(&mut self, ctx: &Context, field: Id, text: &mut String, then: String) {
        self.active = None;
        self.day = None;
        write(ctx, field, text, then);
    }

    /// The text was typed on: the list is for something else.
    pub fn typed(&mut self) {
        self.active = None;
    }

    /// Draws the list under `anchor`, the field's frame. Whether a pick
    /// changed the text.
    pub fn show(
        &mut self,
        ui: &Ui,
        images: &Images,
        field: Id,
        anchor: Rect,
        text: &mut String,
        people: &[Member],
    ) -> bool {
        let ctx = ui.ctx();
        // Left and come back to, it opens again.
        if !ctx.memory(|m| m.has_focus(field)) && self.open.is_none() {
            self.dismissed = None;
        }
        let shown = self.shown(ctx, field, text, people);
        let was_open = self.open.take().is_some();
        let mut then = None;
        match shown {
            None => {}
            Some(Shown::Rows { rows, first }) => {
                let lit = self.lit(&rows, first);
                Popover::new(("search", field), anchor)
                    .align_end()
                    .min_width(WIDTH)
                    .padding(4.0)
                    .takes_focus(false)
                    .show(ctx, |ui| {
                        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                        let at = ui.max_rect().min;
                        for (i, row) in rows.iter().enumerate() {
                            let rect = Rect::from_min_size(
                                pos2(at.x, at.y + i as f32 * suggest::ROW),
                                vec2(WIDTH - 10.0, suggest::ROW),
                            );
                            let response =
                                ui.interact(rect, field.with(("suggested", i)), Sense::CLICK);
                            response.widget_info(|| {
                                let on = lit == Some(i);
                                let role = egui::Role::ListBoxOption;
                                egui::WidgetInfo::selected(role, true, on, &row.name)
                            });
                            if moved && response.hovered() {
                                self.active = Some(i);
                            }
                            suggest::paint_row(ui, images, rect, &row.look, lit == Some(i));
                            if response.clicked() {
                                then = Some(row.then.clone());
                            }
                        }
                        let size = vec2(WIDTH - 10.0, rows.len() as f32 * suggest::ROW);
                        ui.allocate_rect(Rect::from_min_size(at, size), Sense::hover());
                        self.open = Some(crate::widgets::float::panel(ui.ctx()));
                    });
            }
            Some(Shown::NoPeople) => {
                Popover::new(("search", field), anchor)
                    .align_end()
                    .min_width(WIDTH)
                    .padding(12.0)
                    .takes_focus(false)
                    .show(ctx, |ui| {
                        let color = Theme::of(ui.ctx()).c.muted;
                        let note = texts::search_no_people();
                        let at = controls::paragraph(
                            ui,
                            note,
                            crate::text::UI,
                            color,
                            ui.available_width(),
                        );
                        let response = ui.interact(at, field.with("no-people"), Sense::hover());
                        crate::widgets::announce(&response, egui::Role::Status, note);
                    });
            }
            Some(Shown::Day(key)) => {
                let picked = Popover::new(("search-day", field), anchor)
                    .align_end()
                    .min_width(DAY_WIDTH)
                    .padding(8.0)
                    .takes_focus(false)
                    .show(ctx, |ui| {
                        let picked = self.day_panel(ui, field, key);
                        self.open = Some(crate::widgets::float::panel(ui.ctx()));
                        picked
                    });
                match picked {
                    Some(Some((key, value))) => {
                        then = Some(filters::pick_at(text, caret(ctx, field, text), key, &value));
                    }
                    Some(None) => {}
                    // Esc in the calendar, or a press beside it.
                    None if was_open => {
                        self.open = None;
                        self.dismissed = Some(text.clone());
                        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                            ctx.memory_mut(|m| m.request_focus(field));
                        }
                    }
                    None => {}
                }
            }
        }
        let Some(then) = then else {
            return false;
        };
        self.pick(ctx, field, text, then);
        true
    }

    /// Before, on or after a day: the key and the day to put into the field,
    /// or the key alone once another is chosen.
    fn day_panel(&mut self, ui: &mut Ui, field: Id, key: Key) -> Option<(Key, String)> {
        let written = |day: NaiveDate| Some((key, day.to_string()));
        ui.spacing_mut().item_spacing = vec2(space::S1, space::S2);
        let labels = Key::DATES.map(Key::label);
        let selected = Key::DATES.iter().position(|k| *k == key).unwrap_or(0);
        let id = field.with("day-kind");
        if let Some(chosen) = controls::chips(ui, id, &labels, selected, 28.0) {
            return Some((Key::DATES[chosen], String::new()));
        }
        let today = Local::now().date_naive();
        let mut day = self.day.unwrap_or(today);
        calendar::show(ui, &mut day, NaiveDate::MIN..=NaiveDate::MAX);
        if day != today || self.day.is_some() {
            self.day = Some(day);
        }
        ui.horizontal(|ui| {
            let small = |label| Button::new(label).ghost().small();
            if ui.add(small(texts::day_today())).clicked() {
                return written(today);
            }
            if ui.add(small(texts::day_yesterday())).clicked() {
                return written(today - Days::new(1));
            }
            let apply = Button::new(texts::search_use_day()).primary().small();
            ui.add_space(ui.available_width() - apply.natural_width(ui) - space::S1);
            ui.add(apply).clicked().then(|| written(day)).flatten()
        })
        .inner
    }
}
