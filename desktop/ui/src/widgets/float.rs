//! What floats looks like a window under a tiling desktop: as dark as the
//! sidebars, one crisp edge, one shadow. Rows, bands and lines run from edge
//! to edge; nothing in it has a box but fields and buttons.
//!
//! [`Row`] is every entry of a menu, a list of options or a list of hits,
//! [`choice`] one of several in a dialog, [`strip`] a few short values side
//! by side, [`section`] the words over a part, [`rule`] the line between two.

use egui::layers::ShapeIdx;
use egui::{Color32, Id, LayerId, Painter, Rect, Response, Role, Sense, Shape, Ui, Vec2, pos2};

use super::{focus_ring_inset, hairline_v, keyboard_focus, motion, rule_h};
use crate::icons::{self, Icon};
use crate::screens::settings::controls::arrowed;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, motion as times};

/// An entry of a menu.
pub const ROW: f32 = 28.0;
/// A choice in a dialog, a hit of a search.
pub const TALL: f32 = 34.0;
/// Beside the text of an entry.
pub const ROW_SIDE: f32 = 12.0;
/// A [`super::Switch`].
const SWITCH: Vec2 = Vec2::new(38.0, 22.0);
/// Beside everything in a dialog.
pub const SIDE: f32 = 16.0;
/// A few short values side by side.
const STRIP: f32 = 30.0;
/// Between an icon, the label and what follows it.
const GAP: f32 = 10.0;

/// The shadow, the surface and the edge of something that floats, in two
/// shapes; `share` of its opacity.
pub fn frame(painter: &Painter, theme: &Theme, rect: Rect, share: f32) {
    frame_of(painter, theme, rect, theme.c.elevated, share);
}

/// [`frame`] on another surface.
pub fn frame_of(painter: &Painter, theme: &Theme, rect: Rect, fill: Color32, share: f32) {
    let radius = corner(theme.radius.lg);
    painter.add(motion::faded(
        theme.shadow_1.as_shape(rect, radius).into(),
        share,
    ));
    painter.rect(
        rect,
        radius,
        fill.gamma_multiply(share),
        super::line(painter.ctx(), theme.c.rim.gamma_multiply(share)),
        egui::StrokeKind::Inside,
    );
}

/// The menu or dialog whose content is being drawn.
#[derive(Clone, Copy)]
struct Host {
    id: Id,
    panel: Rect,
    layer: LayerId,
    /// Under all rows: the band that glides with the keyboard.
    band: ShapeIdx,
}

fn host_id() -> Id {
    Id::unique("gelabber-float")
}

fn host(ui: &Ui) -> Option<Host> {
    ui.data(|d| d.get_temp::<Host>(host_id()))
        .filter(|host| host.layer == ui.layer_id())
}

/// Draws the content of what floats at `panel`. One that opens from it has
/// its own and gives the place back.
pub(super) fn inside<R>(ui: &mut Ui, id: Id, panel: Rect, content: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let outer: Option<Host> = ctx.data(|d| d.get_temp(host_id()));
    let band = ui.painter().add(Shape::Noop);
    let layer = ui.layer_id();
    ctx.data_mut(|d| {
        d.insert_temp(
            host_id(),
            Host {
                id,
                panel,
                layer,
                band,
            },
        )
    });
    let out = content(ui);
    ctx.data_mut(|d| match outer {
        Some(outer) => {
            d.insert_temp(host_id(), outer);
        }
        None => d.remove::<Host>(host_id()),
    });
    out
}

/// The frame of the menu or dialog whose content is being drawn, however far
/// that content has scrolled.
pub fn panel(ctx: &egui::Context) -> Rect {
    ctx.data(|d| d.get_temp::<Host>(host_id()))
        .map_or(Rect::NOTHING, |host| host.panel)
}

/// `rect` as wide as what floats around it, from edge to edge.
pub fn span(ui: &Ui, rect: Rect) -> Rect {
    match host(ui) {
        Some(host) => {
            let inner = host.panel.shrink(1.0);
            Rect::from_x_y_ranges(inner.x_range(), rect.y_range())
        }
        None => Rect::from_min_max(
            rect.min,
            pos2(rect.right().max(ui.max_rect().right()), rect.bottom()),
        ),
    }
}

/// Whether the keyboard and not the pointer moves the band right now.
fn keys_lead(ctx: &egui::Context) -> bool {
    let id = Id::unique("gelabber-float-keys");
    let (moved, key) = ctx.input(|i| {
        let key = i.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    pressed: true,
                    key: egui::Key::Tab
                        | egui::Key::ArrowUp
                        | egui::Key::ArrowDown
                        | egui::Key::ArrowLeft
                        | egui::Key::ArrowRight
                        | egui::Key::Home
                        | egui::Key::End,
                    ..
                }
            )
        });
        (i.pointer.delta() != Vec2::ZERO, key)
    });
    let leads = if key {
        true
    } else if moved {
        false
    } else {
        ctx.data(|d| d.get_temp(id)).unwrap_or(false)
    };
    ctx.data_mut(|d| d.insert_temp(id, leads));
    leads
}

/// The band of the row at `rect` (its [`span`]), under its text: on the one
/// that is `chosen` or open, under the pointer at once, and gliding with the
/// keyboard. Whether there is one.
pub fn band(ui: &Ui, response: &Response, rect: Rect, chosen: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let ctx = ui.ctx();
    let focused = response.has_focus() && keyboard_focus(ctx);
    let keys = keys_lead(ctx);
    let color = theme.c.selected;
    let hovered = response.hovered() && response.enabled() && !keys;
    if chosen || hovered {
        ui.painter().rect_filled(rect, 0.0, color);
    }
    let led = focused && (keys || !response.hovered());
    if led {
        match host(ui) {
            Some(host) if !chosen => {
                let at = motion::moved_rect(ctx, host.id.with("band"), rect, times::CLOSE);
                let shape = Shape::rect_filled(at, 0.0, color);
                ui.painter().set(host.band, shape);
            }
            _ => {
                ui.painter().rect_filled(rect, 0.0, color);
            }
        }
        // Where the band alone would not say it: on a choice that has one
        // anyway, and in a theme of high contrast.
        if chosen || theme.definition.is_high_contrast() {
            focus_ring_inset(ui.painter(), rect, 0.0, &theme);
        }
    }
    chosen || hovered || led
}

/// The line from edge to edge between two groups of entries.
pub fn rule(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 9.0), Sense::hover());
    rule_at(ui, rect.top() + 4.0);
}

/// A line from edge to edge in the row that starts at `y`.
pub fn rule_at(ui: &Ui, y: f32) {
    let across = span(
        ui,
        Rect::from_min_size(pos2(ui.max_rect().left(), y), Vec2::ZERO),
    );
    let color = Theme::of(ui.ctx()).c.border;
    rule_h(ui.painter(), color, across.x_range(), y);
}

/// The words over a part of a dialog or a menu, muted.
pub fn section(ui: &mut Ui, label: &str) -> Response {
    let muted = Theme::of(ui.ctx()).c.muted;
    let block = Block::wrapped(ui, label, text::GROUP, muted, ui.available_width());
    let shown = text::show(ui, &block);
    super::announce(&shown, Role::Label, label);
    shown
}

/// A few muted words over the [`tall`](Row::tall) rows of a list.
pub fn intro(ui: &mut Ui, words: &str) -> Response {
    words_from(ui, words, Role::Label, SIDE)
}

/// What a menu says that is not to press, [`Role::Status`] where it comes
/// while one looks.
pub fn note(ui: &mut Ui, words: &str, role: Role) -> Response {
    words_from(ui, words, role, ROW_SIDE)
}

fn words_from(ui: &mut Ui, words: &str, role: Role, side: f32) -> Response {
    let muted = Theme::of(ui.ctx()).c.muted;
    let start = ui.cursor().min;
    let room = span(ui, Rect::from_min_size(start, Vec2::ZERO)).width();
    let most = room.max(widest(ui)).min(280.0) - 2.0 * side;
    let block = Block::wrapped(ui, words, text::META, muted, most);
    let size = Vec2::new(block.width() + 2.0 * side, block.height() + 8.0);
    let (rect, response) = ui.allocate_exact_size(size.ceil(), Sense::hover());
    super::announce(&response, role, words);
    block.paint(ui.painter(), rect.min + Vec2::new(side, 4.0));
    response
}

/// Something in a menu that is no row, its edges where the rows' text is.
pub fn inset<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    let margin = egui::Margin::symmetric(ROW_SIDE as i8, 0);
    egui::Frame::NONE
        .inner_margin(margin)
        .show(ui, content)
        .inner
}

/// Rows from edge to edge that scroll in themselves from `most` on.
pub fn list<R>(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    most: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let start = ui.cursor().min;
    let across = span(ui, Rect::from_min_size(start, Vec2::new(0.0, most)));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(across));
    let clip = ui.clip_rect().union(across.with_max_y(start.y));
    child.set_clip_rect(clip.intersect(panel(ui.ctx())).intersect(across));
    let area = egui::ScrollArea::vertical()
        .id_salt(salt)
        .max_height(most)
        .auto_shrink([false, true]);
    let color = Theme::of(ui.ctx()).c.elevated;
    let shown = super::scroll::soft(&mut child, area, color, 0.0, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        content(ui)
    });
    let size = Vec2::new(shown.content_size.x, shown.inner_rect.height());
    ui.allocate_exact_size(size, Sense::hover());
    shown.inner
}

/// What stands before the label of a [`Row`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lead {
    #[default]
    Nothing,
    /// The place of an icon, empty: another entry has one.
    Room,
    Icon(Icon),
    /// A round mark in this colour.
    Dot(Color32),
    /// The caller paints it at the rect of [`Row::lead_rect`].
    Own(f32),
}

impl Lead {
    fn width(self) -> f32 {
        match self {
            Self::Nothing => 0.0,
            Self::Own(size) => size.max(icons::MD),
            _ => icons::MD,
        }
    }
}

/// A row from edge to edge: an entry of a menu, an option of a list, a hit
/// of a search.
#[must_use]
#[derive(Clone, Copy)]
pub struct Row<'a> {
    label: &'a str,
    lead: Lead,
    /// Muted at the right: a shortcut, a place, what holds now.
    note: Option<&'a str>,
    /// Muted behind the label: what it cannot say alone.
    about: Option<&'a str>,
    height: f32,
    side: f32,
    danger: bool,
    disabled: bool,
    /// It has a band: the one that holds, the one whose menu is open.
    chosen: bool,
    /// The list moves the one band in it, also with the pointer.
    led: bool,
    /// Kept free at the right for what the caller paints there.
    end: f32,
    cells: f32,
    /// One of several: a check mark at the right on the one that holds.
    checked: Option<bool>,
    submenu: Option<bool>,
    fold: Option<bool>,
    switch: Option<bool>,
    /// `about` stands under the label also where there is room behind it.
    under: bool,
    role: Role,
    name: Option<&'a str>,
}

impl<'a> Row<'a> {
    /// An entry of a menu.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            lead: Lead::Nothing,
            note: None,
            about: None,
            height: ROW,
            side: ROW_SIDE,
            danger: false,
            disabled: false,
            chosen: false,
            led: false,
            end: 0.0,
            cells: 0.0,
            checked: None,
            submenu: None,
            fold: None,
            switch: None,
            under: false,
            role: Role::MenuItem,
            name: None,
        }
    }

    pub fn icon(self, icon: Icon) -> Self {
        self.lead(Lead::Icon(icon))
    }

    pub fn lead(mut self, lead: Lead) -> Self {
        self.lead = lead;
        self
    }

    /// Muted at the right: a shortcut, a place, what holds now.
    pub fn note(mut self, note: Option<&'a str>) -> Self {
        self.note = note.filter(|note| !note.is_empty());
        self
    }

    /// Muted behind the label, or under it where there is no room.
    pub fn about(mut self, about: Option<&'a str>) -> Self {
        self.about = about.filter(|about| !about.is_empty());
        self
    }

    /// Of a dialog: higher, and as far from the edge as its text.
    pub fn tall(mut self) -> Self {
        self.height = TALL;
        self.side = SIDE;
        self
    }

    /// How far its text is from the edge.
    pub fn side(mut self, side: f32) -> Self {
        self.side = side;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    /// Dimmed and without an answer to the pointer; the arrows still reach it.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A hit of a search, and whether it is the one that Enter takes: no
    /// other has a band, the pointer moves it.
    pub fn hit(mut self, active: bool) -> Self {
        self.role = Role::ListBoxOption;
        self.chosen = active;
        self.led = true;
        self
    }

    /// Keeps `width` free at the right, with the gap before it.
    pub fn end(mut self, width: f32) -> Self {
        self.end = if width > 0.0 { width + GAP } else { 0.0 };
        self
    }

    /// Leaves `width` at the right to entries of their own in the same line.
    pub fn cells(mut self, width: f32) -> Self {
        self.cells = width;
        self
    }

    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    /// Muted under the label.
    pub fn under(mut self, about: Option<&'a str>) -> Self {
        self.under = true;
        self.about(about)
    }

    /// Turned on and off, with the switch at its end.
    pub fn switch(mut self, on: bool) -> Self {
        self.switch = Some(on);
        self.role = Role::MenuItemCheckBox;
        self
    }

    /// One of several, and whether it is the one that holds.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        if self.role == Role::MenuItem {
            self.role = Role::MenuItemRadio;
        }
        self
    }

    /// It opens a menu beside it, and whether that is open.
    pub fn submenu(mut self, open: bool) -> Self {
        self.submenu = Some(open);
        self
    }

    /// What is under it is shown or not.
    pub fn fold(mut self, open: bool) -> Self {
        self.fold = Some(open);
        self.role = Role::DisclosureTriangle;
        self
    }

    /// An entry of a menu that shows others under itself, or not.
    pub fn unfolds(mut self, open: bool) -> Self {
        self.fold = Some(open);
        self
    }

    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    /// The accessible name in place of the label.
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }

    /// Where the label starts, from the row's edge.
    fn inset(&self) -> f32 {
        let lead = self.lead.width();
        self.side + if lead > 0.0 { lead + GAP } else { 0.0 }
    }

    /// What the marks at the right take, with the gap before them.
    fn mark(&self) -> f32 {
        let arrow = self.submenu.is_some() || self.fold.is_some();
        let marks = u8::from(self.checked.is_some()) + u8::from(arrow);
        let switch = self.switch.map_or(0.0, |_| SWITCH.x + GAP);
        f32::from(marks) * (icons::MD + GAP) + switch
    }

    /// How wide it is with all of its words, those under the label too.
    pub fn width(&self, ui: &Ui) -> f32 {
        let wide = |words: &str, style| Block::single(ui, words, style, Color32::WHITE).width();
        let label = wide(self.label, text::UI);
        let about = self.about.map_or(0.0, |about| wide(about, text::META));
        let text = match self.about {
            Some(_) if self.under => label.max(about),
            Some(_) => label + GAP + about,
            None => label,
        };
        let note = self
            .note
            .map_or(0.0, |note| wide(note, text::META) + 2.0 * GAP);
        let around = self.inset() + self.mark() + self.end + self.side + self.cells;
        (around + text + note).ceil()
    }

    /// The square of the lead in the row at `rect`.
    pub fn lead_rect(&self, rect: Rect) -> Rect {
        let size = self.lead.width();
        let center = pos2(rect.left() + self.side + size / 2.0, rect.center().y);
        Rect::from_center_size(center, Vec2::splat(size))
    }

    /// Draws it with an id of its own; the response's rect is the whole row.
    pub fn show(self, ui: &mut Ui) -> Response {
        let id = ui.next_auto_id();
        self.show_as(ui, id)
    }

    /// Draws it as the widget `id`.
    pub fn show_as(self, ui: &mut Ui, id: Id) -> Response {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let style = text::UI;
        let color = match (self.disabled, self.danger) {
            (true, _) => c.subtle,
            (_, true) => c.danger,
            _ => c.text,
        };
        let around = self.inset() + self.mark() + self.end + self.side + self.cells;
        let start = ui.cursor().min;
        let room = span(ui, Rect::from_min_size(start, Vec2::ZERO)).width();
        // While a menu finds its width, all of the text counts.
        let most = room.max(widest(ui)) - around;
        // The label first: the note gets what that leaves, but a few words.
        let whole = Block::single(ui, self.label, style, color).width();
        let left = (most - whole - 2.0 * GAP).max(most * 0.35);
        let note = self
            .note
            .map(|note| text::line(ui, note, text::META, c.muted, left));
        let beside = note.as_ref().map_or(0.0, |note| note.width() + 2.0 * GAP);
        let label = text::line(ui, self.label, style, color, most - beside);
        let mut about = self
            .about
            .map(|about| Block::single(ui, about, text::META, c.muted));
        let behind = |about: &Block| label.width() + GAP + about.width();
        let under = about
            .as_ref()
            .is_some_and(|about| self.under || behind(about) > most - beside);
        if under {
            about = self
                .about
                .map(|about| Block::wrapped(ui, about, text::META, c.muted, room - around));
        }
        let height = match &about {
            Some(about) if under => self.height.max(label.height() + about.height() + 2.0 * 7.0),
            _ => self.height,
        };
        let text = match &about {
            Some(about) if under => label.width().max(about.width()),
            Some(about) => behind(about),
            None => label.width(),
        };
        // As wide as it needs: the menu around it takes the widest.
        // Only the place: a second widget of this ID would take the focus
        // from the row.
        let (_, place) = ui.allocate_space(Vec2::new((around + text + beside).ceil(), height));
        let mut rect = span(ui, place);
        rect.max.x -= self.cells;
        let sense = match self.disabled {
            true => Sense::focusable_noninteractive(),
            false => Sense::click(),
        };
        let response = ui.interact(rect, id, sense);
        let name = self.name.unwrap_or(self.label);
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(self.role, !self.disabled, name);
            info.selected = self
                .checked
                .or(self.switch)
                .or(self.fold.filter(|_| self.role == Role::DisclosureTriangle))
                .or(self.led.then_some(self.chosen));
            info
        });
        let unfolds = self.fold.filter(|_| self.role != Role::DisclosureTriangle);
        if let Some(open) = self.submenu.or(unfolds) {
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_expanded(open));
        }
        if let Some(words) = self.about.or(self.note) {
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_description(words));
        }
        super::popover::focus_first(&response);
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let holds = self.chosen || self.submenu == Some(true);
        let on = if self.led {
            if self.chosen {
                ui.painter().rect_filled(rect, 0.0, c.selected);
            }
            self.chosen
        } else if self.disabled {
            response.has_focus() && band(ui, &response, rect, false)
        } else {
            band(ui, &response, rect, holds)
        };
        let painter = ui.painter();
        let icon_color = match (self.disabled, self.danger, on) {
            (true, ..) => c.subtle,
            (_, true, _) => c.danger,
            (_, _, true) => c.text,
            _ => c.muted,
        };
        let lead = self.lead_rect(rect);
        match self.lead {
            Lead::Icon(icon) => icons::paint_centered(painter, icon, lead, icons::MD, icon_color),
            Lead::Dot(color) => {
                painter.circle_filled(lead.center(), 4.5, color);
            }
            Lead::Nothing | Lead::Room | Lead::Own(_) => {}
        }
        let x = rect.left() + self.inset();
        let mid = rect.center().y;
        let top = match &about {
            Some(about) if under => mid - (label.height() + about.height()) / 2.0,
            _ => mid - label.height() / 2.0,
        };
        label.paint(painter, pos2(x, top));
        match &about {
            Some(about) if under => about.paint(painter, pos2(x, top + label.height())),
            Some(about) => about.paint(
                painter,
                pos2(x + label.width() + GAP, mid - about.height() / 2.0),
            ),
            None => {}
        }
        let end = rect.right() - self.side - self.end;
        if let Some(note) = &note {
            let x = end - self.mark() - note.width();
            note.paint(painter, pos2(x, mid - note.height() / 2.0));
        }
        let mut mark =
            Rect::from_center_size(pos2(end - icons::MD / 2.0, mid), Vec2::splat(icons::MD));
        if self.submenu.is_some() {
            icons::paint_turned(painter, Icon::Chevron, mark.min, icons::MD, icon_color, 3);
        }
        if let Some(open) = self.fold {
            let turn = 2.0 * super::motion::toggled(ui.ctx(), ("float-fold", id), open);
            icons::paint_spun(
                painter,
                Icon::Chevron,
                mark.min,
                icons::MD,
                icon_color,
                turn,
            );
        }
        if self.submenu.is_some() || self.fold.is_some() {
            mark = mark.translate(Vec2::new(-icons::MD - GAP, 0.0));
        }
        if self.checked == Some(true) {
            icons::paint_centered(painter, Icon::Check, mark, icons::MD, c.text);
        }
        if let Some(mut on) = self.switch {
            let at = Rect::from_min_size(pos2(end - SWITCH.x, mid - SWITCH.y / 2.0), SWITCH);
            let mut place = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt(id));
            place.add(super::Switch::new(&mut on).decorative());
        }
        if response.hovered() && !self.disabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response
    }
}

/// How wide the menu around `ui` may get.
fn widest(ui: &Ui) -> f32 {
    ui.data(|d| d.get_temp::<f32>(widest_id())).unwrap_or(0.0)
}

fn widest_id() -> Id {
    Id::unique("gelabber-float-widest")
}

/// Says how wide the menu may get whose content is drawn next.
pub(super) fn set_widest(ctx: &egui::Context, width: f32) -> f32 {
    ctx.data_mut(|d| {
        let last = d.get_temp(widest_id()).unwrap_or(0.0);
        d.insert_temp(widest_id(), width);
        last
    })
}

/// One of several in a dialog: a row from edge to edge, a band and a check
/// mark on the one that holds. `about` stands behind the label, only where
/// that cannot stand alone. True when it was chosen.
pub fn choice(
    ui: &mut Ui,
    label: &str,
    about: Option<&str>,
    checked: bool,
    disabled: bool,
) -> bool {
    let response = Row::new(label)
        .tall()
        .about(about)
        .role(Role::RadioButton)
        .checked(checked)
        .chosen(checked)
        .disabled(disabled)
        .show(ui);
    response.clicked() && !checked && !disabled
}

/// How the cells of a [`strip`] lie in `room`: how many in a line, and how
/// wide each is.
fn cells(widths: &[f32], room: f32) -> (usize, Vec<f32>) {
    let n = widths.len().max(1);
    let widest = widths.iter().copied().fold(0.0, f32::max);
    let equal = room / n as f32;
    if widest <= equal {
        return (n, vec![equal; n]);
    }
    let sum: f32 = widths.iter().sum();
    if sum <= room {
        let more = (room - sum) / n as f32;
        return (n, widths.iter().map(|w| w + more).collect());
    }
    // Lines of the same length: four and four, not six and two.
    let most = ((room / widest).floor() as usize).clamp(1, n);
    let per = n.div_ceil(n.div_ceil(most));
    (per, vec![room / per as f32; n])
}

/// A few short values side by side in one frame; returns the one newly
/// chosen. The arrows move the choice. More than fit go on in a second line.
pub fn strip(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    options: &[&str],
    chosen: Option<usize>,
) -> Option<usize> {
    let options: Vec<_> = options.iter().map(|label| (None, *label)).collect();
    strip_of(ui, id, &options, chosen)
}

/// [`strip`] whose values have an icon before their label.
pub fn strip_of(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    options: &[(Option<Icon>, &str)],
    chosen: Option<usize>,
) -> Option<usize> {
    let on = |i| chosen == Some(i);
    let id = Id::unique(("gelabber-strip", id));
    cells_of(ui, id, options, &on, Cells::One)
}

/// A [`strip`] of which any number can be on; returns the one to turn over.
pub fn several(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    labels: &[&str],
    on: &dyn Fn(usize) -> bool,
) -> Option<usize> {
    let cells: Vec<_> = labels.iter().map(|label| (None, *label)).collect();
    let id = Id::unique(("gelabber-several", id));
    cells_of(ui, id, &cells, on, Cells::Several)
}

/// Buttons joined like a [`strip`]: each does what it says at once. Returns
/// the one pressed.
pub fn actions(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    labels: &[&str],
    disabled: bool,
) -> Option<usize> {
    let cells: Vec<_> = labels.iter().map(|label| (None, *label)).collect();
    let pressed = ui
        .add_enabled_ui(!disabled, |ui| {
            let id = Id::unique(("gelabber-actions", id));
            cells_of(ui, id, &cells, &|_| false, Cells::Act)
        })
        .inner;
    pressed.filter(|_| !disabled)
}

/// What the cells of a strip are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cells {
    /// One of them is chosen: one Tab stop, the arrows move the choice.
    One,
    /// Each is on or off.
    Several,
    /// Each does what it says.
    Act,
}

fn cells_of(
    ui: &mut Ui,
    id: Id,
    options: &[(Option<Icon>, &str)],
    chosen: &dyn Fn(usize) -> bool,
    kind: Cells,
) -> Option<usize> {
    const ICON_GAP: f32 = 6.0;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let blocks: Vec<Block> = options
        .iter()
        .map(|(_, label)| Block::single(ui, label, text::UI, c.text))
        .collect();
    let before = |icon: Option<Icon>| icon.map_or(0.0, |_| icons::MD + ICON_GAP);
    let wide = |i: usize| blocks[i].width() + before(options[i].0);
    let widths: Vec<f32> = (0..options.len()).map(|i| wide(i) + 16.0).collect();
    let (per, widths) = cells(&widths, ui.available_width());
    let lines = options.len().div_ceil(per);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), STRIP * lines as f32 + 2.0),
        Sense::hover(),
    );
    let outer = super::snap(ui.ctx(), rect);
    let radius = theme.radius.sm;
    let mut picked = None;
    let mut focused = None;
    let mut ring = None;
    let none = !(0..options.len()).any(chosen);
    let mut x = outer.left();
    for (i, ((icon, label), block)) in options.iter().zip(&blocks).enumerate() {
        if i % per == 0 {
            x = outer.left();
        }
        let line = (i / per) as f32;
        let end = if (i + 1) % per == 0 {
            outer.right()
        } else {
            x + widths[i]
        };
        let top = outer.top() + 1.0 + STRIP * line;
        let cell = super::snap(
            ui.ctx(),
            Rect::from_min_max(pos2(x, top), pos2(end, top + STRIP)),
        );
        x = end;
        let on = chosen(i);
        let stop =
            kind != Cells::One || on || none && i == 0 || ui.memory(|m| m.has_focus(id.with(i)));
        let sense = if stop { Sense::click() } else { Sense::CLICK };
        let response = ui.interact(cell, id.with(i), sense);
        super::popover::focus_first(&response);
        response.widget_info(|| match kind {
            Cells::One => egui::WidgetInfo::selected(Role::RadioButton, true, on, *label),
            Cells::Several => egui::WidgetInfo::selected(Role::Button, true, on, *label),
            Cells::Act => egui::WidgetInfo::labeled(Role::Button, ui.is_enabled(), *label),
        });
        if response.clicked() {
            picked = Some(i);
        }
        if response.has_focus() {
            focused = Some(i);
            if keyboard_focus(ui.ctx()) {
                ring = Some(cell);
            }
        }
        let first = i % per == 0;
        if on || response.hovered() {
            let r = |at: bool| if at { (radius - 1.0).max(0.0) as u8 } else { 0 };
            let last = (i + 1) % per == 0 || i + 1 == options.len() && lines == 1;
            let (upper, lower) = (line == 0.0, line as usize + 1 == lines);
            let rounded = egui::CornerRadius {
                nw: r(first && upper),
                sw: r(first && lower),
                ne: r(last && upper),
                se: r(last && lower),
            };
            let inside = cell.intersect(outer.shrink(1.0));
            ui.painter().rect_filled(inside, rounded, c.selected);
        }
        if !first {
            hairline_v(ui.painter(), &theme, cell.left(), cell.y_range());
        }
        let left = cell.center().x - wide(i) / 2.0;
        if let Some(icon) = *icon {
            let ink = if on || response.hovered() {
                c.text
            } else {
                c.muted
            };
            let at = pos2(left, cell.center().y - icons::MD / 2.0);
            icons::paint(ui.painter(), icon, at, icons::MD, ink);
        }
        let at = pos2(left + before(*icon), cell.center().y - block.height() / 2.0);
        block.paint(ui.painter(), at);
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    for line in 1..lines {
        let y = outer.top() + 1.0 + STRIP * line as f32;
        rule_h(ui.painter(), c.border, outer.x_range(), y);
    }
    ui.painter().rect_stroke(
        outer,
        corner(radius),
        super::line(ui.ctx(), c.rim),
        egui::StrokeKind::Inside,
    );
    if let Some(cell) = ring {
        focus_ring_inset(ui.painter(), cell.expand(2.0), radius, &theme);
    }
    if let Some(i) = focused.filter(|_| kind == Cells::One) {
        let step = arrowed(ui, id.with(i), i, options.len());
        if let Some(next) = step {
            ui.memory_mut(|m| m.request_focus(id.with(next)));
            picked = Some(next);
        }
    }
    picked.filter(|i| kind != Cells::One || !chosen(*i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strip_fills_its_line_and_goes_on_in_a_second() {
        let (per, widths) = cells(&[50.0, 50.0, 70.0, 50.0], 368.0);
        assert_eq!((per, widths), (4, vec![92.0; 4]));
        // One long word: the others give way.
        let (per, widths) = cells(&[30.0, 30.0, 200.0], 300.0);
        assert_eq!(per, 3);
        assert!((widths.iter().sum::<f32>() - 300.0).abs() < 0.01);
        assert!(widths[2] > 200.0);
        let (per, widths) = cells(&[100.0; 6], 300.0);
        assert_eq!((per, widths[0]), (3, 100.0));
        assert_eq!(cells(&[500.0, 10.0], 300.0).0, 1);
    }

    /// The pointer takes nothing from a disabled entry, and the arrows still
    /// reach it.
    #[test]
    fn a_disabled_entry_takes_the_focus_but_no_click() {
        use egui_kittest::kittest::Queryable as _;
        let mut h = egui_kittest::Harness::builder()
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
            })
            .build_ui_state(
                |ui, picked: &mut Vec<&str>| {
                    for (label, off) in [("Anpinnen", false), ("Umbenennen", true)] {
                        if Row::new(label).disabled(off).show(ui).clicked() {
                            picked.push(label);
                        }
                    }
                },
                Vec::new(),
            );
        for label in ["Umbenennen", "Anpinnen"] {
            h.get_by_label(label).click();
            h.run_steps(2);
        }
        assert_eq!(*h.state(), ["Anpinnen"]);
        h.get_by_label("Umbenennen").focus();
        h.run_steps(2);
        assert!(h.get_by_label("Umbenennen").is_focused());
    }
}
