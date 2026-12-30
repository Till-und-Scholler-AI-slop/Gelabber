//! A voice channel's page: the header, the stage ([`super::scene`]) and
//! before joining the bar with "Beitreten" ([`super::join_bar`]). The stage
//! is the same before the call and in it, by itself and with others, with
//! pictures and without.

use std::borrow::Cow;

use egui::{Id, Rect, Ui, pos2, vec2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session::{self, Room};
use super::{chat, chips, conversation, fullscreen, hint, join_bar, scene, stage, tile, watchers};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::layout::{self, HEADER_HEIGHT};
use crate::screens::settings::prefs;
use crate::screens::shell::{access, call_status, common};
use crate::text;
use crate::theme::Theme;
use crate::widgets::tooltip::{Side, Tooltip};

/// `room` as this device's stage shows it: without the own picture while
/// "Eigenes Bild ausblenden" is on.
fn shaped<'a>(ctx: &egui::Context, room: &'a Room) -> Cow<'a, Room> {
    if prefs::get(ctx).hide_own_picture {
        Cow::Owned(room.without_own_picture())
    } else {
        Cow::Borrowed(room)
    }
}

/// Draws the page into `ui.max_rect()`. The header ends at `edge`, where the
/// chat's column starts that slides in or out.
pub fn show(ui: &mut Ui, app: &mut AppCtx, server: Uuid, channel: Uuid, edge: f32) {
    let page = ui.max_rect();
    crate::gradient::paint_page(ui.painter(), page);
    let Some(room) = session::room(app, server, channel) else {
        return;
    };
    draw(ui, app, &room, page, edge);
}

/// The page of `room` in `page` (tests build the room by hand).
pub(super) fn draw(ui: &mut Ui, app: &mut AppCtx, room: &Room, page: Rect, edge: f32) {
    let room = &*shaped(ui.ctx(), room);
    if room.here {
        fullscreen::keys(ui);
    } else if fullscreen::is_open(ui.ctx()) {
        fullscreen::close(ui.ctx());
    }
    if fullscreen::is_stage(ui.ctx()) {
        fullscreen::show_stage(ui, app, room);
        tile::participant_menu(ui, app, room);
        watchers::show(ui, app, room);
        return;
    }
    header(ui, app, page.with_max_x(edge), room);
    let mut body = page.with_min_y(page.top() + HEADER_HEIGHT);
    body.min.y += conversation::answers(ui, app, room, body);
    if !room.here {
        let bar = body.with_min_y(body.bottom() - join_bar::HEIGHT);
        join_bar::show(ui, app, room, bar);
        body.max.y = bar.top();
    }
    let edge = if body.width() <= 640.0 {
        vec2(12.0, 12.0)
    } else {
        vec2(24.0, 16.0)
    };
    let mut on = ui.new_child(egui::UiBuilder::new().max_rect(body));
    // To the sides the places glide in from under the chat's column.
    let clip = ui.clip_rect();
    on.set_clip_rect(clip.intersect(Rect::from_x_y_ranges(clip.x_range(), body.y_range())));
    scene::show(&mut on, app, room, body.shrink2(edge));
    tile::participant_menu(ui, app, room);
    watchers::show(ui, app, room);
    fullscreen::show(ui, app, room);
}

/// What the header shows, by the room it has: first the call's line goes,
/// then the words beside the icons. Nothing is painted over anything.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Header {
    words: bool,
    line: bool,
}

/// `whole` and `icons`: the buttons with and without their words; `name`:
/// what the channel's name wants; `line`: the call's duration.
fn fit_header(width: f32, whole: f32, icons: f32, name: f32, line: f32) -> Header {
    let words = whole + name + line <= width;
    Header {
        words,
        line: words || icons + name.min(NAME_MIN) + line <= width,
    }
}

/// So much of a long name shows before the call's line gives way.
const NAME_MIN: f32 = 80.0;
/// Between the header's parts, and from the window's edge.
const GAP: f32 = 10.0;
const END: f32 = 12.0;

/// The header: the channel, in the call how long it runs, and at the end
/// "Ansicht", "Chat" and "Mitglieder".
fn header(ui: &mut Ui, app: &mut AppCtx, page: Rect, room: &Room) {
    let c = Theme::of(ui.ctx()).c;
    let (server, channel) = (room.server, room.channel);
    let rect = Rect::from_min_size(page.min, vec2(page.width(), HEADER_HEIGHT));
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), rect.bottom() - 1.0);
    let mid = rect.top() + (HEADER_HEIGHT - 1.0) / 2.0;
    // After the channel list's button.
    let icon_x = rect.left() + layout::HEADER_LEAD + 20.0;
    let icon = if room.conversation() {
        Icon::Phone
    } else {
        Icon::Speaker
    };
    let at = pos2(icon_x, mid - icons::LG / 2.0);
    icons::paint(ui.painter(), icon, at, icons::LG, c.muted);
    let x = icon_x + icons::LG + 8.0;

    let has_chat = chat::offered(ui.ctx(), channel);
    // A conversation has no member list.
    let has_members = !room.conversation();
    let count = room.occupants.len();
    // The number stays where the word has no room.
    let members = [true, false].map(|word| texts::header_members(count, word));
    let buttons = |words: bool| {
        let wide = |there: bool, word: &str, shown: bool| {
            let word = shown.then_some(word);
            let width = chips::header_button_width(ui, word) + BUTTON_GAP;
            if there { width } else { 0.0 }
        };
        wide(room.here, texts::room_view_label(), words)
            + wide(has_chat, gelabber_i18n::chat::voice_chat_title(), words)
            + {
                let word = &members[usize::from(!words)];
                wide(has_members, word, !word.is_empty())
            }
    };
    // A room limited to roles: the lock after its name.
    let limited = access::is_limited(app, server, channel);
    let lock = if limited { 14.0 + GAP } else { 0.0 };
    let style = text::BODY.weight(600.0);
    let name = text::Block::single(ui, &room.channel_name, style, c.text);
    let line = room
        .here
        .then(|| call_status::HeaderLine::new(ui, app, server, channel));
    let line_w = line.as_ref().map_or(0.0, |line| GAP + line.width());
    let has = fit_header(
        rect.right() - END - x - GAP,
        buttons(true),
        buttons(false),
        name.width() + lock,
        line_w,
    );

    let mut end = rect.right() - END;
    if has_members {
        let word = &members[usize::from(!has.words)];
        end = members_button(ui, channel, end, mid, word, count);
    }
    if has_chat {
        end = chat::button(ui, app, channel, end, mid, has.words);
    }
    if room.here {
        end = view_button(ui, room, end, mid, has.words);
    }
    let line = line.filter(|_| has.line);
    let line_w = if line.is_some() { line_w } else { 0.0 };
    let room_for = (end - GAP - x - lock - line_w).max(1.0);
    let name = common::line(ui, &room.channel_name, style, c.text, room_for);
    common::paint_mid(ui.painter(), &name, x, mid);
    let mut after = x + name.width() + GAP;
    if limited {
        let id = Id::unique(("gelabber-voice-title", channel));
        after = access::lock(ui, ui.painter(), id, after, mid).right() + GAP;
    }
    if let Some(line) = line {
        line.show(ui, server, channel, after, mid);
    } else if !room.here && room.outside.is_empty() {
        // Who is live elsewhere on the server; a Live in here hangs on the
        // wall.
        hint::pill(ui, app, server, after, mid, end - GAP);
    }
}

/// Between two of the header's buttons.
const BUTTON_GAP: f32 = 4.0;

/// "Mitglieder" with how many are in the channel, ending at `end`; returns
/// where the next one ends.
fn members_button(ui: &Ui, channel: Uuid, end: f32, mid: f32, word: &str, count: usize) -> f32 {
    let on = layout::members_visible(ui.ctx());
    let label = if on {
        texts::members_hide()
    } else {
        texts::members_show()
    };
    let id = Id::unique(("gelabber-voice-members", channel));
    let word = Some(word).filter(|word| !word.is_empty());
    let button = chips::header_button(ui, id, end, mid, Icon::Users, word, on);
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if count > 0 {
        let people = texts::call_people(count);
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_description(people));
    }
    Tooltip::new(label).on_hover(&button, Side::Below);
    if button.clicked() {
        layout::toggle_members(ui.ctx());
    }
    button.rect.left() - BUTTON_GAP
}

/// "Ansicht", ending at `end`: the stage in full screen, all alike or around
/// the table, and what it leaves out.
fn view_button(ui: &mut Ui, room: &Room, end: f32, mid: f32, word: bool) -> f32 {
    let ctx = ui.ctx().clone();
    let call = (room.server, room.channel);
    if fullscreen::returned(&ctx) {
        ctx.memory_mut(|m| m.request_focus(chips::view_menu_button_id()));
    }
    let now = stage::choices(&ctx, call, Some(call));
    let mut choices = vec![(chips::ViewChoice::Fullscreen, false)];
    if room.staged() || now.board {
        choices.push((chips::ViewChoice::Even, now.even));
    }
    if scene::seats(&ctx, room).is_some() {
        choices.push((chips::ViewChoice::Room, now.room));
    }
    let (rect, chosen) = chips::view_button(ui, end, mid, word, &choices);
    match chosen {
        Some(chips::ViewChoice::Fullscreen) => fullscreen::open_stage(&ctx),
        Some(chips::ViewChoice::Even) => stage::set_even(&ctx, call, !now.even),
        Some(chips::ViewChoice::Room) => stage::choose_room(&ctx, call, !now.room),
        None => {}
    }
    rect.left() - BUTTON_GAP
}

/// A dialog lies over the page and its call bar.
pub(crate) fn dialog_over(ctx: &egui::Context) -> bool {
    crate::screens::shell::dialog_open(ctx)
        || super::dialogs::open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
}

/// The window's push-to-talk key while push-to-talk is the chosen input
/// and its key is one alone: the stage's F and the chat's C leave it alone
/// (the composer's typing only while the window follows it, `call_bar::following`). A
/// combination leaves the key alone to them (GEL-256).
pub(super) fn window_ptt(ctx: &egui::Context) -> Option<crate::shortcuts::WindowKey> {
    let p = crate::screens::settings::prefs::get(ctx);
    if p.voice_input != "ptt" {
        return None;
    }
    p.shortcuts
        .effective(crate::shortcuts::CallAction::PushToTalk)
        .filter(|s| !s.binding.mods.any())?
        .window_key()
}

/// The push-to-talk key as the page compares it with this press's `key`: by
/// what typed its label, or this press when it is at its place.
pub(crate) fn ptt_of(
    ptt: Option<crate::shortcuts::WindowKey>,
    key: egui::Key,
    physical: Option<egui::Key>,
) -> Option<egui::Key> {
    use crate::shortcuts::WindowKey;
    match ptt? {
        WindowKey::Logical(k) => Some(k),
        WindowKey::Place(k) => (physical == Some(k)).then_some(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::WindowKey;
    use egui::Key;

    /// The page leaves the push-to-talk key alone: QWERTZ's Z (stored at
    /// KeyY) by what it types, a key egui names no character for by its
    /// place.
    #[test]
    fn the_page_knows_the_push_to_talk_key_as_it_was_pressed() {
        let qwertz = Some(WindowKey::Logical(Key::Z));
        assert_eq!(ptt_of(qwertz, Key::Z, Some(Key::Y)), Some(Key::Z));
        let place = Some(WindowKey::Place(Key::K));
        assert_eq!(ptt_of(place, Key::K, Some(Key::K)), Some(Key::K));
        assert_eq!(ptt_of(place, Key::K, Some(Key::L)), None);
        assert_eq!(ptt_of(None, Key::K, Some(Key::K)), None);
    }

    /// First the words go, then the call's line; the buttons stay.
    #[test]
    fn a_narrow_header_drops_words_before_the_duration() {
        let fit = |width| fit_header(width, 320.0, 108.0, 60.0, 90.0);
        let has = |words, line| Header { words, line };
        assert_eq!(fit(900.0), has(true, true));
        assert_eq!(fit(469.0), has(false, true));
        assert_eq!(fit(258.0), has(false, true));
        assert_eq!(fit(250.0), has(false, false));
    }
}
