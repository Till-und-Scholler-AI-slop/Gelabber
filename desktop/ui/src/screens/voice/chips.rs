//! The room's buttons and chips (room.css, ui.css): "Beitreten" and its
//! secondary buttons, the stage bar's view switch, Kino button and menu
//! (which holds the views too in a narrow header), and Kino's exit and
//! label chips.

use egui::{Color32, Id, Rect, Response, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;

use super::look::pill;
use super::stage::{StageView, View};
use crate::icons::{self, Icon};
use crate::screens::settings::prefs;
use crate::screens::shell::common::{self, paint_mid};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{IconButton, eased, eased_fill, focus_ring, keyboard_focus, snap};

/// The primary lg join button (`.voice-room-join`): min-width 180,
/// `SpeakerIcon 20` + label, at the left of `row`.
pub fn join_button(ui: &mut Ui, theme: &Theme, row: Rect, label: &str, id: Id) -> Response {
    let c = theme.c;
    let style = text::UI.size(14.0).weight(600.0);
    let block = Block::single(ui, label, style, c.accent_ink);
    let content = 20.0 + 8.0 + block.width();
    let width = (content + 40.0 + 2.0).max(180.0);
    let rect = Rect::from_min_size(row.min, Vec2::new(width, 44.0));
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
    let x = rect.center().x - content / 2.0;
    icons::paint(
        ui.painter(),
        Icon::Speaker,
        pos2(x, rect.center().y - 10.0),
        20.0,
        c.accent_ink,
    );
    paint_mid(ui.painter(), &block, x + 28.0, rect.center().y);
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

/// The views the header offers: the current one, and the two to choose
/// from.
#[derive(Clone, Copy, Debug)]
pub struct Views {
    pub current: StageView,
    pub offered: [StageView; 2],
}

/// The view switch (`ChipGroup "Ansicht"`): the offered views in one 36px
/// frame; returns the choice when it changed. `right` is its right edge.
pub fn view_switch(
    ui: &mut Ui,
    right: f32,
    center_y: f32,
    views: Views,
) -> (Rect, Option<StageView>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let view = views.current;
    let options = views.offered.map(|v| {
        let (icon, label) = view_look(v);
        (v, icon, label)
    });
    let widths: Vec<(f32, Block, Block)> = options
        .iter()
        .map(|(v, _, label)| {
            let on = *v == view;
            let a = Block::single(ui, label, text::UI, if on { c.text } else { c.muted });
            let b = Block::single(ui, label, text::UI, c.text);
            (10.0 + 15.0 + 6.0 + a.width() + 10.0, a, b)
        })
        .collect();
    let inner: f32 = widths.iter().map(|w| w.0).sum::<f32>() + 2.0;
    let frame = Rect::from_min_size(
        pos2(right - inner - 8.0, center_y - 18.0),
        vec2(inner + 8.0, 36.0),
    );
    ui.painter().rect(
        frame,
        corner(theme.radius.sm),
        c.panel,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let mut x = frame.left() + 4.0;
    let mut chosen = None;
    let id = Id::unique("gelabber-stage-views");
    for (i, ((v, icon, label), (w, block, hover_block))) in options.iter().zip(widths).enumerate() {
        let rect = Rect::from_min_size(pos2(x, center_y - 14.0), vec2(w, 28.0));
        x += w + 2.0;
        let on = *v == view;
        let response = common::click(ui, rect, id.with(i));
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *label));
        if on {
            ui.painter().rect(
                rect,
                corner(theme.radius.sm),
                c.surface,
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, corner(theme.radius.sm), c.hover);
        }
        let lit = on || response.hovered();
        let color = if lit { c.text } else { c.muted };
        icons::paint(
            ui.painter(),
            *icon,
            pos2(rect.left() + 10.0, center_y - 7.5),
            15.0,
            color,
        );
        let shown = if lit { &hover_block } else { &block };
        paint_mid(
            ui.painter(),
            shown,
            rect.left() + 10.0 + 15.0 + 6.0,
            center_y,
        );
        if response.has_focus() && keyboard_focus(ui.ctx()) {
            focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
        }
        if response.clicked() && !on {
            chosen = Some(*v);
        }
        if response.has_focus() {
            let step = ui.input(|i| {
                i.key_pressed(egui::Key::ArrowLeft)
                    || i.key_pressed(egui::Key::ArrowRight)
                    || i.key_pressed(egui::Key::ArrowUp)
                    || i.key_pressed(egui::Key::ArrowDown)
            });
            if step {
                let other = 1 - i;
                ui.memory_mut(|m| m.request_focus(id.with(other)));
                chosen = Some(options[other].0);
            }
        }
    }
    (frame, chosen)
}

/// The Kino button, tooltip "Kino (K)". `right` is its right edge.
pub fn kino_button(ui: &mut Ui, right: f32, center_y: f32) -> (Rect, bool) {
    let label = texts::room_cinema();
    let response = header_button(ui, right, center_y, kino_button_id(), Icon::Theater, label);
    let response = response.on_hover_text(texts::room_cinema_title());
    (response.rect, response.clicked())
}

/// "Leute holen" (GEL-202); in a `compact` header its icon alone. `right`
/// is its right edge.
pub fn ring_button(ui: &mut Ui, right: f32, center_y: f32, compact: bool) -> (Rect, bool) {
    let label = texts::ring_open();
    if compact {
        let at = Rect::from_min_size(pos2(right - 32.0, center_y - 16.0), Vec2::splat(32.0));
        let button = IconButton::new(Icon::Users, label)
            .size(32.0)
            .icon_size(18.0)
            .at(at);
        return (at, ui.add(button).clicked());
    }
    let id = Id::unique("gelabber-ring-open");
    let response = header_button(ui, right, center_y, id, Icon::Users, label);
    (response.rect, response.clicked())
}

/// A header button with its label (`.voice-stage-kino`): 34 high, a 15px
/// icon before it.
fn header_button(
    ui: &mut Ui,
    right: f32,
    center_y: f32,
    id: Id,
    icon: Icon,
    name: &str,
) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = Block::single(ui, name, text::UI, c.text);
    let w = 12.0 + 15.0 + 6.0 + label.width() + 12.0 + 2.0;
    let rect = Rect::from_min_size(pos2(right - w, center_y - 17.0), vec2(w, 34.0));
    let response = common::click(ui, rect, id);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let fill = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        Color32::TRANSPARENT,
        c.hover,
    );
    ui.painter().rect(
        rect,
        corner(theme.radius.sm),
        fill,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    icons::paint(
        ui.painter(),
        icon,
        pos2(rect.left() + 13.0, center_y - 7.5),
        15.0,
        c.text,
    );
    paint_mid(
        ui.painter(),
        &label,
        rect.left() + 13.0 + 15.0 + 6.0,
        center_y,
    );
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    response
}

/// What the stage's menu chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewChoice {
    View(StageView),
    Kino,
    Fullscreen,
}

/// The views as entries of the stage's menu, where the header has no room
/// for them as buttons (GEL-512).
#[derive(Clone, Copy, Debug)]
pub struct MenuViews {
    pub views: Views,
    pub kino: bool,
}

/// An entry of the stage's menu.
#[derive(Clone, Copy, PartialEq)]
enum Entry {
    /// Closes the menu and does its part.
    Choice(ViewChoice),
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

/// Kino's way out.
pub fn kino_exit_id() -> Id {
    Id::unique("gelabber-kino-exit")
}

/// The Kino button's id, where the focus comes back after Kino.
pub fn kino_button_id() -> Id {
    Id::unique("gelabber-stage-kino")
}

fn view_menu_id() -> Id {
    Id::unique("gelabber-stage-view-menu")
}

/// The view menu's button's id, where the focus comes back after the menu
/// and after Kino.
pub fn view_menu_button_id() -> Id {
    view_menu_id().with("button")
}

/// Whether the view menu is open: it was drawn open in this pass or the
/// one before. A menu the header stopped drawing (Kino, the chat closed,
/// a wider window) is closed, and does not come back by itself.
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

/// The view's icon and name.
fn view_look(view: StageView) -> (Icon, &'static str) {
    match view {
        StageView::Pictures(View::Raster) => (Icon::Grid, texts::room_view_grid()),
        StageView::Pictures(View::Fokus) => (Icon::Focus, texts::room_view_focus()),
        StageView::Raum => (Icon::Room, texts::room_view_room()),
    }
}

/// The stage's menu button (`StageViewMenu`), which opens [`view_menu`]:
/// "…", or in a header 640 wide or less, with `view`, one button with the
/// Kino button's look that names the current view, `ChevronIcon 12` after
/// it (GEL-512). `right` is its right edge.
pub fn view_menu_button(ui: &mut Ui, right: f32, center_y: f32, view: Option<StageView>) -> Rect {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let named = view.map(|view| {
        let (icon, name) = view_look(view);
        (icon, name, Block::single(ui, name, text::UI, c.text))
    });
    let w = match &named {
        Some((_, _, label)) => 12.0 + 15.0 + 6.0 + label.width() + 6.0 + 12.0 + 12.0 + 2.0,
        None => 8.0 + 16.0 + 8.0 + 2.0,
    };
    let rect = Rect::from_min_size(pos2(right - w, center_y - 17.0), vec2(w, 34.0));
    let response = common::click(ui, rect, view_menu_button_id());
    let open = view_menu_open(ui.ctx());
    let (said, title) = match &named {
        Some((_, name, _)) => (texts::room_view_menu(name), texts::room_view_label()),
        None => (
            texts::room_stage_options().to_owned(),
            texts::room_stage_options(),
        ),
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
    let response = response.on_hover_text(title);
    let fill = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() || open,
        Color32::TRANSPARENT,
        c.hover,
    );
    ui.painter().rect(
        rect,
        corner(theme.radius.sm),
        fill,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    if let Some((icon, _, label)) = &named {
        icons::paint(
            ui.painter(),
            *icon,
            pos2(rect.left() + 13.0, center_y - 7.5),
            15.0,
            c.text,
        );
        let x = rect.left() + 13.0 + 15.0 + 6.0;
        paint_mid(ui.painter(), label, x, center_y);
        icons::paint(
            ui.painter(),
            Icon::Chevron,
            pos2(x + label.width() + 6.0, center_y - 6.0),
            12.0,
            c.muted,
        );
    } else {
        icons::paint_centered(ui.painter(), Icon::More, rect, 16.0, c.text);
    }
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    let open = if response.clicked() { !open } else { open };
    if response.clicked() {
        set_view_menu(ui.ctx(), open);
    }
    // `aria-haspopup="menu"` and `aria-expanded`, as on the web.
    ui.ctx().accesskit_node_builder(response.id, |n| {
        n.set_has_popup(egui::accesskit::HasPopup::Menu);
        n.set_expanded(open);
    });
    rect
}

/// The stage's menu under its button (`anchor`): with `views` the offered
/// ones as radio entries, the current one checked at the end, and "Kino"
/// with its key; "Bühne im Vollbild" with `fullscreen`; then, under a rule,
/// the switches of what the stage leaves out. Returns the choice once made;
/// a choice, Esc or a press outside closes it, and a choice or Esc gives
/// the focus back to the button. ↑ ↓ Home End walk the entries.
pub fn view_menu(
    ui: &mut Ui,
    anchor: Rect,
    views: Option<MenuViews>,
    fullscreen: bool,
) -> Option<ViewChoice> {
    let ctx = ui.ctx().clone();
    let id = view_menu_id();
    if !view_menu_open(&ctx) {
        return None;
    }
    const WIDTH: f32 = 272.0;
    let shown = crate::widgets::popover::Popover::new("voice-stage-view-menu", anchor)
        .align_end()
        .min_width(WIDTH)
        .show(&ctx, |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            let width = WIDTH - 18.0;
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut chosen = None;
            let mut entries = Vec::new();
            if let Some(views) = views {
                entries.extend(views.views.offered.map(ViewChoice::View));
                entries.extend(views.kino.then_some(ViewChoice::Kino));
            }
            entries.extend(fullscreen.then_some(ViewChoice::Fullscreen));
            let mut entries: Vec<Entry> = entries.into_iter().map(Entry::Choice).collect();
            let rule = (!entries.is_empty()).then_some(entries.len());
            entries.extend([Leaves::OwnPicture, Leaves::PeopleWithoutPicture].map(Entry::Switch));
            let last = entries.len() - 1;
            for (i, entry) in entries.into_iter().enumerate() {
                if rule == Some(i) {
                    let y = ui.cursor().min.y + 4.0;
                    let x = ui.cursor().min.x;
                    crate::widgets::rule_h(ui.painter(), c.border, x..=x + width, y);
                    ui.add_space(4.0 + 1.0 + 4.0 + 2.0);
                }
                let (icon, name) = match entry {
                    Entry::Choice(ViewChoice::View(v)) => {
                        let (icon, name) = view_look(v);
                        (Some(icon), name)
                    }
                    Entry::Choice(ViewChoice::Kino) => (Some(Icon::Theater), texts::room_cinema()),
                    Entry::Choice(ViewChoice::Fullscreen) => {
                        (Some(Icon::Expand), texts::room_stage_fullscreen())
                    }
                    Entry::Switch(leaves) => (None, leaves.label()),
                };
                let (row, _) = ui.allocate_exact_size(vec2(width, 36.0), egui::Sense::hover());
                let response = ui.interact(row, id.with(("entry", i)), egui::Sense::click());
                if response.clicked() {
                    match entry {
                        Entry::Choice(choice) => chosen = Some(choice),
                        Entry::Switch(leaves) => prefs::update(ui.ctx(), |p| {
                            let on = leaves.of(p);
                            *on = !*on;
                        }),
                    }
                }
                let checked = match entry {
                    Entry::Choice(ViewChoice::View(v)) => {
                        views.is_some_and(|views| views.views.current == v)
                    }
                    Entry::Choice(_) => false,
                    Entry::Switch(leaves) => *leaves.of(&mut prefs::get(ui.ctx())),
                };
                let role = match entry {
                    Entry::Choice(ViewChoice::View(_)) => egui::Role::MenuItemRadio,
                    Entry::Choice(_) => egui::Role::MenuItem,
                    Entry::Switch(_) => egui::Role::MenuItemCheckBox,
                };
                response.widget_info(|| {
                    if role == egui::Role::MenuItem {
                        egui::WidgetInfo::labeled(role, true, name)
                    } else {
                        egui::WidgetInfo::selected(role, true, checked, name)
                    }
                });
                if i == 0 {
                    crate::widgets::popover::focus_first(&response);
                }
                if response.hovered() || (response.has_focus() && keyboard_focus(ui.ctx())) {
                    ui.painter()
                        .rect_filled(row, corner(theme.radius.sm), c.hover);
                }
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let cy = row.center().y;
                if let Some(icon) = icon {
                    icons::paint(
                        ui.painter(),
                        icon,
                        pos2(row.left() + 10.0, cy - 8.5),
                        17.0,
                        c.muted,
                    );
                }
                let block = Block::single(ui, name, text::UI, c.text);
                paint_mid(ui.painter(), &block, row.left() + 10.0 + 17.0 + 10.0, cy);
                if let Entry::Switch(_) = entry {
                    let track = Rect::from_min_size(
                        pos2(row.right() - 10.0 - 32.0, cy - 9.0),
                        vec2(32.0, 18.0),
                    );
                    switch_track(ui, track, response.id, checked);
                } else if checked {
                    icons::paint(
                        ui.painter(),
                        Icon::Check,
                        pos2(row.right() - 10.0 - 17.0, cy - 8.5),
                        17.0,
                        c.text,
                    );
                } else if entry == Entry::Choice(ViewChoice::Kino) {
                    let key = Block::single(ui, "K", text::META, c.muted);
                    let r = Rect::from_min_size(
                        pos2(row.right() - 10.0 - key.width() - 12.0, cy - 9.0),
                        vec2(key.width() + 12.0, 18.0),
                    );
                    ui.painter().rect(
                        r,
                        corner(theme.radius.sm),
                        Color32::TRANSPARENT,
                        Stroke::new(1.0, c.border),
                        StrokeKind::Inside,
                    );
                    paint_mid(ui.painter(), &key, r.left() + 6.0, cy);
                }
                // ↑ ↓ Home End walk the entries, as in any menu.
                if response.has_focus() {
                    // The menu's own arrows, not egui's move to the nearest
                    // widget (as `row_menu`).
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            response.id,
                            egui::EventFilter {
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                ..Default::default()
                            },
                        )
                    });
                    let key = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
                    let to = if key(egui::Key::ArrowDown) {
                        Some(if i == last { 0 } else { i + 1 })
                    } else if key(egui::Key::ArrowUp) {
                        Some(if i == 0 { last } else { i - 1 })
                    } else if key(egui::Key::Home) {
                        Some(0)
                    } else if key(egui::Key::End) {
                        Some(last)
                    } else {
                        None
                    };
                    if let Some(to) = to {
                        ui.memory_mut(|m| m.request_focus(id.with(("entry", to))));
                        crate::widgets::set_keyboard_focus(ui.ctx(), true);
                    }
                }
                if i < last {
                    ui.add_space(2.0);
                }
            }
            chosen
        });
    // Closed by a choice or Esc, the focus goes back to the button (egui
    // has let go of it on Esc already); a press outside goes where it
    // pressed.
    let back = |ctx: &egui::Context| {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ctx.memory_mut(|m| m.request_focus(view_menu_button_id()));
        }
    };
    match shown {
        Some(None) => {
            set_view_menu(&ctx, true);
            None
        }
        Some(Some(choice)) => {
            set_view_menu(&ctx, false);
            ctx.memory_mut(|m| m.request_focus(view_menu_button_id()));
            Some(choice)
        }
        None => {
            set_view_menu(&ctx, false);
            back(&ctx);
            None
        }
    }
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
        corner(9.0),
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

/// What the stage leaves out (`.voice-stage-left-out`, GEL-180), in one
/// line: "Kamera an" while the own picture is hidden, and how many people
/// without a picture are.
pub struct LeftOut {
    camera_on: Option<Block>,
    mark: Color32,
    people: Option<Block>,
}

const LEFT_OUT_GAP: f32 = 10.0;

impl LeftOut {
    /// `None` with nothing left out. `plain`: in Kino, over the picture.
    pub fn new(ui: &Ui, own_picture: bool, people: usize, plain: bool) -> Option<Self> {
        if !own_picture && people == 0 {
            return None;
        }
        let c = Theme::of(ui.ctx()).c;
        let (mark, muted) = if plain {
            (Color32::WHITE, Color32::WHITE)
        } else {
            (c.accent_text, c.muted)
        };
        let count = texts::room_people_hidden(people as u64);
        Some(Self {
            camera_on: own_picture.then(|| {
                Block::single(ui, texts::room_camera_on(), text::META.weight(600.0), mark)
            }),
            mark,
            people: (people > 0).then(|| Block::single(ui, &count, text::META, muted)),
        })
    }

    pub fn height(&self) -> f32 {
        text::META.line_px() + if self.camera_on.is_some() { 4.0 } else { 0.0 }
    }

    /// The line from `x`, its middle at `cy`.
    pub fn paint(&self, ui: &Ui, mut x: f32, cy: f32) {
        let theme = Theme::of(ui.ctx());
        if let Some(label) = &self.camera_on {
            let rect = Rect::from_min_size(
                pos2(x, cy - self.height() / 2.0),
                vec2(8.0 + 14.0 + 6.0 + label.width() + 8.0, self.height()),
            );
            ui.painter()
                .rect_filled(rect, corner(theme.radius.full), theme.c.selected);
            self.camera_mark(ui, rect, 8.0);
            x = rect.right() + LEFT_OUT_GAP;
        }
        self.people_count(ui, x, cy);
    }

    /// In Kino, over the picture's bottom left corner.
    pub fn paint_over(&self, ui: &Ui, bottom_left: egui::Pos2) {
        let mark_w = self.camera_on.as_ref().map(|b| 14.0 + 6.0 + b.width());
        let count_w = self.people.as_ref().map(Block::width);
        let gap = if mark_w.is_some() && count_w.is_some() {
            LEFT_OUT_GAP
        } else {
            0.0
        };
        let height = text::META.line_px() + 12.0;
        let rect = Rect::from_min_size(
            bottom_left - vec2(0.0, height),
            vec2(
                20.0 + mark_w.unwrap_or(0.0) + gap + count_w.unwrap_or(0.0),
                height,
            ),
        );
        let theme = Theme::of(ui.ctx());
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), pill(0.72));
        let mut x = rect.left() + 10.0;
        if let Some(w) = mark_w {
            self.camera_mark(
                ui,
                Rect::from_min_size(pos2(x, rect.top()), vec2(w, height)),
                0.0,
            );
            x += w + gap;
        }
        self.people_count(ui, x, rect.center().y);
    }

    fn camera_mark(&self, ui: &Ui, rect: Rect, pad: f32) {
        let Some(label) = &self.camera_on else { return };
        let cy = rect.center().y;
        let x = rect.left() + pad;
        icons::paint(
            ui.painter(),
            Icon::Camera,
            pos2(x, cy - 7.0),
            14.0,
            self.mark,
        );
        paint_mid(ui.painter(), label, x + 14.0 + 6.0, cy);
        let mark = ui.interact(
            rect,
            Id::unique("gelabber-stage-camera-on"),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&mark, egui::Role::Label, texts::room_camera_on());
        mark.on_hover_text(texts::room_own_camera_on_hint());
    }

    fn people_count(&self, ui: &Ui, x: f32, cy: f32) {
        let Some(count) = &self.people else { return };
        paint_mid(ui.painter(), count, x, cy);
        let rect = Rect::from_min_size(pos2(x, cy - count.height() / 2.0), count.size());
        let said = ui.interact(
            rect,
            Id::unique("gelabber-stage-people-hidden"),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&said, egui::Role::Label, &count.visible_text());
    }
}

/// Kino's bar, top 24 left 16: "Kino verlassen Esc" and the label of the
/// picture in front. Returns whether the exit was pressed.
pub fn kino_bar(ui: &mut Ui, room: Rect, label: Option<(bool, String, String)>) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let white = Color32::WHITE;
    let grey = Color32::from_rgb(0xc9, 0xcd, 0xd0);
    let top = room.top() + 24.0;
    let cy = top + 17.0;
    let text_s = Block::single(ui, texts::room_leave_cinema(), text::UI, white);
    let kbd = Block::single(
        ui,
        texts::room_esc_key(),
        TextStyle::new(11.0, 400.0, 1.4),
        grey,
    );
    let kbd_w = kbd.width() + 10.0 + 2.0;
    let w = 12.0 + 15.0 + 8.0 + text_s.width() + 8.0 + kbd_w + 12.0;
    let exit = Rect::from_min_size(pos2(room.left() + 16.0, top), vec2(w, 34.0));
    let response = common::click(ui, exit, kino_exit_id());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, texts::room_leave_cinema())
    });
    let alpha = if response.hovered() { 0.88 } else { 0.72 };
    ui.painter()
        .rect_filled(exit, corner(theme.radius.sm), pill(alpha));
    icons::paint(
        ui.painter(),
        Icon::TheaterExit,
        pos2(exit.left() + 12.0, cy - 7.5),
        15.0,
        white,
    );
    let mut x = exit.left() + 12.0 + 15.0 + 8.0;
    paint_mid(ui.painter(), &text_s, x, cy);
    x += text_s.width() + 8.0;
    let kbd_rect = Rect::from_min_size(
        pos2(x, cy - (kbd.height() + 4.0) / 2.0),
        vec2(kbd_w, kbd.height() + 4.0),
    );
    ui.painter().rect(
        kbd_rect,
        corner(theme.radius.xs),
        Color32::TRANSPARENT,
        Stroke::new(1.0, Color32::from_white_alpha(64)),
        StrokeKind::Inside,
    );
    kbd.paint(ui.painter(), kbd_rect.min + vec2(6.0, 2.0));
    if let Some((live, name, place)) = label {
        let max = room.width() - 160.0 - w - 10.0;
        let mut x = exit.right() + 10.0;
        let chip_left = x;
        let badge = live.then(|| {
            Block::single(
                ui,
                texts::live_badge(),
                TextStyle::new(10.0, 600.0, 1.3),
                c.on_live,
            )
        });
        let strong = Block::single(ui, &name, text::UI.weight(900.0), white);
        let rest = Block::single(ui, &format!("· {place}"), text::UI.weight(400.0), grey);
        let mut content = strong.width() + 8.0 + rest.width();
        if let Some(b) = &badge {
            content += b.width() + 10.0 + 8.0;
        }
        let chip = Rect::from_min_size(
            pos2(chip_left, top),
            vec2((content + 24.0).min(max.max(60.0)), 34.0),
        );
        ui.painter()
            .rect_filled(chip, corner(theme.radius.sm), pill(0.72));
        let painter = ui.painter().with_clip_rect(chip.shrink2(vec2(12.0, 0.0)));
        x += 12.0;
        if let Some(b) = badge {
            let r = Rect::from_min_size(
                pos2(x, cy - (b.height() + 2.0) / 2.0),
                vec2(b.width() + 10.0, b.height() + 2.0),
            );
            painter.rect_filled(r, corner(theme.radius.xs), c.live);
            b.paint(&painter, r.min + vec2(5.0, 1.0));
            x = r.right() + 8.0;
        }
        paint_mid(&painter, &strong, x, cy);
        x += strong.width() + 8.0;
        paint_mid(&painter, &rest, x, cy);
    }
    response.clicked()
}
