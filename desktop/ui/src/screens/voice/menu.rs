//! The rows of the call's menus, and a menu's second level: "Qualität" and
//! "Moderieren" take the place of the menu they belong to, with the way
//! back on top, so that a menu fits every window.

use egui::{Id, Rect, Response, Sense, Ui, pos2, vec2};

use crate::icons::{self, Icon};
use crate::screens::shell::common;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Switch, eased, motion, popover};

/// How high a row is.
const ROW: f32 = crate::theme::control::MD;
/// The width of the call bar's menus.
pub const WIDTH: f32 = 280.0;

/// What stands at the end of a row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Nothing,
    Switch(bool),
    /// It leads to another level.
    Onwards,
}

fn row(ui: &mut Ui, icon: Option<Icon>, label: &str, danger: bool, end: End) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = common::click(ui, rect, Id::unique(("gelabber-call-menu", label)));
    response.widget_info(|| match end {
        End::Switch(on) => egui::WidgetInfo::selected(egui::Role::Switch, true, on, label),
        End::Nothing | End::Onwards => egui::WidgetInfo::labeled(egui::Role::MenuItem, true, label),
    });
    popover::focus_first(&response);
    let fresh = Id::unique("gelabber-call-menu-fresh");
    if ui.data_mut(|d| d.remove_temp::<bool>(fresh)).is_some() {
        response.request_focus();
    }
    let fill = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        c.hover.gamma_multiply(0.0),
        c.hover,
    );
    let painter = ui.painter();
    painter.rect_filled(rect, corner(theme.radius.sm), fill);
    let (ink, faint) = if danger {
        (c.danger, c.danger)
    } else {
        (c.text, c.muted)
    };
    let mid = rect.center().y;
    let mut x = rect.left() + space::S2;
    if let Some(icon) = icon {
        icons::paint(
            painter,
            icon,
            pos2(x, mid - icons::MD / 2.0),
            icons::MD,
            faint,
        );
        x += icons::MD + space::S2;
    }
    let right = rect.right() - space::S2;
    let end_width = match end {
        End::Nothing => 0.0,
        End::Switch(_) => 38.0 + space::S2,
        End::Onwards => icons::SM + space::S2,
    };
    let words = common::line(ui, label, text::UI, ink, (right - end_width - x).max(1.0));
    common::paint_mid(ui.painter(), &words, x, mid);
    let mark = pos2(right - icons::SM, mid - icons::SM / 2.0);
    match end {
        End::Switch(mut on) => {
            let at = Rect::from_min_size(pos2(right - 38.0, mid - 11.0), vec2(38.0, 22.0));
            ui.put(at, Switch::new(&mut on).decorative());
        }
        End::Onwards => {
            icons::paint_turned(ui.painter(), Icon::Chevron, mark, icons::SM, c.muted, 3);
        }
        End::Nothing => {}
    }
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    response
}

/// Something to do; true once pressed.
pub fn action(ui: &mut Ui, icon: Icon, label: &str, danger: bool) -> bool {
    row(ui, Some(icon), label, danger, End::Nothing).clicked()
}

/// Something that is on or off; true once pressed.
pub fn switch(ui: &mut Ui, icon: Option<Icon>, label: &str, on: bool) -> bool {
    row(ui, icon, label, false, End::Switch(on)).clicked()
}

/// The way to another level; true once pressed.
pub fn onwards(ui: &mut Ui, icon: Icon, label: &str) -> bool {
    row(ui, Some(icon), label, false, End::Onwards).clicked()
}

/// The way back, named after the level it leaves; true once pressed.
pub fn back(ui: &mut Ui, label: &str) -> bool {
    let pressed = row(ui, Some(Icon::Back), label, false, End::Nothing).clicked();
    rule(ui);
    pressed
}

/// The line between two groups.
pub fn rule(ui: &mut Ui) {
    let c = Theme::of(ui.ctx()).c;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), rect.center().y);
}

/// What a menu says that is not to press, `Role::Status` where it comes
/// while one looks.
pub fn note(ui: &mut Ui, words: &str, role: egui::Role) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width() - 2.0 * space::S2;
    let block = Block::wrapped(ui, words, text::UI, c.muted, width);
    let size = vec2(ui.available_width(), block.height() + 2.0 * space::S2);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    crate::widgets::announce(&response, role, words);
    block.paint(ui.painter(), rect.min + vec2(space::S2, space::S2));
}

/// Draws level `level` of the menu `id`. Another level takes the place of
/// the one before, and its first row takes the focus.
pub fn levels<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    level: usize,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let id = Id::unique(("gelabber-call-menu-level", id));
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let opening = popover::opening(ui.ctx());
    let before = ui.data_mut(|d| {
        let before = d.get_temp::<usize>(id);
        d.insert_temp(id, level);
        before
    });
    let fresh = Id::unique("gelabber-call-menu-fresh");
    if !opening && before.is_some_and(|before| before != level) {
        ui.data_mut(|d| d.insert_temp(fresh, true));
    }
    let out = motion::steps(ui, id, Some(level), content);
    ui.data_mut(|d| d.remove::<bool>(fresh));
    out
}
