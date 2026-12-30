//! What the voice page's header and its lower edge are made of: the
//! header's buttons, "Ansicht" with its menu, "Beitreten", and the line
//! that says what the stage leaves out.

use egui::{Color32, Id, Rect, Response, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;

use crate::icons::{self, Icon};
use crate::screens::settings::prefs;
use crate::screens::shell::common::{self, paint_mid};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::{eased, eased_fill, focus_ring, keyboard_focus, snap};

/// How wide [`join_button`] is where `room` is free: rather than be cut it
/// goes without its picture.
pub fn join_width(ui: &Ui, label: &str, room: f32) -> f32 {
    let style = text::BODY.weight(600.0);
    let label = Block::single(ui, label, style, Color32::PLACEHOLDER);
    let whole = icons::LG + 8.0 + label.width() + 42.0;
    if whole > room {
        return room.min(label.width() + 24.0).floor();
    }
    whole.max(180.0).min(room)
}

/// The page's main button, with the speaker before its word where it fits.
pub fn join_button(ui: &mut Ui, theme: &Theme, rect: Rect, label: &str, id: Id) -> Response {
    let c = theme.c;
    let style = text::BODY.weight(600.0);
    let block = common::line(ui, label, style, c.accent_ink, rect.width() - 16.0);
    let icon = icons::LG + 8.0;
    let icon = if icon + block.width() + 24.0 < rect.width() {
        icon
    } else {
        0.0
    };
    let response = common::click(ui, rect, id);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let rest = theme.accent_fill();
    let fill = eased_fill(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        rest,
        rest.map(|c| crate::theme::brightness(c, 1.07)),
    );
    let pressed = response.is_pointer_button_down_on();
    let scale = ui.ctx().animate_value_with_time(
        response.id.with("press"),
        if pressed {
            crate::theme::motion::press_scale(ui.ctx())
        } else {
            1.0
        },
        crate::theme::motion::time(ui.ctx(), crate::theme::motion::FEEDBACK),
    );
    let shown = snap(
        ui.ctx(),
        Rect::from_center_size(rect.center(), rect.size() * scale),
    );
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(ui.painter(), shown, theme.radius.sm, theme);
    }
    fill.paint(
        ui.painter(),
        shown,
        corner(theme.radius.sm),
        egui::Stroke::NONE,
    );
    let x = rect.center().x - (icon + block.width()) / 2.0;
    if icon > 0.0 {
        let at = pos2(x, rect.center().y - icons::LG / 2.0);
        icons::paint(ui.painter(), Icon::Speaker, at, icons::LG, c.accent_ink);
    }
    paint_mid(ui.painter(), &block, x + icon, rect.center().y);
    response
}

/// A ghost sm button with its label at the start (`justify-content:
/// flex-start`): 32 high, padding 0 12, `left` its left edge.
pub fn ghost_row(ui: &mut Ui, label: &str, left: f32, width: f32) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let top = ui.cursor().min.y;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, 32.0));
    ui.allocate_exact_size(
        vec2(ui.available_width().max(1.0), 32.0),
        egui::Sense::hover(),
    );
    let response = common::click(ui, rect, Id::unique(("gelabber-ghost-row", label)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        Color32::TRANSPARENT,
        c.hover,
    );
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), fill);
    let block = Block::single(ui, label, text::UI, c.text);
    paint_mid(ui.painter(), &block, rect.left() + 12.0, rect.center().y);
    response
}

/// The height of a header button; without its word it is as wide.
const HEADER_BUTTON: f32 = 32.0;

/// How wide [`header_button`] is with `word`.
pub fn header_button_width(ui: &Ui, word: Option<&str>) -> f32 {
    word.map_or(HEADER_BUTTON, |word| {
        let word = Block::single(ui, word, text::UI, Color32::PLACEHOLDER);
        8.0 + icons::MD + 6.0 + word.width() + 10.0
    })
}

/// A button of the header that ends at `right`: the icon, and its word
/// where the line has room for it. The caller names it.
pub fn header_button(
    ui: &Ui,
    id: Id,
    right: f32,
    center_y: f32,
    icon: Icon,
    word: Option<&str>,
    on: bool,
) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = header_button_width(ui, word);
    let rect = Rect::from_min_size(
        pos2(right - width, center_y - HEADER_BUTTON / 2.0),
        vec2(width, HEADER_BUTTON),
    );
    let response = common::click(ui, rect, id);
    let lit = on || response.hovered();
    let from = Color32::TRANSPARENT;
    let fill = eased(ui.ctx(), id.with("fill"), lit, from, c.hover);
    let ink = if lit { c.text } else { c.muted };
    let painter = ui.painter();
    painter.rect_filled(rect, corner(theme.radius.sm), fill);
    if let Some(word) = word {
        let at = pos2(rect.left() + 8.0, center_y - icons::MD / 2.0);
        icons::paint(painter, icon, at, icons::MD, ink);
        let word = Block::single(ui, word, text::UI, ink);
        paint_mid(painter, &word, at.x + icons::MD + 6.0, center_y);
    } else {
        icons::paint_centered(painter, icon, rect, icons::MD, ink);
    }
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    response
}

/// What "Ansicht" offers for the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewChoice {
    /// The whole stage in full screen.
    Fullscreen,
    /// "Alle gleich groß".
    Even,
    /// The people around the table (GEL-205).
    Room,
}

/// An entry of the menu.
#[derive(Clone, Copy, PartialEq)]
enum Entry {
    /// Closes the menu and does its part; checked while it is so.
    Choice(ViewChoice, bool),
    /// What the stage leaves out on this device (GEL-180): a switch, and
    /// the menu stays open to see what it does.
    Switch(Leaves),
}

#[derive(Clone, Copy, PartialEq)]
enum Leaves {
    OwnPicture,
    PeopleWithoutPicture,
}

impl Leaves {
    fn label(self) -> &'static str {
        match self {
            Self::OwnPicture => texts::room_hide_own_picture(),
            Self::PeopleWithoutPicture => texts::room_only_with_picture(),
        }
    }

    fn of(self, prefs: &mut prefs::Prefs) -> &mut bool {
        match self {
            Self::OwnPicture => &mut prefs.hide_own_picture,
            Self::PeopleWithoutPicture => &mut prefs.only_with_picture,
        }
    }
}

fn view_menu_id() -> Id {
    Id::unique("gelabber-stage-view-menu")
}

/// "Ansicht", where the focus comes back after its menu and after the full
/// screen.
pub fn view_menu_button_id() -> Id {
    view_menu_id().with("button")
}

/// Whether the view menu is open: it was drawn open in this pass or the
/// one before. A menu the header stopped drawing (full screen, a wider
/// window) is closed, and does not come back by itself.
fn view_menu_open(ctx: &egui::Context) -> bool {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<u64>(view_menu_id()))
        .is_some_and(|seen| seen + 1 >= frame)
}

fn set_view_menu(ctx: &egui::Context, open: bool) {
    let id = view_menu_id();
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        if open {
            d.insert_temp(id, frame);
        } else {
            d.remove::<u64>(id);
        }
    });
}

/// "Ansicht" ending at `right`, with its menu: `choices` and whether each is
/// on, then what the stage leaves out. Returns the choice once made; it, Esc
/// or a press outside closes the menu, and the first two give the focus back
/// to the button. ↑ ↓ Home End walk the entries.
pub fn view_button(
    ui: &mut Ui,
    right: f32,
    center_y: f32,
    word: bool,
    choices: &[(ViewChoice, bool)],
) -> (Rect, Option<ViewChoice>) {
    let label = texts::room_view_label();
    let mut open = view_menu_open(ui.ctx());
    let word = word.then_some(label);
    let id = view_menu_button_id();
    let button = header_button(ui, id, right, center_y, Icon::Grid, word, open);
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if word.is_none() {
        let side = crate::widgets::tooltip::Side::Below;
        crate::widgets::tooltip::Tooltip::new(label).on_hover(&button, side);
    }
    if button.clicked() {
        open = !open;
        set_view_menu(ui.ctx(), open);
    }
    ui.ctx().accesskit_node_builder(id, |n| {
        n.set_has_popup(egui::accesskit::HasPopup::Menu);
        n.set_expanded(open);
    });
    let rect = button.rect;
    if !open {
        return (rect, None);
    }
    (rect, view_menu(ui, rect, choices))
}

fn view_menu(ui: &mut Ui, anchor: Rect, choices: &[(ViewChoice, bool)]) -> Option<ViewChoice> {
    let ctx = ui.ctx().clone();
    const WIDTH: f32 = 272.0;
    let entries = choices
        .iter()
        .map(|(choice, on)| Entry::Choice(*choice, *on));
    let switches = [Leaves::OwnPicture, Leaves::PeopleWithoutPicture].map(Entry::Switch);
    let entries: Vec<Entry> = entries.chain(switches).collect();
    let last = entries.len() - 1;
    let shown = crate::widgets::popover::Popover::new("voice-stage-view-menu", anchor)
        .padding(8.0)
        .align_end()
        .min_width(WIDTH)
        .show(&ctx, |ui| {
            let c = Theme::of(ui.ctx()).c;
            let width = WIDTH - 18.0;
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut chosen = None;
            for (i, entry) in entries.iter().enumerate() {
                if i == choices.len() && i > 0 {
                    let at = ui.cursor().min;
                    let y = at.y + 4.0;
                    crate::widgets::rule_h(ui.painter(), c.border, at.x..=at.x + width, y);
                    ui.add_space(9.0);
                }
                let response = view_entry(ui, *entry, i, width);
                if i == 0 {
                    crate::widgets::popover::focus_first(&response);
                }
                if response.clicked() {
                    match entry {
                        Entry::Choice(choice, _) => chosen = Some(*choice),
                        Entry::Switch(leaves) => prefs::update(ui.ctx(), |p| {
                            let on = leaves.of(p);
                            *on = !*on;
                        }),
                    }
                }
                walk(ui, &response, i, last);
            }
            chosen
        });
    set_view_menu(&ctx, shown == Some(None));
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if matches!(shown, Some(Some(_))) || shown.is_none() && esc {
        ctx.memory_mut(|m| m.request_focus(view_menu_button_id()));
    }
    shown.flatten()
}

/// One row of the menu: its icon, its name and at the end a check or the
/// switch.
fn view_entry(ui: &mut Ui, entry: Entry, index: usize, width: f32) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (icon, name, role, on) = match entry {
        Entry::Choice(ViewChoice::Fullscreen, _) => (
            Some(Icon::Expand),
            texts::tile_fullscreen(),
            egui::Role::MenuItem,
            false,
        ),
        Entry::Choice(ViewChoice::Even, on) => (
            Some(Icon::Grid),
            texts::room_view_even(),
            egui::Role::MenuItemCheckBox,
            on,
        ),
        Entry::Choice(ViewChoice::Room, on) => (
            Some(Icon::Room),
            texts::room_view_room(),
            egui::Role::MenuItemCheckBox,
            on,
        ),
        Entry::Switch(leaves) => (
            None,
            leaves.label(),
            egui::Role::MenuItemCheckBox,
            *leaves.of(&mut prefs::get(ui.ctx())),
        ),
    };
    let (row, _) = ui.allocate_exact_size(vec2(width, 36.0), egui::Sense::hover());
    let id = view_menu_id().with(("entry", index));
    let response = ui.interact(row, id, egui::Sense::click());
    response.widget_info(|| {
        if role == egui::Role::MenuItem {
            egui::WidgetInfo::labeled(role, true, name)
        } else {
            egui::WidgetInfo::selected(role, true, on, name)
        }
    });
    if response.hovered() || (response.has_focus() && keyboard_focus(ui.ctx())) {
        let radius = corner(theme.radius.sm);
        ui.painter().rect_filled(row, radius, c.hover);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cy = row.center().y;
    let left = row.left() + 10.0;
    let mark = |x: f32| pos2(x, cy - icons::MD / 2.0);
    if let Some(icon) = icon {
        icons::paint(ui.painter(), icon, mark(left), icons::MD, c.muted);
    }
    let block = Block::single(ui, name, text::UI, c.text);
    paint_mid(ui.painter(), &block, left + icons::MD + 10.0, cy);
    let right = row.right() - 10.0;
    match entry {
        Entry::Switch(_) => {
            let min = pos2(right - 32.0, cy - 9.0);
            let track = Rect::from_min_size(min, vec2(32.0, 18.0));
            switch_track(ui, track, response.id, on);
        }
        Entry::Choice(ViewChoice::Fullscreen, _) => {
            let key = Block::single(ui, "F", text::META, c.muted);
            paint_mid(ui.painter(), &key, right - key.width(), cy);
        }
        Entry::Choice(..) if on => {
            let at = mark(right - icons::MD);
            icons::paint(ui.painter(), Icon::Check, at, icons::MD, c.text);
        }
        Entry::Choice(..) => {}
    }
    response
}

/// The menu's own arrows, not egui's move to the nearest widget.
fn walk(ui: &Ui, response: &Response, index: usize, last: usize) {
    if !response.has_focus() {
        return;
    }
    let arrows = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
    let key = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    let to = if key(egui::Key::ArrowDown) {
        if index == last { 0 } else { index + 1 }
    } else if key(egui::Key::ArrowUp) {
        index.checked_sub(1).unwrap_or(last)
    } else if key(egui::Key::Home) {
        0
    } else if key(egui::Key::End) {
        last
    } else {
        return;
    };
    ui.memory_mut(|m| m.request_focus(view_menu_id().with(("entry", to))));
    crate::widgets::set_keyboard_focus(ui.ctx(), true);
}

/// `.voice-menu-switch-track`: the small switch at a menu entry's end; the
/// entry is the control.
fn switch_track(ui: &Ui, rect: Rect, id: Id, on: bool) {
    let c = Theme::of(ui.ctx()).c;
    let t = ui.ctx().animate_bool_with_time(
        id.with("track"),
        on,
        crate::theme::motion::time(ui.ctx(), crate::theme::motion::FEEDBACK),
    );
    let mix = |from, to| crate::widgets::lerp(from, to, t);
    ui.painter().rect(
        rect,
        corner(rect.height() / 2.0),
        mix(c.surface, c.accent),
        Stroke::new(1.0, mix(c.border_strong, c.accent)),
        StrokeKind::Inside,
    );
    let knob = pos2(
        rect.left() + 1.0 + 2.0 + 6.0 + 14.0 * t,
        rect.top() + 1.0 + 2.0 + 6.0,
    );
    ui.painter()
        .circle_filled(knob, 6.0, mix(c.muted, c.accent_ink));
}

/// What the stage leaves out (GEL-180), in one line: that the own camera
/// sends while its picture is hidden, and how many people without a picture
/// are.
pub struct LeftOut {
    camera_on: Option<Block>,
    people: Option<Block>,
}

impl LeftOut {
    /// `None` with nothing left out.
    pub fn new(ui: &Ui, own_picture: bool, people: usize) -> Option<Self> {
        if !own_picture && people == 0 {
            return None;
        }
        let c = Theme::of(ui.ctx()).c;
        let count = texts::room_people_hidden(people as u64);
        let camera = texts::room_camera_on();
        Some(Self {
            camera_on: own_picture
                .then(|| Block::single(ui, camera, text::META.weight(600.0), c.accent_text)),
            people: (people > 0).then(|| Block::single(ui, &count, text::META, c.muted)),
        })
    }

    pub fn height(&self) -> f32 {
        text::META.line_px() + 4.0
    }

    /// The line in the middle of `area`'s foot.
    pub fn paint(&self, ui: &Ui, area: Rect) {
        let theme = Theme::of(ui.ctx());
        let gap = 10.0;
        let camera_w = |label: &Block| 8.0 + icons::SM + 6.0 + label.width() + 8.0;
        let widths = [
            self.camera_on.as_ref().map(camera_w),
            self.people.as_ref().map(Block::width),
        ];
        let parts = widths.iter().flatten().count() as f32;
        let width: f32 = widths.iter().flatten().sum::<f32>() + gap * (parts - 1.0);
        let mut x = area.center().x - width / 2.0;
        let cy = area.bottom() - self.height() / 2.0;
        if let Some(label) = &self.camera_on {
            let min = pos2(x, cy - self.height() / 2.0);
            let rect = Rect::from_min_size(min, vec2(camera_w(label), self.height()));
            let round = corner(theme.radius.full);
            ui.painter().rect_filled(rect, round, theme.c.selected);
            let at = pos2(x + 8.0, cy - icons::SM / 2.0);
            let ink = theme.c.accent_text;
            icons::paint(ui.painter(), Icon::Camera, at, icons::SM, ink);
            paint_mid(ui.painter(), label, at.x + icons::SM + 6.0, cy);
            let id = Id::unique("gelabber-stage-camera-on");
            let mark = ui.interact(rect, id, egui::Sense::hover());
            crate::widgets::announce(&mark, egui::Role::Label, texts::room_camera_on());
            mark.on_hover_text(texts::room_own_camera_on_hint());
            x = rect.right() + gap;
        }
        if let Some(count) = &self.people {
            paint_mid(ui.painter(), count, x, cy);
            let min = pos2(x, cy - count.height() / 2.0);
            let rect = Rect::from_min_size(min, count.size());
            let id = Id::unique("gelabber-stage-people-hidden");
            let said = ui.interact(rect, id, egui::Sense::hover());
            crate::widgets::announce(&said, egui::Role::Label, &count.visible_text());
        }
    }
}
