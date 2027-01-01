//! What every screen is built from. A screen takes these and the theme's
//! values; it draws no menu, dialog, scroll edge or movement of its own.
//!
//! - **Menus**: [`Popover`] stays inside the window, scrolls when it is
//!   higher, comes from its control and fades out. Nothing to switch on.
//!   Rows: [`float::Row`], from edge to edge; groups by [`float::rule`].
//! - **Dialogs**: [`Modal`] keeps its title and its footer in place and
//!   scrolls what lies between. Buttons that end a dialog go in the footer
//!   through [`modal::buttons`], never in the body. A dialog of several
//!   steps says which one it shows ([`Modal::step`]).
//!   What it is about goes beside the title ([`Modal::about`]).
//! - **Choices** in a menu or dialog: [`float::choice`] and [`float::list`]
//!   for rows with a check mark, [`float::strip`] for a few short values;
//!   no radio circles, cards or single pills. A search over a list is
//!   [`TextField::search`].
//! - **Scrolling**: a plain `egui::ScrollArea` on the page or a sidebar has
//!   soft edges already; on a card use [`scroll::soft`].
//! - **Movement**: [`motion`], with the times of [`crate::theme::motion`].
//! - **Text**: the styles of [`crate::text`]: `TIME` 11, `META` and `GROUP`
//!   12, `UI` 13, `BODY` 14, `TITLE_SM` 16, `PAGE` 22; weights 400, 500, 600.
//!   No capitals but "LIVE".
//! - **Radii** `theme.radius`: `xs` a mark, `sm` a control, `lg` a card or
//!   menu, `xl` a dialog. **Space** 4, 8, 12, 16, 24, 32. **Icons**
//!   [`crate::icons::SM`], `MD`, `LG`: 14, 16, 20.
//! - **Surfaces** `theme.c`: `rail`, `panel`, `bg`, `elevated`, each a step
//!   nearer. Between two of them no line, or [`edge_h`] and [`edge_v`], which
//!   draw one only in the themes that need it.
//! - **Colour**: `accent` is for what waits for someone, where someone is,
//!   and the one main action of a page. A choice is `selected`, a link or a
//!   button text is `text`. `online` green, `live` coral, `danger` red mean
//!   only that. A role's colour is in the name, never a dot.

pub mod avatar;
pub mod avatar_frame;
pub mod badge;
pub mod button;
pub mod crop;
pub mod empty;
pub mod external;
pub mod field;
pub mod float;
#[cfg(test)]
mod gallery;
pub mod glide;
pub mod link;
pub mod menu;
pub mod modal;
pub mod motion;
pub mod opener;
pub mod page_nav;
pub mod popover;
pub mod qr;
pub mod save_bar;
pub mod scroll;
pub mod separator;
pub mod skeleton;
pub mod status;
pub mod switch;
pub mod tabs;
pub mod tooltip;
pub mod travel;
pub mod typing;
pub mod unfold;

pub use avatar::{Avatar, AvatarSize, Presence};
pub use avatar_frame::{AvatarFrame, framed};
pub use badge::{Badge, BadgeTone, count_badge, count_width, mention_badge};
pub use button::{Button, ButtonSize, ButtonVariant, IconButton, filled};
pub use empty::empty;
pub use field::{FieldOutput, TextField};
pub use glide::Glide;
pub use link::Link;
pub use menu::menu;
pub use modal::{Modal, ModalOutput, ModalWidth, quick_height};
pub use popover::{Popover, menu_item};
pub use separator::{edge_h, edge_v, hairline_h, hairline_v, line, rule_h, rule_v};
pub use status::{FormError, InlineStatus, StatusTone, copy_button, load_error};
pub use switch::{Checkbox, Switch};
pub use tooltip::Tooltip;
pub use typing::{TYPING_DOTS, typing_dots};
pub use unfold::{details, unfold};

use egui::{Color32, Painter, Rect, Stroke, StrokeKind};

use crate::gradient::Fill;
use crate::theme::{Theme, corner};

/// Gives a drawn text its accessibility node (`role="alert"`, `"status"`,
/// a plain label), so screen readers hear it and tests can find it.
pub fn announce(response: &egui::Response, role: egui::Role, text: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, text));
}

/// Whether focus moves by keyboard right now: `:focus-visible` shows the
/// ring for buttons and links only then; text fields always show it.
pub fn keyboard_focus(ctx: &egui::Context) -> bool {
    let id = egui::Id::unique("gelabber-keyboard-focus");
    let (tab, pointer) = ctx.input(|i| (i.key_pressed(egui::Key::Tab), i.pointer.any_pressed()));
    let mut state = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if tab {
        state = true;
    } else if pointer {
        state = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, state));
    state
}

/// Marks focus as moved by keyboard (or by pointer), as a shortcut that
/// opens a dialog does for :focus-visible in the browser.
pub fn set_keyboard_focus(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("gelabber-keyboard-focus"), on));
}

/// The focus ring: a gap of 2px around the box, then an outline of 2px that
/// follows its rounding.
pub fn focus_ring(painter: &Painter, rect: Rect, radius: f32, theme: &Theme) {
    painter.rect_stroke(
        rect.expand(3.0),
        corner(radius + 3.0),
        Stroke::new(2.0, theme.c.focus),
        StrokeKind::Middle,
    );
}

/// The ring of a text field the keyboard moved to, 2px over its border. While someone who clicked it writes, only the
/// border brightens. Paint it after the box.
pub fn field_focus_ring(painter: &Painter, rect: Rect, radius: f32, theme: &Theme, invalid: bool) {
    if !invalid && !keyboard_focus(painter.ctx()) {
        return;
    }
    let color = if invalid {
        theme.c.danger
    } else {
        theme.c.focus
    };
    painter.rect_stroke(
        rect.expand(1.0),
        corner(radius + 1.0),
        Stroke::new(2.0, color),
        StrokeKind::Inside,
    );
}

/// A text field's box: the field background, a border that brightens while
/// someone writes in it (red for a mistake), and the keyboard's ring.
pub fn field_box(painter: &Painter, rect: Rect, theme: &Theme, focused: bool, invalid: bool) {
    let f = theme.field;
    painter.rect(
        rect,
        corner(f.radius),
        f.bg,
        line(painter.ctx(), field_border(theme, focused, invalid)),
        StrokeKind::Inside,
    );
    if focused {
        field_focus_ring(painter, rect, f.radius, theme, invalid);
    }
}

/// The colour of a text field's border.
pub fn field_border(theme: &Theme, focused: bool, invalid: bool) -> Color32 {
    if invalid {
        theme.c.danger
    } else if focused {
        theme.field.border_focus
    } else {
        theme.field.border
    }
}

/// The 2px ring along a button's own edge (`outline-offset: -2px`): a
/// button inside a field (password eye, composer icons) rings inside
/// itself, as an offset ring would cross the field's frame (#561). Paint
/// it after the button's fill.
pub fn focus_ring_edge(painter: &Painter, rect: Rect, radius: f32, theme: &Theme) {
    painter.rect_stroke(
        rect.shrink(1.0),
        corner((radius - 1.0).max(0.0)),
        Stroke::new(2.0, theme.c.focus),
        StrokeKind::Middle,
    );
}

/// An inside-the-box `outline-offset: -2px` ring (list rows, tabs).
pub fn focus_ring_inset(painter: &Painter, rect: Rect, radius: f32, theme: &Theme) {
    painter.rect_stroke(
        rect.shrink(3.0),
        corner((radius - 3.0).max(0.0)),
        Stroke::new(2.0, theme.c.focus),
        StrokeKind::Middle,
    );
}

/// A colour that answers the pointer: there at once, back in
/// [`crate::theme::motion::FEEDBACK`].
pub fn eased(ctx: &egui::Context, id: egui::Id, on: bool, from: Color32, to: Color32) -> Color32 {
    lerp(from, to, answered(ctx, id, on))
}

fn answered(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    let back = crate::theme::motion::time(ctx, crate::theme::motion::FEEDBACK);
    ctx.animate_bool_with_time(id, on, if on { 0.0 } else { back })
}

/// [`eased`] between two fills, each a colour or a gradient.
pub fn eased_fill(ctx: &egui::Context, id: egui::Id, on: bool, from: Fill, to: Fill) -> Fill {
    from.lerp(to, answered(ctx, id, on))
}

/// The fill of a row in a list (a channel, a member, a menu's entry): there
/// under the pointer as [`eased`] says, a bit stronger while it is pressed.
/// `chosen` stands without the pointer.
pub fn row_fill(response: &egui::Response, chosen: bool) -> Color32 {
    row_fill_held(response, chosen, false)
}

/// [`row_fill`] of a row that is also lit while it is `held`: the pointer is
/// on one of its buttons, or its menu is open.
pub fn row_fill_held(response: &egui::Response, chosen: bool, held: bool) -> Color32 {
    let ctx = &response.ctx;
    let c = Theme::of(ctx).c;
    if chosen {
        return c.selected;
    }
    let hover = if response.is_pointer_button_down_on() {
        lerp(c.hover, c.selected, 0.5)
    } else {
        c.hover
    };
    let on = held || response.hovered() || response.is_pointer_button_down_on();
    eased(
        ctx,
        response.id.with("row-fill"),
        on,
        Color32::TRANSPARENT,
        hover,
    )
}

/// Per-channel lerp including alpha (premultiplied).
pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        ch(a.r(), b.r()),
        ch(a.g(), b.g()),
        ch(a.b(), b.b()),
        ch(a.a(), b.a()),
    )
}

/// Snaps a CSS length to device pixels, as Blink does for box edges.
pub fn snap(ctx: &egui::Context, rect: Rect) -> Rect {
    let ppp = ctx.pixels_per_point();
    let r = |v: f32| (v * ppp).round() / ppp;
    Rect::from_min_max(
        egui::pos2(r(rect.min.x), r(rect.min.y)),
        egui::pos2(r(rect.max.x), r(rect.max.y)),
    )
}
