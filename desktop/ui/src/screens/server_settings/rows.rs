//! The rows the lists of the settings share.

use egui::{Rect, Sense, Ui, vec2};

use crate::icons::Icon;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{self, Theme, motion as times};
use crate::widgets::{IconButton, Popover, float, motion};

pub(super) fn list_top(ui: &mut Ui) {
    let theme = Theme::of(ui.ctx());
    let top = ui.cursor().min;
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        top.x..=top.x + ui.available_width(),
        top.y,
    );
    ui.add_space(1.0);
}

pub(super) fn row_frame(ui: &mut Ui) -> Rect {
    row_frame_of(ui, 56.0)
}

pub(super) fn row_frame_of(ui: &mut Ui, height: f32) -> Rect {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        rect.x_range(),
        rect.bottom() - 1.0,
    );
    rect
}

/// "…" at the end of a row, and its menu of `items`; the one chosen, which
/// closes it. `label` names the button.
pub(super) fn more_menu<T: Copy>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    at: Rect,
    label: &str,
    items: &[(&str, T)],
    harms: impl Fn(T) -> bool,
) -> Option<T> {
    let id = egui::Id::unique(("gelabber-row-more", id));
    // In place: a widget put into the row would take the list's cursor back.
    let button = controls::place(ui, egui::UiBuilder::new().max_rect(at), |ui| {
        let button = IconButton::new(Icon::More, label).size(at.height());
        ui.add(button.pressed(menu_open(ui, id)).at(at))
    });
    menu_of(ui, id, &button, at, items, harms)
}

/// Whether the menu `id` is open.
pub(super) fn menu_open(ui: &Ui, id: egui::Id) -> bool {
    ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false)
}

/// The menu `id` of `items` that a click on `button` opens and closes under
/// `at`; the one chosen, which closes it too. What `harms` stands under a
/// line, in the colour of danger.
pub(super) fn menu_of<T: Copy>(
    ui: &Ui,
    id: egui::Id,
    button: &egui::Response,
    at: Rect,
    items: &[(&str, T)],
    harms: impl Fn(T) -> bool,
) -> Option<T> {
    let mut open = menu_open(ui, id) != button.clicked();
    let mut picked = None;
    if open {
        let shown = Popover::new(id.with("menu"), at)
            .align_end()
            .min_width(200.0)
            .show(ui.ctx(), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, (label, item)) in items.iter().enumerate() {
                    let harm = harms(*item);
                    if harm && i > 0 && !harms(items[i - 1].1) {
                        float::rule(ui);
                    }
                    let row = float::Row::new(label).danger(harm);
                    if row.role(egui::Role::Button).show(ui).clicked() {
                        picked = Some(*item);
                    }
                }
            });
        open = shown.is_some() && picked.is_none();
    }
    ui.data_mut(|d| d.insert_temp(id, open));
    picked
}

/// The head of a list: its name, and at the right what `actions` adds, from
/// the right.
pub(super) fn list_head<R>(ui: &mut Ui, title: &str, actions: impl FnOnce(&mut Ui) -> R) -> R {
    let theme = Theme::of(ui.ctx());
    let rect = Rect::from_min_size(
        ui.cursor().min,
        vec2(ui.available_width(), theme::control::MD),
    );
    if !title.is_empty() {
        let style = text::UI.weight(600.0);
        let block = Block::single(ui, title, style, theme.c.text);
        let at = rect.left_center() - vec2(0.0, block.height() / 2.0);
        block.paint(ui.painter(), at);
        let place = Rect::from_min_size(at, block.size());
        let name = ui.interact(
            place,
            ui.scope_id().with(("list-head", title)),
            Sense::hover(),
        );
        crate::widgets::announce(&name, egui::Role::Heading, title);
    }
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let builder = egui::UiBuilder::new().max_rect(rect).layout(layout);
    let out = controls::place(ui, builder, |ui| {
        ui.spacing_mut().item_spacing.x = theme::space::S3;
        actions(ui)
    });
    ui.advance_cursor_after_rect(rect);
    ui.add_space(theme::space::S2);
    out
}

/// The room a row left in its list, which closes instead of jumping.
#[derive(Default)]
pub(super) struct Closing(Vec<Gap>);

struct Gap {
    /// The row it was, counted from the top.
    index: usize,
    height: f32,
    since: f64,
}

impl Closing {
    pub(super) fn closed(&mut self, ctx: &egui::Context, index: usize, height: f32) {
        let since = ctx.input(|i| i.time);
        self.0.push(Gap {
            index,
            height,
            since,
        });
    }

    /// Before the row `index` is drawn (and once after the last).
    pub(super) fn space(&mut self, ui: &mut Ui, index: usize) {
        let ctx = ui.ctx().clone();
        let time = f64::from(times::time(&ctx, times::SMALL));
        let (now, step) = ctx.input(|i| (i.time, f64::from(i.predicted_dt)));
        self.0.retain(|gap| now - gap.since < time);
        for gap in self.0.iter().filter(|gap| gap.index == index) {
            let t = ((now - gap.since + step) / time).clamp(0.0, 1.0) as f32;
            ui.add_space(gap.height * (1.0 - motion::ease_out(t)));
            ctx.request_repaint();
        }
    }
}
