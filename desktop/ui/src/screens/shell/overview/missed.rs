//! "Verpasst" on the overview: one line per channel with something unread,
//! with who wrote last and what, and "Als gelesen" at its end. A line that
//! was read folds away.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::Utc;
use egui::{Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{ChannelKind, HistoryQuery, Message, ServerDetail};
use gelabber_i18n::servers;
use uuid::Uuid;

use super::author_shown;
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::platform::notify::rules as notify_rules;
use crate::screens::chat::{mentions, poll};
use crate::screens::shell::common::{self, line, paint_mid};
use crate::screens::shell::state::{self, Missed};
use crate::screens::voice;
use crate::task::Pending;
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{IconButton, count_badge, motion, row_fill_held};

/// At most this many lines, then "x weitere Kanäle".
const MAX_ROWS: usize = 6;
const ROW: f32 = 40.0;
/// The messages fetched per channel: among them the one that names me.
const FETCHED: u32 = 5;
/// After a failed fetch.
pub(super) const RETRY_AFTER: Duration = Duration::from_secs(10);

/// A channel with something unread.
#[derive(Clone, Debug, PartialEq)]
pub struct Unread {
    pub channel: Uuid,
    pub name: String,
    /// A text channel, or a voice channel with its chat (GEL-512), whose way
    /// in opens the chat.
    pub kind: ChannelKind,
    /// Its place in the sidebar, for equal ones.
    pub place: usize,
    pub unread: i64,
    pub mentions: i64,
    pub latest: Option<i64>,
    pub read: Option<i64>,
    /// Behind a content notice not confirmed yet (GEL-264): the line says
    /// only that.
    pub hidden: bool,
}

/// The lines: channels with a mention first, then the newest message first,
/// at most [`MAX_ROWS`]; and how many channels were left out.
fn rows(mut list: Vec<Unread>) -> (Vec<Unread>, usize) {
    list.sort_by_key(|u| (u.mentions == 0, Reverse(u.latest), u.place));
    let more = list.len().saturating_sub(MAX_ROWS);
    list.truncate(MAX_ROWS);
    (list, more)
}

/// The message a line quotes: the newest unread one that names `me` in a
/// channel with a mention, else the newest unread one.
fn quoted<'a>(page: &'a [Message], row: &Unread, me: Option<Uuid>) -> Option<&'a Message> {
    let mut unread = page
        .iter()
        .rev()
        .filter(|m| row.read.is_none_or(|r| m.created_order > r));
    let names_me =
        |m: &&Message| m.mention_everyone || me.is_some_and(|me| m.mentions.contains(&me));
    let newest = unread.clone().next();
    if row.mentions > 0 {
        unread.find(names_me).or(newest)
    } else {
        newest
    }
}

/// A channel with a chat: a text channel, or a voice channel's beside its
/// stage (GEL-211), which the overview counts alike (GEL-512).
pub(super) fn has_chat(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Text | ChannelKind::Voice)
}

/// The server's unread text channels and voice channel chats, as the
/// sidebar marks them.
fn unread(app: &AppCtx, detail: &ServerDetail) -> Vec<Unread> {
    let now = Utc::now();
    let order = super::super::channel_sidebar::channel_order(detail);
    app.client.with_state(|s| {
        let chats = detail.channels.iter().filter(|ch| has_chat(ch.kind));
        chats
            .filter_map(|ch| {
                let badge = s.channel_badge(ch.id, now);
                if badge.count == 0 && !badge.dot {
                    return None;
                }
                let read = s.read.get(&ch.id)?;
                let place = order.iter().position(|id| *id == ch.id);
                Some(Unread {
                    channel: ch.id,
                    name: ch.name().to_owned(),
                    kind: ch.kind,
                    place: place.unwrap_or(usize::MAX),
                    unread: read.unread_count.max(0),
                    // The sidebar's "@": a server channel counts only mentions.
                    mentions: badge.count,
                    latest: read.latest_order,
                    read: read.read_order,
                    hidden: s.content_hidden(detail.server.id, ch.id),
                })
            })
            .collect()
    })
}

/// The newest messages of a channel, oldest first: from a loaded history
/// that has the newest one, else fetched once per `latest` order.
fn messages(ui: &Ui, app: &AppCtx, channel: Uuid, latest: Option<i64>) -> Option<Vec<Message>> {
    let loaded = app.client.with_state(|s| {
        s.messages(channel)
            .filter(|h| h.loaded)
            .filter(|h| {
                latest.is_none_or(|l| h.messages.last().is_some_and(|m| m.created_order >= l))
            })
            .map(|h| {
                let from = h.messages.len().saturating_sub(FETCHED as usize);
                h.messages[from..].to_vec()
            })
    });
    if loaded.is_some() {
        return loaded;
    }
    state::with(ui.ctx(), |s| {
        let entry = s.missed.entry(channel).or_insert_with(|| Missed {
            order: latest,
            shown: None,
            pending: Some(fetch(app, channel)),
            retry_at: None,
        });
        if let Some(page) = entry.pending.as_ref().and_then(Pending::take) {
            // A failed fetch keeps what was there and asks again later.
            if page.is_some() {
                entry.shown = page;
                entry.retry_at = None;
            } else {
                entry.retry_at = Some(Instant::now() + RETRY_AFTER);
                ui.ctx().request_repaint_after(RETRY_AFTER);
            }
            entry.pending = None;
        }
        // A new message changes the order: ask again, the old ones stay.
        let retry = entry.retry_at.is_some_and(|at| Instant::now() >= at);
        if (entry.order != latest || retry) && entry.pending.is_none() {
            entry.order = latest;
            entry.retry_at = None;
            entry.pending = Some(fetch(app, channel));
        }
        entry.shown.clone()
    })
}

fn fetch(app: &AppCtx, channel: Uuid) -> Pending<Option<Vec<Message>>> {
    let http = app.client.http().clone();
    Pending::spawn(app.client, async move {
        http.messages(channel, &HistoryQuery::latest(FETCHED))
            .await
            .ok()
            .map(|page| page.messages)
    })
}

/// The lines of the last frame, for those that leave.
#[derive(Clone, Default)]
struct Lines(Vec<Uuid>);

/// `now`'s lines with those of `before` that are gone where they stood.
fn with_leaving(before: &[Uuid], now: &[Uuid]) -> Vec<Uuid> {
    let mut all = now.to_vec();
    for (i, id) in before.iter().enumerate() {
        if now.contains(id) {
            continue;
        }
        let above = before[..i].iter().rev();
        let above = above.filter_map(|id| all.iter().position(|at| at == id));
        let at = above.map(|at| at + 1).next().unwrap_or(0);
        all.insert(at, *id);
    }
    all
}

/// Draws the block `gap` under `y`; nothing without anything unread.
/// Returns the bottom.
pub(super) fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    (left, y, width): (f32, f32, f32),
    gap: f32,
) -> f32 {
    let server = detail.server.id;
    let (rows, more) = rows(unread(app, detail));
    let kept = Id::unique(("overview-missed-lines", server));
    let frame = ui.ctx().cumulative_frame_nr();
    let before: Option<(u64, Lines)> = ui.data(|d| d.get_temp(kept));
    // Back on the page after a while: nothing folds.
    let before = before.filter(|(at, _)| at + 1 >= frame);
    let known = before.is_some();
    let before = before.map(|(_, lines)| lines.0).unwrap_or_default();
    let ids: Vec<Uuid> = rows.iter().map(|r| r.channel).collect();
    let all = with_leaving(&before, &ids);
    if all.is_empty() {
        ui.data_mut(|d| d.insert_temp(kept, (frame, Lines::default())));
        return y;
    }
    let c = Theme::of(ui.ctx()).c;
    let block = |ui: &Ui| {
        let share = if ids.is_empty() { 0.0 } else { 1.0 };
        motion::list_shift(ui.ctx(), ("overview-missed", server), share)
    };
    // The heading folds with the last line.
    let share = block(ui);
    let heading = Block::single(ui, servers::overview_missed(), super::HEADING, c.text);
    let head_h = (gap + heading.height() + space::S1) * share;
    let at = pos2(left, y + head_h - heading.height() - space::S1);
    if share > 0.0 {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(share);
        heading.paint(&painter, at);
        super::heading_said(ui, "missed", servers::overview_missed(), at, &heading);
    }
    let mut y = y + head_h;

    let me = app.client.with_state(|s| s.me().map(|m| m.id));
    let names = app
        .client
        .with_state(|s| mentions::shown_names(&mentions::server_members(detail), s));
    let channels = app.client.with_state(mentions::known_channels);
    // The names stand in a column of their own, so that what was said lines
    // up.
    let widest = rows.iter().fold(0.0_f32, |w, row| {
        let name = Block::single(ui, &row.name, name_style(), c.text);
        w.max(name.width())
    });
    let name_w = widest.min(width * 0.3);
    let mut lines = Vec::new();
    for id in all {
        let row = rows.iter().find(|r| r.channel == id);
        let height = if row.is_some() { ROW } else { 0.0 };
        let shift = ("overview-missed", id);
        if row.is_some() && known && !before.contains(&id) {
            // A new line starts with no height.
            motion::list_shift(ui.ctx(), shift, 0.0);
        }
        let height = motion::list_shift(ui.ctx(), shift, height);
        let rect = Rect::from_min_size(pos2(left, y), vec2(width, ROW));
        let view = Rect::from_min_size(
            pos2(left - space::S2, y),
            vec2(width + 2.0 * space::S2, height),
        );
        match row {
            Some(row) => {
                let quote = (!row.hidden)
                    .then(|| messages(ui, app, id, row.latest))
                    .flatten();
                let quote = quote.unwrap_or_default();
                let quote: Vec<Message> = quote
                    .into_iter()
                    .filter(|m| !app.client.with_state(|s| s.blocks_user(m.author.id)))
                    .collect();
                let quote = quoted(&quote, row, me);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                child.set_clip_rect(view.intersect(ui.clip_rect()));
                let place = (rect, name_w);
                motion::pictured(&mut child, shift, rect.min, |ui| {
                    line_of(ui, app, server, row, quote, (&names, &channels), place);
                });
                lines.push(id);
            }
            None => {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                child.set_clip_rect(view.intersect(ui.clip_rect()));
                motion::left_over(&child, shift, rect.min, height / ROW);
                if height > 0.0 {
                    lines.push(id);
                }
            }
        }
        y += height;
    }
    ui.data_mut(|d| d.insert_temp(kept, (frame, Lines(lines))));
    if more > 0 {
        y = more_channels(ui, server, (left, y + space::S1), more);
    }
    y
}

fn name_style() -> text::TextStyle {
    text::BODY.weight(600.0)
}

type Names<'a> = (&'a HashMap<String, String>, &'a mentions::Channels);

/// One line: "# name", who wrote what, and how much is unread; under the
/// pointer "Als gelesen" in its place.
fn line_of(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    row: &Unread,
    quote: Option<&Message>,
    (names, channels): Names<'_>,
    (rect, name_w): (Rect, f32),
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let lit = rect.expand2(vec2(space::S2, 0.0));
    let response = common::click(ui, lit, Id::unique(("overview-missed", row.channel)));
    let button = Rect::from_center_size(
        pos2(rect.right() - control::XS / 2.0, rect.center().y),
        Vec2::splat(control::XS),
    );
    let salt = ("overview-read", row.channel);
    let builder = egui::UiBuilder::new().max_rect(button).id_salt(salt);
    let mut read = ui.new_child(builder);
    let read_id = read.next_auto_id();
    let held = ui.rect_contains_pointer(lit) || ui.memory(|m| m.has_focus(read_id));
    let fill = row_fill_held(&response, false, held);
    common::fill(ui.painter(), lit, theme.radius.sm, fill);
    common::focus_visible(ui, &response, lit, theme.radius.sm);
    let cy = rect.center().y;
    let icon = if row.kind == ChannelKind::Voice {
        Icon::Speaker
    } else {
        Icon::Hash
    };
    let at = pos2(rect.left(), cy - icons::MD / 2.0);
    icons::paint(ui.painter(), icon, at, icons::MD, c.muted);
    let x = rect.left() + icons::MD + space::S2;
    let name = line(ui, &row.name, name_style(), c.text, name_w);
    paint_mid(ui.painter(), &name, x, cy);

    // At the end the number, or while the line is in hand its button. It is
    // always there for the keyboard.
    let mut right = rect.right();
    let label = servers::overview_mark_read();
    if !held {
        read.multiply_opacity(0.0);
    }
    let look = IconButton::new(Icon::Check, label).at(button);
    if read.add(look).clicked() {
        app.client.mark_conversation_read(row.channel);
        return;
    }
    if row.mentions > 0 && !held {
        let count = row.mentions.min(i64::from(u32::MAX)) as u32;
        let badge = count_badge(ui.painter(), ui, pos2(right, cy + 9.0), count, None);
        right = badge.left();
    } else if held {
        right = button.left();
    } else if row.unread > 0 {
        let count = Block::single(ui, &row.unread.to_string(), text::META, c.muted);
        right -= count.width();
        paint_mid(ui.painter(), &count, right, cy);
    }

    let x = x + name_w + space::S4;
    let room = right - space::S3 - x;
    let mut said = servers::overview_new(row.unread.max(0) as u64);
    let quoted = if row.hidden {
        let words = servers::content_notice_hidden();
        if room > 40.0 {
            let words = line(ui, words, text::BODY, c.muted, room);
            paint_mid(ui.painter(), &words, x, cy);
        }
        Some(words.to_owned())
    } else {
        quote.map(|m| quote_of(ui, app, m, (names, channels), (x, cy, room)))
    };
    if let Some(quoted) = quoted {
        said = format!("{said}, {quoted}");
    }
    let spoken = format!("{}, {said}", common::channel_tag(row.kind, &row.name));
    crate::widgets::announce(&response, egui::Role::Link, &spoken);
    if response.clicked() {
        let open = if row.kind == ChannelKind::Voice {
            voice::chat::path(server, row.channel)
        } else {
            format!("/s/{server}/c/{}", row.channel)
        };
        app.nav.navigate(&open);
    }
}

/// "Jonas: Hört ihr gerade was Gutes?" from `x` on; returns it in words.
fn quote_of(
    ui: &Ui,
    app: &AppCtx,
    message: &Message,
    (names, channels): Names<'_>,
    (x, cy, room): (f32, f32, f32),
) -> String {
    let c = Theme::of(ui.ctx()).c;
    let text = poll::one_line(message, names, channels);
    let words = notify_rules::preview_text(&text, &message.attachments, message.gif.is_some());
    let (author, _) = author_shown(app, message.channel_id, &message.author);
    let bot = BotLabel::of(ui, message.author.kind());
    let bot_w = bot_label::width(bot.as_ref());
    if room > 40.0 + bot_w {
        let style = text::BODY.weight(500.0);
        let who = line(ui, &author, style, c.text, room * 0.5);
        paint_mid(ui.painter(), &who, x, cy);
        let mut at = x + who.width();
        if let Some(bot) = &bot {
            bot.paint(ui, pos2(at, cy));
            at += bot_w;
        }
        let at = at + space::S2;
        let rest = x + room - at;
        if rest > 16.0 {
            let words = line(ui, &words, text::BODY, c.muted, rest);
            paint_mid(ui.painter(), &words, at, cy);
        }
    }
    format!("{author}: {words}")
}

/// "x weitere Kanäle": opens the inbox on "Ungelesen" with only this
/// server (GEL-221). Returns its bottom.
fn more_channels(ui: &mut Ui, server: Uuid, (left, top): (f32, f32), count: usize) -> f32 {
    let c = Theme::of(ui.ctx()).c;
    let label = servers::overview_more_channels(count as u64);
    let words = Block::single(ui, &label, text::UI, c.muted);
    let rect = Rect::from_min_size(pos2(left, top), vec2(words.width(), control::XS));
    let id = Id::unique(("overview-more-channels", server));
    let response = ui.interact(rect.expand2(vec2(4.0, 0.0)), id, Sense::click());
    crate::widgets::announce(&response, egui::Role::Button, &label);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    common::focus_visible(ui, &response, rect.expand2(vec2(4.0, 0.0)), 4.0);
    let at = pos2(left, rect.center().y - words.height() / 2.0);
    let tint = response.hovered().then_some(c.text);
    words.paint_tinted(ui.painter(), at, tint);
    if response.clicked() {
        let view = super::super::overlays::InboxView::Unread {
            server: Some(server),
        };
        super::super::overlays::open_inbox(ui.ctx(), view);
    }
    rect.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unread(n: u128, mentions: i64, latest: i64) -> Unread {
        Unread {
            channel: Uuid::from_u128(n),
            name: format!("c{n}"),
            kind: ChannelKind::Text,
            place: n as usize,
            unread: 3,
            mentions,
            latest: Some(latest),
            read: Some(2),
            hidden: false,
        }
    }

    fn message(order: i64, mentions: &[Uuid]) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(order as u128),
            "channel_id": Uuid::from_u128(1),
            "author": {"id": Uuid::from_u128(7), "name": "tino", "avatar_url": null},
            "content": format!("m{order}"),
            "created_at": "2026-11-23T22:00:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": order,
            "mentions": mentions,
        }))
        .expect("message")
    }

    #[test]
    fn mentions_come_first_then_the_newest_and_six_at_most() {
        let latest = [10, 50, 5, 30, 40, 20, 1];
        let list = latest.iter().enumerate();
        let list = list.map(|(i, at)| unread(i as u128 + 1, i64::from(i == 2), *at));
        let (shown, more) = rows(list.collect());
        let ids: Vec<u128> = shown.iter().map(|u| u.channel.as_u128()).collect();
        assert_eq!(ids, [3, 2, 5, 4, 6, 1]);
        assert_eq!(more, 1);
    }

    #[test]
    fn a_line_quotes_the_mention_or_the_newest_unread() {
        let me = Uuid::from_u128(9);
        let page = [message(2, &[me]), message(3, &[me]), message(4, &[])];
        let order = |row: &Unread| quoted(&page, row, Some(me)).map(|m| m.created_order);
        assert_eq!(order(&unread(1, 1, 4)), Some(3));
        assert_eq!(order(&unread(1, 0, 4)), Some(4));
        let read = Unread {
            read: Some(4),
            ..unread(1, 0, 4)
        };
        assert_eq!(order(&read), None);
    }

    #[test]
    fn a_line_that_was_read_leaves_from_where_it_stood() {
        let id = Uuid::from_u128;
        let before = [id(1), id(2), id(3)];
        assert_eq!(with_leaving(&before, &[id(1), id(3)]), before);
        assert_eq!(with_leaving(&before, &[id(3)]), before);
        assert_eq!(with_leaving(&before, &[]), before);
        assert_eq!(with_leaving(&[], &[id(4)]), [id(4)]);
    }
}
