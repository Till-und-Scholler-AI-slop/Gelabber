//! The posts of a media channel as a gallery (GEL-276, web
//! forums/MediaGrid.tsx): each is one link, a square with its first file.
//! One stop for Tab; the arrow keys lead through the tiles.

use egui::{Color32, Key, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::{Attachment, PostCard};
use gelabber_i18n::{chat, forums as texts};
use uuid::Uuid;

use super::card::Shown;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::chat::{attachments, pictures, thumbs, video_player};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{announce, badge};

pub const COLUMN: f32 = 1280.0;
const TILE_MIN: f32 = 180.0;
const GAP: f32 = 12.0;
/// Between a tile's square and the line under it.
const LINE_GAP: f32 = 6.0;
const TITLE: TextStyle = text::BODY.weight(600.0);
const SMALL: TextStyle = text::UI.weight(400.0);
/// What lies over a picture.
const VEIL: Color32 = Color32::from_rgba_premultiplied(12, 12, 13, 214);
const ON_VEIL: Color32 = Color32::from_rgb(242, 242, 242);

fn columns(width: f32) -> usize {
    let least = TILE_MIN.min(width * 0.44);
    (((width + GAP) / (least + GAP)).floor() as usize).max(1)
}

fn tile_id(post: Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-media-tile", post))
}

/// The place `key` leads to from `at` in a grid of `count` tiles; the same
/// one at its edges.
fn stepped(key: Key, at: usize, columns: usize, count: usize) -> usize {
    let last = count - 1;
    match key {
        Key::ArrowLeft => at.saturating_sub(1),
        Key::ArrowRight => last.min(at + 1),
        Key::ArrowUp => at.checked_sub(columns).unwrap_or(at),
        Key::ArrowDown if at / columns < last / columns => last.min(at + columns),
        Key::Home => 0,
        Key::End => last,
        _ => at,
    }
}

/// The grid at the cursor; the post pressed. `covered`: the channel is
/// marked Spoiler, `spoilers_shown`: the reader wants none covered.
pub fn show(
    ui: &mut Ui,
    app: &AppCtx,
    forum: Uuid,
    posts: &[(PostCard, Shown)],
    (covered, spoilers_shown): (bool, bool),
) -> Option<Uuid> {
    let width = ui.available_width();
    let columns = columns(width);
    let side = (width - GAP * (columns - 1) as f32) / columns as f32;
    let size = vec2(side, side + LINE_GAP + TITLE.line_px());

    let stop_id = egui::Id::unique(("gelabber-media-stop", forum));
    let kept: Option<Uuid> = ui.data(|d| d.get_temp(stop_id));
    let mut stop = posts
        .iter()
        .position(|(post, _)| Some(post.id) == kept)
        .unwrap_or(0);
    let focused = ui.memory(|m| m.focused());
    if let Some(at) = posts
        .iter()
        .position(|(post, _)| Some(tile_id(post.id)) == focused)
    {
        stop = at;
        if let Some(key) = pressed(ui, tile_id(posts[at].0.id)) {
            stop = stepped(key, at, columns, posts.len());
            ui.memory_mut(|m| m.request_focus(tile_id(posts[stop].0.id)));
            crate::widgets::set_keyboard_focus(ui.ctx(), true);
        }
    }
    ui.data_mut(|d| d.insert_temp(stop_id, posts[stop].0.id));

    let mut open = None;
    let grid = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        for (row, line) in posts.chunks(columns).enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
            for (n, (post, shown)) in line.iter().enumerate() {
                let left = rect.left() + n as f32 * (side + GAP);
                let rect = Rect::from_min_size(pos2(left, rect.top()), size);
                let first = post.media.first();
                let hidden = !spoilers_shown && (covered || first.is_some_and(|f| f.spoiler));
                let tab_stop = row * columns + n == stop;
                if tile(ui, app, rect, (post, shown), hidden, tab_stop) {
                    open = Some(post.id);
                }
            }
        }
    });
    let named = ui.interact(
        grid.response.rect,
        grid.response.id.with("list"),
        Sense::hover(),
    );
    announce(&named, egui::Role::List, texts::list_posts());
    open
}

/// The key that moves from the focused tile `id`, which egui's own focus
/// then does not follow.
fn pressed(ui: &Ui, id: egui::Id) -> Option<Key> {
    let arrows = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
    let keys = [
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::Home,
        Key::End,
    ];
    ui.input_mut(|i| {
        keys.into_iter()
            .find(|key| i.consume_key(egui::Modifiers::NONE, *key))
    })
}

/// One post in `rect`; whether it was pressed.
fn tile(
    ui: &mut Ui,
    app: &AppCtx,
    rect: Rect,
    (post, shown): (&PostCard, &Shown),
    hidden: bool,
    tab_stop: bool,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let id = tile_id(post.id);
    let sense = if tab_stop {
        Sense::click()
    } else {
        Sense::click() - Sense::FOCUSABLE
    };
    let response = ui
        .interact(rect, id, sense)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    announce(&response, egui::Role::Link, &shown.name);
    let unread = shown.unread.max(0) as u64;
    let replies = texts::card_replies(post.reply_count);
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_description(described(post, shown, hidden, unread, &replies));
    });
    if response.gained_focus() {
        ui.scroll_to_rect(rect.expand(4.0), None);
        // The filter of the arrow keys counts from the next pass on.
        ui.ctx().request_repaint();
    }
    if !ui.is_rect_visible(rect) {
        return response.clicked();
    }

    let square = Rect::from_min_size(rect.min, Vec2::splat(rect.width()));
    let round = theme.radius.lg;
    ui.painter().rect_filled(square, corner(round), c.surface);
    match post.media.first() {
        _ if shown.blocked => {
            let room = square.width() - 24.0;
            let words = Block::wrapped(ui, texts::card_blocked(), SMALL, c.muted, room);
            words.paint(ui.painter(), square.center() - words.size() / 2.0);
        }
        Some(file) if hidden => {
            let label = chat::attachment_spoiler();
            attachments::paint_spoiler(ui, app.images, file, (square, round), label);
        }
        Some(file) => face(ui, app, square, file, round),
        None => {}
    }
    let border = if response.hovered() {
        c.border_strong
    } else {
        c.border
    };
    ui.painter().rect_stroke(
        square,
        corner(round),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    marks(ui, square, post, shown.blocked);
    if unread > 0 {
        let count = u32::try_from(unread).unwrap_or(u32::MAX);
        let at = pos2(square.right() - 8.0, square.top() + 8.0 + 18.0);
        badge::count_badge(ui.painter(), ui, at, count, None);
    }

    let top = square.bottom() + LINE_GAP;
    let count = Block::single(ui, &texts::reply_count(post.reply_count), SMALL, c.muted);
    let mid = top + TITLE.line_px() / 2.0;
    let count_left = rect.right() - 2.0 - count.width();
    count.paint(ui.painter(), pos2(count_left, mid - count.height() / 2.0));
    let icon = pos2(count_left - 4.0 - 14.0, mid - 7.0);
    icons::paint(ui.painter(), Icon::Chat, icon, 14.0, c.muted);
    if !post.title.is_empty() {
        let weight = if unread > 0 { 750.0 } else { 600.0 };
        let room = icon.x - 8.0 - rect.left() - 2.0;
        let title = text::line(ui, &post.title, TITLE.weight(weight), c.text, room);
        title.paint(ui.painter(), pos2(rect.left() + 2.0, top));
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, round, &theme);
    }
    response.clicked()
}

/// What a screen reader hears after the post's name.
fn described(post: &PostCard, shown: &Shown, hidden: bool, unread: u64, replies: &str) -> String {
    let file = |file: &Attachment| match &file.description {
        Some(text) => text.clone(),
        None => attachments::label(file),
    };
    let content = if shown.blocked {
        Some(texts::card_blocked().to_owned())
    } else if hidden {
        Some(chat::attachment_spoiler().to_owned())
    } else {
        post.media.first().map(file)
    };
    let said = [
        post.pinned.then(|| texts::card_pinned().to_owned()),
        post.closed.then(|| texts::card_closed().to_owned()),
        (unread > 0).then(|| texts::card_unread(unread)),
        content,
        Some(replies.to_owned()),
    ];
    said.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The file in `rect`: its picture, a video's first one, else an icon with
/// its name.
fn face(ui: &Ui, app: &AppCtx, rect: Rect, file: &Attachment, round: f32) {
    if attachments::is_image(&file.content_type) {
        let ppp = ui.ctx().pixels_per_point();
        let url = pictures::still_url(file, rect.size(), ppp);
        if !attachments::failed(ui, app.images, file, &url, rect.width()) {
            attachments::paint_image(ui, app.images, file, &url, (rect, round), true, false);
            return;
        }
    } else if video_player::plays(ui.ctx(), app.call, file) {
        ui.painter()
            .rect_filled(rect, corner(round), Color32::BLACK);
        video_player::paint_poster(ui, app.call, file.id, rect, round);
        let button = Rect::from_center_size(rect.center(), Vec2::splat(40.0));
        ui.painter().circle_filled(button.center(), 20.0, VEIL);
        icons::paint_centered(ui.painter(), Icon::Play, button, 20.0, ON_VEIL);
        return;
    }
    let c = Theme::of(ui.ctx()).c;
    let mut job = text::job(
        &attachments::label(file),
        SMALL,
        c.text,
        Some(rect.width() - 24.0),
    );
    job.wrap.max_rows = 3;
    job.halign = egui::Align::Center;
    let name = Block::new(ui, job, SMALL);
    let top = rect.center().y - (36.0 + 8.0 + name.height()) / 2.0;
    let icon = pos2(rect.center().x - 18.0, top);
    let kind = match thumbs::icon(&file.content_type) {
        Icon::Music => Icon::Music,
        _ => Icon::File,
    };
    icons::paint(ui.painter(), kind, icon, 36.0, c.muted);
    name.paint(ui.painter(), pos2(rect.center().x, top + 36.0 + 8.0));
}

/// Pinned and closed at the top left, how many more files at the bottom
/// right.
fn marks(ui: &Ui, square: Rect, post: &PostCard, blocked: bool) {
    let icons: Vec<Icon> = [(post.pinned, Icon::Pin), (post.closed, Icon::Lock)]
        .into_iter()
        .filter_map(|(set, icon)| set.then_some(icon))
        .collect();
    let veil = |rect: Rect| {
        ui.painter()
            .rect_filled(rect, corner(rect.height() / 2.0), VEIL);
    };
    if !icons.is_empty() {
        let width = 16.0 + 18.0 * icons.len() as f32 - 4.0;
        let pill = Rect::from_min_size(square.min + Vec2::splat(8.0), vec2(width, 22.0));
        veil(pill);
        for (n, icon) in icons.into_iter().enumerate() {
            let at = pill.min + vec2(8.0 + 18.0 * n as f32, 4.0);
            icons::paint(ui.painter(), icon, at, 14.0, ON_VEIL);
        }
    }
    let more = post.media.len().saturating_sub(1);
    if more > 0 && !blocked {
        let count = Block::single(ui, &format!("+{more}"), SMALL, ON_VEIL);
        let size = count.size() + vec2(16.0, 8.0);
        let pill = Rect::from_min_size(square.max - Vec2::splat(8.0) - size, size);
        veil(pill);
        count.paint(ui.painter(), pill.min + vec2(8.0, 4.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_keys_stay_in_the_grid() {
        // Seven tiles in rows of three.
        let to = |key, at| stepped(key, at, 3, 7);
        assert_eq!((to(Key::ArrowLeft, 0), to(Key::ArrowRight, 6)), (0, 6));
        assert_eq!((to(Key::ArrowUp, 1), to(Key::ArrowUp, 4)), (1, 1));
        // Down into a shorter last row, and from it.
        assert_eq!((to(Key::ArrowDown, 5), to(Key::ArrowDown, 6)), (6, 6));
        assert_eq!((to(Key::Home, 5), to(Key::End, 1)), (0, 6));
    }
}
