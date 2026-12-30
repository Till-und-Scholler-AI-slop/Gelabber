//! Drawing helpers the shell's parts share: one-line text with an
//! ellipsis, clickable rows, avatars with a chosen initials size, presence
//! dots and the accent edge bars.

use egui::{Color32, CornerRadius, Id, Painter, Pos2, Rect, Response, Sense, Ui, Vec2, pos2};
use gelabber_client::ChannelKind;
use gelabber_i18n::chat;
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::images::{ImageState, Images};
use crate::initials::{initials, person_tone};
pub use crate::text::line;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::tooltip::Side;
use crate::widgets::{Presence, Tooltip, keyboard_focus};

/// The icon of a channel of a server; a post has its forum's.
pub fn channel_icon(kind: ChannelKind) -> Icon {
    match kind {
        ChannelKind::Voice => Icon::Speaker,
        ChannelKind::Forum | ChannelKind::Post => Icon::Forum,
        ChannelKind::Media => Icon::Image,
        _ => Icon::Hash,
    }
}

/// How a line of text names a channel (`channelTag`): "#allgemein", any
/// other than a text channel by its name alone.
pub fn channel_tag(kind: ChannelKind, name: &str) -> String {
    match kind {
        ChannelKind::Text => format!("#{name}"),
        _ => name.to_owned(),
    }
}

/// What a screen reader hears for an unread badge (`unreadLabel` in
/// messages/notifyLevel.ts): always the word "ungelesen", since the dot or
/// the bold row alone says nothing to it.
pub fn unread_label(badge: gelabber_client::Badge) -> Option<String> {
    match badge.count {
        n if n > 99 => Some(chat::unread_notifications_many().to_owned()),
        n if n > 0 => Some(chat::unread_notifications(n as u64)),
        _ => badge.dot.then(|| chat::unread_messages().to_owned()),
    }
}

/// The crossed bell of a muted row, or of a channel whose own level is
/// "Nichts" (GEL-195), ending at `right` on the line centred on
/// `center_y`: `tip` shows on hover and while the row has keyboard focus,
/// and is the row's description. It is no Tab stop of its own. Returns its
/// left edge.
pub fn row_bell(
    ui: &Ui,
    painter: &Painter,
    row: &Response,
    tip: &str,
    right: f32,
    center_y: f32,
) -> f32 {
    let theme = Theme::of(ui.ctx());
    let rect = Rect::from_min_size(pos2(right - 14.0, center_y - 7.0), Vec2::splat(14.0));
    icons::paint(painter, Icon::BellOff, rect.min, 14.0, theme.c.muted);
    let mark = ui.interact(rect, row.id.with("bell"), Sense::hover());
    if row.has_focus() && keyboard_focus(ui.ctx()) {
        Tooltip::new(tip).show(ui.ctx(), rect, Side::Above);
    } else {
        Tooltip::new(tip).on_hover(&mark, Side::Above);
    }
    ui.ctx()
        .accesskit_node_builder(row.id, |node| node.set_description(tip));
    rect.left()
}

/// A row's accessible name followed by its unread state, as the web's row
/// links read their hidden badge text after the name.
pub fn with_unread(name: &str, badge: gelabber_client::Badge) -> String {
    match unread_label(badge) {
        Some(unread) => format!("{name}, {unread}"),
        None => name.to_owned(),
    }
}

/// The unread state as the link's description (`aria-describedby` on the
/// web's rail links): the name stays the server's own.
pub fn describe_unread(ui: &Ui, response: &Response, badge: gelabber_client::Badge) {
    if let Some(unread) = unread_label(badge) {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(unread));
    }
}

/// Paints `block` with its line box centred on `center_y`.
pub fn paint_mid(painter: &Painter, block: &Block, x: f32, center_y: f32) {
    block.paint(painter, pos2(x, center_y - block.height() / 2.0));
}

/// The top of a line box in `style` whose baseline meets that of a line
/// box in `base` starting at `base_top` (inline runs of another size).
pub fn baseline_top(base: TextStyle, base_top: f32, style: TextStyle) -> f32 {
    base_top + base.baseline() - style.baseline()
}

/// A clickable area with the pointer cursor while hovered.
pub fn click(ui: &Ui, rect: Rect, id: Id) -> Response {
    click_stop(ui, rect, id, true)
}

/// Like [`click`]; `stop` says whether Tab reaches it (a roving list's
/// rows other than its stop do not).
pub fn click_stop(ui: &Ui, rect: Rect, id: Id, stop: bool) -> Response {
    let sense = if stop { Sense::click() } else { Sense::CLICK };
    let response = ui.interact(rect, id, sense);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// `:focus-visible` on a shell control: the global ring while focus came
/// by keyboard.
pub fn focus_visible(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring(ui.painter(), rect, radius, &theme);
    }
}

/// One row of a roving list: a stable key and its items (the link, then
/// its action buttons) in order.
pub struct NavRow {
    pub key: Id,
    pub items: Vec<Id>,
}

/// Where a list's Tab stop and focus are this frame (rowKeys.ts).
#[derive(Clone, Copy, Debug, Default)]
pub struct Roved {
    /// (row, item) that Tab reaches.
    pub stop: Option<(usize, usize)>,
    /// The row with focus inside it.
    pub within: Option<usize>,
}

impl Roved {
    /// Whether item `item` of row `row` takes the Tab stop.
    pub fn is_stop(&self, row: usize, item: usize) -> bool {
        self.stop == Some((row, item))
    }

    pub fn has_focus_within(&self, row: usize) -> bool {
        self.within == Some(row)
    }
}

/// A whole list is one Tab stop: ↑/↓ move between its rows, ←/→/Pos1/Ende
/// within a row (`moveWithinList`, `moveWithinRow`, `listStop`). The stop
/// is the row focused last, else `preferred` (the open conversation),
/// else the first. Call before drawing the rows; it moves focus for keys
/// pressed this frame.
pub fn rove(ui: &Ui, list: Id, rows: &[NavRow], preferred: Option<usize>) -> Roved {
    let memory_id = list.with("roving");
    let focused = ui.memory(|m| m.focused());
    let at = focused.and_then(|f| {
        rows.iter()
            .enumerate()
            .find_map(|(r, row)| row.items.iter().position(|i| *i == f).map(|i| (r, i)))
    });
    let mut last: Option<(Id, usize)> = ui.data(|d| d.get_temp(memory_id));
    let mut stop = None;
    if let Some((r, i)) = at {
        // The arrows are ours here, not egui's spatial focus moves.
        if let Some(id) = focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
        }
        let mut target = (r, i);
        ui.ctx().input_mut(|input| {
            let none = egui::Modifiers::NONE;
            let count = rows[r].items.len();
            // consume_key ignores Shift and Alt; with a modifier ↑/↓ are not
            // the list's (moveWithinList).
            let plain = input.modifiers.is_none();
            if plain && input.consume_key(none, egui::Key::ArrowDown) {
                target = ((r + 1).min(rows.len() - 1), 0);
            } else if plain && input.consume_key(none, egui::Key::ArrowUp) {
                target = (r.saturating_sub(1), 0);
            } else if input.consume_key(none, egui::Key::ArrowRight) {
                target = (r, (i + 1).min(count - 1));
            } else if input.consume_key(none, egui::Key::ArrowLeft) {
                target = (r, i.saturating_sub(1));
            } else if count > 1 && i != 0 && input.consume_key(none, egui::Key::Home) {
                target = (r, 0);
            } else if count > 1 && i + 1 != count && input.consume_key(none, egui::Key::End) {
                target = (r, count - 1);
            }
        });
        if target != (r, i) {
            ui.memory_mut(|m| m.request_focus(rows[target.0].items[target.1]));
            crate::widgets::set_keyboard_focus(ui.ctx(), true);
        }
        last = Some((rows[target.0].key, target.1));
        stop = Some(target);
    }
    if stop.is_none()
        && let Some((key, item)) = last
        && let Some(r) = rows.iter().position(|row| row.key == key)
    {
        stop = Some((r, item.min(rows[r].items.len().saturating_sub(1))));
    }
    if stop.is_none() {
        stop = preferred
            .filter(|p| *p < rows.len())
            .or((!rows.is_empty()).then_some(0))
            .map(|r| (r, 0));
    }
    ui.data_mut(|d| match last {
        Some(last) => {
            d.insert_temp(memory_id, last);
        }
        None => d.remove::<(Id, usize)>(memory_id),
    });
    Roved {
        stop,
        within: at.map(|(r, _)| r).and(stop.map(|(r, _)| r)),
    }
}

/// The list's key hint for screen readers, once per list.
pub fn list_hint(ui: &Ui, rect: Rect, id: Id, hint: &str) {
    let response = ui.interact(
        Rect::from_min_size(rect.min, Vec2::ZERO),
        id.with("hint"),
        Sense::hover(),
    );
    crate::widgets::announce(&response, egui::Role::Label, hint);
}

/// `.channel-row.is-unread::before`: 3×16 accent bar at the column edge,
/// rounded on the right.
pub fn edge_bar(painter: &Painter, theme: &Theme, x: f32, center_y: f32) {
    let rect = Rect::from_min_size(pos2(x, center_y - 8.0), Vec2::new(3.0, 16.0));
    painter.rect_filled(
        rect,
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: 3,
            se: 3,
        },
        theme.c.accent,
    );
}

/// The LIVE chip, its left end and middle at `at`; returns where it is.
pub fn live_chip(ui: &Ui, at: egui::Pos2) -> Rect {
    let theme = Theme::of(ui.ctx());
    let block = Block::single(ui, "LIVE", crate::text::CAPS, theme.c.on_live);
    let size = Vec2::new(block.width() + 10.0, 18.0);
    let chip = Rect::from_min_size(egui::pos2(at.x, at.y - size.y / 2.0), size);
    let round = crate::theme::corner(theme.radius.sm);
    ui.painter().rect_filled(chip, round, theme.c.live);
    paint_mid(ui.painter(), &block, chip.left() + 5.0, at.y);
    chip
}

/// An avatar circle: the picture, or the initials (600, `font` px) on the
/// person's tint. `opacity` fades it over `under` (offline members).
#[allow(clippy::too_many_arguments)]
pub fn avatar(
    ui: &Ui,
    images: &Images,
    rect: Rect,
    id: Option<Uuid>,
    name: &str,
    url: Option<&str>,
    font: f32,
    opacity: f32,
    under: Color32,
) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let radius = rect.width() / 2.0;
    let texture = url
        .filter(|u| !u.is_empty())
        .and_then(|url| crate::widgets::avatar::texture(ui, images, rect, url, false));
    let fade = |c: Color32| {
        if opacity >= 1.0 {
            c
        } else {
            mix(under, c, f64::from(opacity))
        }
    };
    if let Some(texture) = texture {
        let uv = crate::images::cover_uv(texture.resolution_vec2(), rect.size());
        let shape = egui::epaint::RectShape::filled(
            rect,
            CornerRadius::same(radius.round() as u8),
            Color32::WHITE.gamma_multiply(opacity),
        )
        .with_texture(texture.id(), uv);
        painter.add(shape);
        return;
    }
    painter.circle_filled(
        rect.center(),
        radius,
        fade(theme.tile(person_tone(id, name))),
    );
    let style = crate::text::glyph(font);
    let block = Block::single(ui, &initials(name), style, fade(theme.c.text));
    block.paint(
        painter,
        Pos2::new(
            rect.center().x - block.width() / 2.0,
            rect.center().y - block.height() / 2.0,
        ),
    );
}

/// A server's small square icon: the picture, or its initials in `font` on
/// the server's `tint` while it loads or without one.
pub fn server_icon(
    ui: &Ui,
    images: &Images,
    rect: Rect,
    url: Option<&str>,
    initials: &str,
    tint: Color32,
    font: f32,
) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let texture = url
        .filter(|u| !u.is_empty())
        .and_then(|u| match images.get(ui.ctx(), u) {
            ImageState::Ready(texture) => Some(texture),
            _ => None,
        });
    if let Some(texture) = texture {
        crate::images::paint_cover(painter, rect, corner(theme.radius.sm), &texture);
        return;
    }
    fill(painter, rect, theme.radius.sm, tint);
    let block = Block::single(ui, initials, crate::text::glyph(font), theme.c.text);
    block.paint(painter, rect.center() - block.size() / 2.0);
}

/// `.gel-presence-dot`: at the avatar's bottom-right, max(23 %, 10px),
/// a 2px ring in `--lr-bg` around the status colour.
pub fn presence_dot(painter: &Painter, theme: &Theme, avatar: Rect, presence: Presence) {
    let size = (avatar.width() * 0.23).max(10.0);
    let center = avatar.max - Vec2::splat(size / 2.0);
    presence.paint(painter, theme, center, size, theme.c.bg);
}

/// The wire presence as the widget's.
pub fn presence(status: gelabber_client::PresenceStatus) -> Presence {
    match status {
        gelabber_client::PresenceStatus::Online => Presence::Online,
        gelabber_client::PresenceStatus::Idle => Presence::Away,
        gelabber_client::PresenceStatus::Dnd => Presence::Dnd,
        gelabber_client::PresenceStatus::Offline => Presence::Offline,
    }
}

/// Your own presence (`ownShown`, presence/mode.ts): the mode you chose
/// wins over what a server reports, which is offline while invisible.
pub fn own_presence(
    mode: gelabber_client::PresenceMode,
    reported: gelabber_client::PresenceStatus,
) -> Presence {
    use gelabber_client::{PresenceMode, PresenceStatus};
    match mode {
        PresenceMode::Idle => Presence::Away,
        PresenceMode::Dnd => Presence::Dnd,
        PresenceMode::Invisible => Presence::Invisible,
        PresenceMode::Auto if reported == PresenceStatus::Offline => Presence::Online,
        PresenceMode::Auto => presence(reported),
    }
}

/// `filled_rect` with a uniform CSS radius.
pub fn fill(painter: &Painter, rect: Rect, radius: f32, color: Color32) {
    painter.rect_filled(rect, crate::theme::corner(radius), color);
}

const KBD: TextStyle = crate::text::TIME.weight(500.0);

/// How wide [`kbd`] draws `keys`.
pub fn kbd_width(ui: &Ui, keys: &str) -> f32 {
    Block::single(ui, keys, KBD, Color32::PLACEHOLDER).width() + 12.0
}

/// The keys that do it, in a quiet frame, its right edge at `right`.
pub fn kbd(
    ui: &Ui,
    painter: &egui::Painter,
    keys: &str,
    right: f32,
    cy: f32,
    theme: &Theme,
) -> Rect {
    let c = theme.c;
    let block = Block::single(ui, keys, KBD, c.muted);
    let r = Rect::from_min_max(
        pos2(right - block.width() - 12.0, cy - 9.5),
        pos2(right, cy + 9.5),
    );
    painter.rect_stroke(
        r,
        corner(theme.radius.sm),
        egui::Stroke::new(1.0, c.border_strong),
        egui::StrokeKind::Inside,
    );
    paint_mid(painter, &block, r.left() + 6.0, cy);
    r
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, focused_label, launcher, wait_for_label, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    /// rowKeys.ts: the rail's server list, the channel list and its rows
    /// are one Tab stop each; the arrows move inside them.
    #[test]
    fn lists_are_one_tab_stop_and_arrows_move_inside() {
        let _config = TempConfig::new("shell-keys");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "musik");
        let mut order = Vec::new();
        for _ in 0..9 {
            harness.key_press(egui::Key::Tab);
            harness.run_steps(2);
            order.push(focused_label(&harness).unwrap_or_default());
        }
        assert_eq!(
            order,
            [
                "Zum Inhalt springen",
                "Direktnachrichten",
                "Posteingang",
                "Wohnzimmer",
                "Server hinzufügen",
                "Wohnzimmer",
                "Übersicht",
                "allgemein",
                "Lena"
            ]
        );
        // Back into the list, then ↓ to the next row, → into its actions.
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
        harness.run_steps(2);
        assert_eq!(focused_label(&harness).as_deref(), Some("allgemein"));
        let mut keys = Vec::new();
        for key in [
            egui::Key::ArrowDown,
            egui::Key::ArrowRight,
            egui::Key::ArrowRight,
            egui::Key::ArrowRight,
            egui::Key::Home,
            egui::Key::End,
            egui::Key::ArrowLeft,
            egui::Key::ArrowDown,
            egui::Key::ArrowUp,
            egui::Key::ArrowUp,
        ] {
            harness.key_press(key);
            harness.run_steps(2);
            keys.push(focused_label(&harness).unwrap_or_default());
        }
        assert_eq!(
            keys,
            [
                "Sprachkanäle",
                "Kanal in „Sprachkanäle“ erstellen",
                "Aktionen für Kategorie „Sprachkanäle“",
                "Aktionen für Kategorie „Sprachkanäle“",
                "Sprachkanäle",
                "Aktionen für Kategorie „Sprachkanäle“",
                "Kanal in „Sprachkanäle“ erstellen",
                "Wohnzimmer",
                "Sprachkanäle",
                "allgemein"
            ]
        );
        // The stop roves: Tab away and Shift+Tab back lands on the row again.
        harness.key_press(egui::Key::ArrowDown);
        harness.run_steps(2);
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
        harness.run_steps(2);
        assert_eq!(focused_label(&harness).as_deref(), Some("Sprachkanäle"));
    }

    /// A channel's actions: → reaches them from the link, named by the
    /// channel; out of the row they are gone, and Tab comes back to the
    /// link, not to a hidden button.
    #[test]
    fn row_actions_show_with_focus_and_hide_after() {
        use egui_kittest::kittest::Queryable;
        let _config = TempConfig::new("shell-row-actions");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "musik");
        // Through the skip link, the rail's three stops and the sidebar's.
        for _ in 0..8 {
            harness.key_press(egui::Key::Tab);
            harness.run_steps(2);
        }
        assert_eq!(focused_label(&harness).as_deref(), Some("allgemein"));
        let mut keys = Vec::new();
        for key in [egui::Key::ArrowRight, egui::Key::ArrowRight] {
            harness.key_press(key);
            harness.run_steps(2);
            keys.push(focused_label(&harness).unwrap_or_default());
        }
        assert_eq!(keys, ["#allgemein bearbeiten", "Aktionen für #allgemein"]);
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        assert!(harness.query_by_label("Aktionen für #allgemein").is_none());
        assert!(harness.query_by_label("#allgemein bearbeiten").is_none());
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
        harness.run_steps(2);
        assert_eq!(focused_label(&harness).as_deref(), Some("allgemein"));
    }

    /// "Zum Inhalt springen" (AppShell.tsx): the next Tab is the page's,
    /// past the navigation; Shift+Tab goes back into it.
    #[test]
    fn the_skip_link_jumps_to_the_page() {
        let _config = TempConfig::new("shell-skip");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "musik");
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        assert_eq!(
            focused_label(&harness).as_deref(),
            Some("Zum Inhalt springen")
        );
        harness.key_press(egui::Key::Enter);
        harness.run_steps(2);
        // The channel header from left to right: its name comes first.
        for there in ["allgemein", "Suche"] {
            harness.key_press(egui::Key::Tab);
            harness.run_steps(2);
            assert_eq!(focused_label(&harness).as_deref(), Some(there));
        }
        // Back: the channel list's button at the page's start, its edge,
        // then the user panel's last control, the gear, which ends the
        // navigation (GEL-34).
        for back in [
            "allgemein",
            "Kanalliste",
            "Breite der Kanalliste",
            "Einstellungen",
        ] {
            harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
            harness.run_steps(2);
            assert_eq!(focused_label(&harness).as_deref(), Some(back));
        }
    }

    /// notifyLevel.ts `unreadLabel`: every unread state says "ungelesen".
    #[test]
    fn unread_names_say_unread() {
        use super::with_unread;
        use gelabber_client::Badge;
        let badge = |count, dot| Badge { count, dot };
        assert_eq!(with_unread("spiele", badge(0, false)), "spiele");
        assert_eq!(
            with_unread("spiele", badge(0, true)),
            "spiele, Ungelesene Nachrichten"
        );
        assert_eq!(
            with_unread("Jonas", badge(1, true)),
            "Jonas, 1 ungelesene Benachrichtigung"
        );
        assert_eq!(
            with_unread("musik", badge(7, false)),
            "musik, 7 ungelesene Benachrichtigungen"
        );
        assert_eq!(
            with_unread("musik", badge(120, true)),
            "musik, Mehr als 99 ungelesene Benachrichtigungen"
        );
    }

    #[test]
    fn a_servers_small_icon_is_its_picture() {
        let icon = egui::Rect::from_min_size(egui::pos2(20.0, 30.0), egui::Vec2::splat(24.0));
        let url = "/api/server-icons/x/1.png";
        let at = crate::images::tests::drawn_picture(url, |ui, images| {
            super::server_icon(ui, images, icon, Some(url), "W", egui::Color32::RED, 12.0);
        });
        assert_eq!(at, icon);
    }
}
