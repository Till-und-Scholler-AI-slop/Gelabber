//! `.ui-button` and `.ui-icon-button` (components/ui/Button.tsx,
//! IconButton.tsx, ui.css).

use egui::{Color32, Id, Rect, Response, Sense, Ui, Vec2, Widget};

use super::motion::settle;
use super::{eased_fill, focus_ring, keyboard_focus, snap};
use crate::gradient::Fill;
use crate::icons::{self, Icon};
use crate::text::{self, Block};
use crate::theme::{Colors, Theme, brightness, control, corner, mix, motion};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    Primary,
    #[default]
    Secondary,
    Ghost,
    Danger,
    DangerOutline,
    /// A border and no fill until hovered ("+ Neue Rolle").
    Outline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl ButtonSize {
    /// All alike on what floats ([`crate::theme::on_page`]).
    fn height(self, theme: &Theme) -> f32 {
        match self {
            _ if theme.floats => control::FLOAT,
            Self::Sm => control::SM,
            Self::Md => control::MD,
            Self::Lg => control::LG,
        }
    }

    fn padding(self, theme: &Theme) -> f32 {
        match self {
            _ if theme.floats => 12.0,
            Self::Sm => 12.0,
            Self::Md => 16.0,
            Self::Lg => 20.0,
        }
    }
}

/// The chevron of [`Button::dropdown`], and with the gap before it.
const CHEVRON: f32 = 14.0;
const CHEVRON_ROOM: f32 = 20.0;

/// Whether every one of the required fields has something in it.
pub fn filled(fields: &[&str]) -> bool {
    fields.iter().all(|text| !text.trim().is_empty())
}

/// A button as `<Button variant size>`: `ui.add(Button::new("…").primary())`.
#[must_use]
pub struct Button<'a> {
    label: &'a str,
    variant: ButtonVariant,
    size: ButtonSize,
    icon: Option<Icon>,
    fill_width: bool,
    width: Option<f32>,
    max_width: f32,
    height: Option<f32>,
    disabled: bool,
    /// Something the action cannot do without is still missing.
    incomplete: bool,
    /// Disabled, yet in the focus order (`aria-disabled`).
    focusable: bool,
    pending: Option<&'a str>,
    text_color: Option<Color32>,
    /// Opens the browser: the mark after the label ([`super::external`]).
    external: bool,
    /// Opens a menu: the chevron after the label.
    dropdown: bool,
    /// The accessible name where the label alone does not say what it
    /// acts on (`aria-label`).
    name: Option<&'a str>,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            variant: ButtonVariant::Secondary,
            size: ButtonSize::Md,
            icon: None,
            fill_width: false,
            width: None,
            max_width: f32::INFINITY,
            height: None,
            disabled: false,
            incomplete: false,
            focusable: false,
            pending: None,
            text_color: None,
            external: false,
            dropdown: false,
            name: None,
        }
    }

    /// The accessible name in place of the label (`aria-label`).
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    /// A click that opens the browser: the mark after the label.
    pub fn external(mut self) -> Self {
        self.external = true;
        self
    }

    /// A click that opens a menu: the chevron after the label.
    pub fn dropdown(mut self) -> Self {
        self.dropdown = true;
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn primary(self) -> Self {
        self.variant(ButtonVariant::Primary)
    }

    pub fn ghost(self) -> Self {
        self.variant(ButtonVariant::Ghost)
    }

    pub fn danger(self) -> Self {
        self.variant(ButtonVariant::Danger)
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn small(self) -> Self {
        self.size(ButtonSize::Sm)
    }

    pub fn large(self) -> Self {
        self.size(ButtonSize::Lg)
    }

    /// A leading icon (16px, `gap: 8px`).
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Stretch to the available width (a button in a column flex).
    pub fn fill(mut self) -> Self {
        self.fill_width = true;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// No wider than this: a longer label is cut with `…`.
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = width;
        self
    }

    /// A taller box, as `align-items: stretch` makes it in a flex row.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Not to be pressed before `there`: the one way a dialog's main button
    /// waits for its required fields ([`filled`]) or choices. Enter in an
    /// empty field still names what is missing.
    pub fn needs(mut self, there: bool) -> Self {
        self.incomplete |= !there;
        self
    }

    /// Unavailable but focusable (`aria-disabled="true"`): it looks and
    /// acts disabled, yet keyboard focus reaches it, so a tooltip can say
    /// why on focus too.
    pub fn unavailable_focusable(mut self) -> Self {
        self.disabled = true;
        self.focusable = true;
        self
    }

    /// While `Some`, the label is swapped and the button is busy: disabled
    /// but keeping its variant's look (`aria-busy`).
    pub fn pending(mut self, label: Option<&'a str>) -> Self {
        self.pending = label;
        self
    }

    /// Overrides the label colour (toast actions use accent text).
    pub fn text_color(mut self, color: Color32) -> Self {
        self.text_color = Some(color);
        self
    }

    /// The width it takes without `width` or `fill`: the label (or the
    /// pending one), the icon, the padding and the border.
    pub fn natural_width(&self, ui: &Ui) -> f32 {
        let label = self.pending.unwrap_or(self.label);
        let block = Block::single(ui, label, self.style(), Color32::WHITE);
        let padding = self.size.padding(&Theme::of(ui.ctx()));
        block.width() + self.adornments_width() + 2.0 * padding + 2.0
    }

    /// The leading icon and the trailing mark, with their gaps.
    fn adornments_width(&self) -> f32 {
        let icon_w = if self.icon.is_some() { 16.0 + 8.0 } else { 0.0 };
        let mark_w = if self.external {
            super::external::ROOM
        } else if self.dropdown {
            CHEVRON_ROOM
        } else {
            0.0
        };
        icon_w + mark_w
    }

    fn style(&self) -> text::TextStyle {
        let style = match self.size {
            ButtonSize::Lg => text::UI.size(14.0),
            _ => text::UI,
        };
        match self.variant {
            ButtonVariant::Primary | ButtonVariant::Danger => style.weight(600.0),
            _ => style,
        }
    }
}

struct Look {
    fill: Fill,
    hover_fill: Fill,
    border: Color32,
    text: Color32,
}

/// The fill of a plain button, at rest and under the pointer. It stands out
/// from the page by itself: only fields have a border.
pub(crate) fn raised(c: &Colors) -> (Color32, Color32) {
    (mix(c.surface, c.text, 0.07), mix(c.surface, c.text, 0.14))
}

/// The border of a filled button: only high contrast needs one.
fn outline(theme: &Theme) -> Color32 {
    if theme.definition.is_high_contrast() {
        theme.c.border_strong
    } else {
        Color32::TRANSPARENT
    }
}

fn look(theme: &Theme, variant: ButtonVariant) -> Look {
    let c = &theme.c;
    match variant {
        // On what floats a button has an edge and no fill, and the one that
        // calls off has neither.
        ButtonVariant::Secondary | ButtonVariant::Outline if theme.floats => Look {
            fill: Color32::TRANSPARENT.into(),
            hover_fill: c.hover.into(),
            border: c.rim,
            text: c.text,
        },
        ButtonVariant::Ghost if theme.floats => Look {
            fill: Color32::TRANSPARENT.into(),
            hover_fill: c.hover.into(),
            border: Color32::TRANSPARENT,
            text: c.muted,
        },
        ButtonVariant::Primary => Look {
            fill: theme.accent_fill(),
            hover_fill: theme.accent_fill().map(|c| brightness(c, 1.07)),
            border: Color32::TRANSPARENT,
            text: c.accent_ink,
        },
        ButtonVariant::Secondary => Look {
            fill: raised(c).0.into(),
            hover_fill: raised(c).1.into(),
            border: outline(theme),
            text: c.text,
        },
        ButtonVariant::Ghost => Look {
            fill: Color32::TRANSPARENT.into(),
            hover_fill: c.hover.into(),
            border: Color32::TRANSPARENT,
            text: c.text,
        },
        ButtonVariant::Danger => Look {
            fill: c.danger_bg.into(),
            hover_fill: theme.danger_hover.into(),
            border: Color32::TRANSPARENT,
            text: c.on_danger,
        },
        ButtonVariant::DangerOutline => Look {
            fill: Color32::TRANSPARENT.into(),
            hover_fill: c.danger_bg.gamma_multiply(0.14).into(),
            border: c.danger,
            text: c.danger,
        },
        ButtonVariant::Outline => Look {
            fill: Color32::TRANSPARENT.into(),
            hover_fill: c.hover.into(),
            border: c.border_strong,
            text: c.text,
        },
    }
}

impl Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let theme = Theme::of(ui.ctx());
        let style = self.style();
        let label = self.pending.unwrap_or(self.label);
        let padding = self.size.padding(&theme);
        let around = self.adornments_width() + 2.0 * padding + 2.0;
        let mut block = Block::single(ui, label, style, Color32::WHITE);
        if block.width() + around > self.max_width {
            block = text::line(ui, label, style, Color32::WHITE, self.max_width - around);
        }
        let icon_w = if self.icon.is_some() { 16.0 + 8.0 } else { 0.0 };
        let content_w = block.width() + self.adornments_width();
        let mut width = if self.fill_width {
            ui.available_width()
        } else {
            self.width.unwrap_or(content_w + 2.0 * padding + 2.0)
        };
        let mut leaving = None;
        // The main button of a dialog says what came of the press: its word
        // crosses over and its width glides.
        if super::modal::in_footer(ui) {
            let id = ui.next_auto_id();
            width = settle(ui.ctx(), id.with("width"), width, motion::FEEDBACK);
            leaving = last_word(ui.ctx(), id.with("word"), label);
        }
        let height = self.height.unwrap_or_else(|| self.size.height(&theme));
        let busy = self.pending.is_some();
        let off = self.disabled || self.incomplete;
        let enabled = !off && !busy;
        let sense = if enabled {
            Sense::click()
        } else if self.focusable && !busy {
            Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
        super::popover::focus_first(&response);
        let name = self.name.unwrap_or(label);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
        if self.external {
            super::external::describe(&response);
        }
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let mut look = look(&theme, self.variant);
        let unavailable = off && !busy;
        if unavailable {
            look = Look {
                fill: theme.c.surface.into(),
                hover_fill: theme.c.surface.into(),
                border: if theme.floats {
                    Color32::TRANSPARENT
                } else {
                    outline(&theme)
                },
                text: theme.c.subtle,
            };
        }
        if let Some(color) = self.text_color.filter(|_| !unavailable) {
            look.text = color;
        }
        let hovered = enabled && response.hovered();
        let fill = eased_fill(
            ui.ctx(),
            response.id.with("hover"),
            hovered,
            look.fill,
            look.hover_fill,
        );
        let pressed = enabled && response.is_pointer_button_down_on();
        let scale = ui.ctx().animate_value_with_time(
            response.id.with("press"),
            if pressed {
                motion::press_scale(ui.ctx())
            } else {
                1.0
            },
            motion::time(ui.ctx(), motion::FEEDBACK),
        );
        let shown = Rect::from_center_size(rect.center(), rect.size() * scale);
        let painter = ui.painter();
        let radius = theme.radius.sm;
        let box_rect = snap(ui.ctx(), shown);
        if response.has_focus() && keyboard_focus(ui.ctx()) {
            focus_ring(painter, box_rect, radius, &theme);
        }
        fill.paint(
            painter,
            box_rect,
            corner(radius),
            super::line(ui.ctx(), look.border),
        );
        let line = style.line_px();
        let top = rect.center().y - line / 2.0;
        let mut x = rect.center().x - content_w / 2.0;
        if let Some(icon) = self.icon {
            icons::paint(
                painter,
                icon,
                egui::pos2(x, rect.center().y - 8.0),
                16.0,
                look.text,
            );
            x += icon_w;
        }
        if let Some((word, share)) = leaving {
            let painter = painter.with_clip_rect(box_rect.intersect(painter.clip_rect()));
            let last = Block::single(ui, &word, style, Color32::WHITE);
            let at = egui::pos2(rect.center().x - last.width() / 2.0, top);
            last.paint_tinted(&painter, at, Some(look.text.gamma_multiply(1.0 - share)));
            let color = look.text.gamma_multiply(share);
            block.paint_tinted(&painter, egui::pos2(x, top), Some(color));
        } else {
            block.paint_tinted(painter, egui::pos2(x, top), Some(look.text));
        }
        if self.external {
            let right = x + block.width() + super::external::ROOM;
            super::external::paint(painter, right, rect.center().y, look.text);
        }
        if self.dropdown {
            let at = egui::pos2(
                x + block.width() + CHEVRON_ROOM - CHEVRON,
                rect.center().y - CHEVRON / 2.0,
            );
            icons::paint(painter, Icon::Chevron, at, CHEVRON, look.text);
        }
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if unavailable && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
        } else if busy && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Progress);
        }
        response
    }
}

/// The word a button showed before `label`, while it fades, and how much of
/// `label` is there.
fn last_word(ctx: &egui::Context, id: egui::Id, label: &str) -> Option<(String, f32)> {
    let (last, now): (String, String) = ctx
        .data(|d| d.get_temp(id))
        .unwrap_or_else(|| (String::new(), label.to_owned()));
    let (last, turned) = if now == label {
        (last, false)
    } else {
        (now, true)
    };
    // 0 or 1: which of two values `settle` is on its way to.
    let side: f32 = ctx.data(|d| d.get_temp(id.with("side"))).unwrap_or(0.0);
    let side = if turned { 1.0 - side } else { side };
    let at = settle(ctx, id.with("share"), side, motion::FEEDBACK);
    ctx.data_mut(|d| {
        d.insert_temp(id, (last.clone(), label.to_owned()));
        d.insert_temp(id.with("side"), side);
    });
    let share = 1.0 - (side - at).abs();
    (share < 1.0).then_some((last, share))
}

/// `.ui-icon-button`: a square, transparent button with a muted icon.
#[must_use]
pub struct IconButton<'a> {
    icon: Icon,
    label: &'a str,
    size: f32,
    icon_size: f32,
    secondary: bool,
    pressed: bool,
    disabled: bool,
    rect: Option<Rect>,
    /// The password toggle keeps a transparent fill on hover and pressed.
    plain: bool,
    /// The tooltip, where it says more than the name (`title`).
    title: Option<&'a str>,
    /// The icon turned clockwise by quarters (`rotate`).
    turn: u8,
    /// Its left and right change places.
    mirrored: bool,
    id: Option<Id>,
}

impl<'a> IconButton<'a> {
    /// `label` is the accessible name and the tooltip.
    pub fn new(icon: Icon, label: &'a str) -> Self {
        Self {
            icon,
            label,
            size: control::MD,
            icon_size: icons::MD,
            secondary: false,
            pressed: false,
            disabled: false,
            rect: None,
            plain: false,
            title: None,
            turn: 0,
            mirrored: false,
            id: None,
        }
    }

    /// A tooltip other than the name.
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// A name of its own, with [`Self::at`]: for who asks for its focus.
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// The icon turned clockwise by `quarters` × 90°.
    pub fn turned(mut self, quarters: u8) -> Self {
        self.turn = quarters;
        self
    }

    /// The icon as in a mirror: what goes back goes on.
    pub fn mirrored(mut self) -> Self {
        self.mirrored = true;
        self
    }

    /// `xs` 28, `sm` 32, `md` 36.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    pub fn secondary(mut self) -> Self {
        self.secondary = true;
        self
    }

    /// It is on (`aria-pressed`).
    pub fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = pressed;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draw into this rect instead of allocating a square.
    pub fn at(mut self, rect: Rect) -> Self {
        self.rect = Some(rect);
        self
    }

    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }
}

impl Widget for IconButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let sense = if self.disabled {
            Sense::hover()
        } else {
            Sense::click()
        };
        let (rect, response) = match self.rect {
            Some(rect) => {
                let id = self.id.unwrap_or_else(|| {
                    let id = ui.next_auto_id();
                    ui.skip_ahead_auto_ids(1);
                    id
                });
                (rect, ui.interact(rect, id, sense))
            }
            None => {
                // Smaller on what floats, unless a place asks for its own.
                let size = match self.size {
                    control::MD if theme.floats => control::XS,
                    size => size,
                };
                ui.allocate_exact_size(Vec2::splat(size), sense)
            }
        };
        let response = response.on_hover_text(self.title.unwrap_or(self.label));
        super::popover::focus_first(&response);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, !self.disabled, self.label)
        });
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let hovered = !self.disabled && response.hovered();
        let (rest_fill, rest_fg, border) = if self.secondary {
            match theme.floats {
                true => (Color32::TRANSPARENT.into(), c.text, c.rim),
                false => (Fill::from(raised(c).0), c.text, outline(&theme)),
            }
        } else {
            (Color32::TRANSPARENT.into(), c.muted, Color32::TRANSPARENT)
        };
        let (mut fill, mut fg) = (rest_fill, rest_fg);
        if hovered {
            fg = c.text;
            if self.secondary {
                fill = raised(c).1.into();
            } else if !self.plain {
                fill = c.hover.into();
            }
        }
        if self.pressed {
            if self.plain {
                fg = c.text;
            } else {
                fill = c.selected.into();
                fg = c.text;
            }
        }
        if self.disabled {
            fg = c.subtle;
        }
        let fill = eased_fill(
            ui.ctx(),
            response.id.with("fill"),
            fill != rest_fill,
            rest_fill,
            fill,
        );
        let pressed = !self.disabled && response.is_pointer_button_down_on();
        let scale = ui.ctx().animate_value_with_time(
            response.id.with("press"),
            if pressed {
                motion::press_scale(ui.ctx())
            } else {
                1.0
            },
            motion::time(ui.ctx(), motion::FEEDBACK),
        );
        let shown = snap(
            ui.ctx(),
            Rect::from_center_size(rect.center(), rect.size() * scale),
        );
        let painter = ui.painter();
        let ring = response.has_focus() && keyboard_focus(ui.ctx());
        if ring && !self.plain {
            focus_ring(painter, shown, theme.radius.sm, &theme);
        }
        fill.paint(
            painter,
            shown,
            corner(theme.radius.sm),
            super::line(ui.ctx(), border),
        );
        // Inside a field (the password eye): ring along its own edge.
        if ring && self.plain {
            super::focus_ring_edge(painter, shown, theme.radius.sm, &theme);
        }
        let size = self.icon_size * scale;
        if self.mirrored {
            icons::paint_mirrored(painter, self.icon, rect.center(), size, fg);
        } else if self.turn == 0 {
            icons::paint_centered(painter, self.icon, rect, size, fg);
        } else {
            let min = rect.center() - Vec2::splat(size / 2.0);
            icons::paint_turned(painter, self.icon, min, size, fg, self.turn);
        }
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response
    }
}
