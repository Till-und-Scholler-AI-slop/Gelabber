//! The server's front door, `/s/{id}` (pages/CommunityOverview.tsx,
//! overview.css, GEL-69, GEL-75): the "Übersicht" bar with "Springen zu …",
//! a greeting, the server's welcome text (GEL-156), who is in which call with the way in, who is live, the
//! planned events (GEL-280), what was missed per text channel and voice channel chat (GEL-512) and what was
//! shared, under the notices of the user's handled reports (GEL-136). Who
//! is online stays the member panel's.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::{Local, Timelike, Utc};
use egui::text::LayoutJob;
use egui::{Color32, Id, Rect, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_call::VideoKey;
use gelabber_client::store::collation_key;
use gelabber_client::{
    Attachment, Author, ChannelKind, Client, HistoryQuery, JoinMode, Message, Permission,
    ServerDetail, SharedFile,
};
use gelabber_i18n::{servers, shell};
use uuid::Uuid;

use super::common::{self, line, paint_mid};
use super::first_steps::FirstSteps;
use super::state::{self, Missed, SharedFiles};
use super::welcome;
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::images::{Fit, ImageState, cover_uv};
use crate::platform::notify::rules as notify_rules;
use crate::screens::chat::emoji_codes::draft_to_wire;
use crate::screens::chat::mentions::{self, Member};
use crate::screens::chat::own_emoji::OwnEmoji;
use crate::screens::chat::{self, attachments, content, pictures, poll, text_file, time};
use crate::screens::settings::{prefs, themes};
use crate::screens::voice;
use crate::task::Pending;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Button, IconButton, hairline_h};

/// `.overview__body`: padding 24px 32px (GEL-75: compact).
const PAD_Y: f32 = 24.0;
const PAD_X: f32 = 32.0;
/// The "Geteilt" column, two tiles wide, and the gap between the columns
/// and the blocks.
const SIDE: f32 = 332.0;
const GAP: f32 = 24.0;
/// From this page width on, "Geteilt" has its own column (`@container
/// (min-width: 1000px)`); narrower, it follows "Verpasst".
const TWO_COLUMNS: f32 = 1000.0;
/// `.overview-stream`: a flat Live card, 334 wide, the picture 176 × 99 in
/// 8 of padding; gap 12 between cards.
const STREAM_W: f32 = 334.0;
const STREAM_PIC: Vec2 = vec2(176.0, 99.0);
const STREAM_GAP: f32 = 12.0;
/// `.overview-shared__tile`: 160 × 100 for pictures and files, gap 14 12.
const TILE: Vec2 = vec2(160.0, 100.0);
const TILE_GAP_X: f32 = 12.0;
const TILE_GAP_Y: f32 = 14.0;
/// `.overview-call`: a row of "Im Anruf", at least 52 high; at most this
/// many people per row, then "+n".
const CALL_ROW_H: f32 = 52.0;
const CALL_SHOWN: usize = 6;
/// "Verpasst": at most this many cards.
const MAX_CARDS: usize = 4;
/// The messages fetched per card: the most one shows.
const FETCHED: u32 = 5;
/// "Geteilt": asked for, and shown.
const SHARED_LIMIT: u32 = 12;
const SHARED_SHOWN: usize = 4;
/// After a failed fetch of a card's messages or of "Geteilt".
const RETRY_AFTER: Duration = Duration::from_secs(10);
/// The dark chips over pictures: rgba(14, 14, 16, .84).
const CHIP: Color32 = Color32::from_rgba_premultiplied(12, 12, 13, 214);
/// Text on those chips and on the streams' black.
const ON_DARK: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf2);
const H2: TextStyle = TextStyle::new(14.0, 600.0, 1.3);
const NAME: TextStyle = TextStyle::new(14.0, 600.0, 1.3);
const SMALL: TextStyle = TextStyle::new(13.0, 500.0, 1.3);

// ------------------------------------------------------------ pure logic

/// The part of the day the greeting names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Daytime {
    /// 05:00–10:59.
    Morning,
    /// 11:00–17:59.
    Day,
    /// 18:00–04:59.
    Evening,
}

pub fn daytime(hour: u32) -> Daytime {
    match hour {
        5..=10 => Daytime::Morning,
        11..=17 => Daytime::Day,
        _ => Daytime::Evening,
    }
}

/// "Guten Morgen, {name}" / "Guten Tag, {name}" / "Guten Abend, {name}".
pub fn greeting(name: &str, hour: u32) -> String {
    match daytime(hour) {
        Daytime::Morning => servers::overview_greeting_morning(name),
        Daytime::Day => servers::overview_greeting_day(name),
        Daytime::Evening => servers::overview_greeting_evening(name),
    }
}

/// An unread text channel, as its "Verpasst" card needs it.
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
    /// Behind a content notice not confirmed yet (GEL-264): the card says
    /// only that.
    pub hidden: bool,
}

/// The cards: channels with a mention first, then the newest message
/// first, at most [`MAX_CARDS`]; and how many channels were left out.
pub fn cards(mut list: Vec<Unread>) -> (Vec<Unread>, usize) {
    list.sort_by(|a, b| {
        (b.mentions > 0)
            .cmp(&(a.mentions > 0))
            .then(
                b.latest
                    .unwrap_or(i64::MIN)
                    .cmp(&a.latest.unwrap_or(i64::MIN)),
            )
            .then(a.place.cmp(&b.place))
    });
    let more = list.len().saturating_sub(MAX_CARDS);
    list.truncate(MAX_CARDS);
    (list, more)
}

/// How many messages a card shows and whether it is dimmed: 5 when only
/// one channel is unread; else a busy channel (10 or more unread, no
/// mention) shows 1, dimmed, and the others 2.
pub fn card_look(unread: i64, mentions: i64, single: bool) -> (usize, bool) {
    if single {
        (5, false)
    } else if unread >= 10 && mentions == 0 {
        (1, true)
    } else {
        (2, false)
    }
}

/// The newest of `page` (oldest first) after the read position, at most
/// `count`, oldest first.
pub fn unread_tail(page: &[Message], read: Option<i64>, count: usize) -> Vec<Message> {
    let unread: Vec<&Message> = page
        .iter()
        .filter(|m| read.is_none_or(|r| m.created_order > r))
        .collect();
    unread[unread.len().saturating_sub(count)..]
        .iter()
        .map(|m| (*m).clone())
        .collect()
}

/// "Geteilt": the files of messages no card shows, at most
/// [`SHARED_SHOWN`], newest first as the server sends them.
pub fn shared_shown(files: &[SharedFile], in_cards: &HashSet<Uuid>) -> Vec<SharedFile> {
    files
        .iter()
        .filter(|f| !in_cards.contains(&f.message_id))
        .take(SHARED_SHOWN)
        .cloned()
        .collect()
}

/// Whether a message reaches me: named or `@everyone` (`mentionsMe`).
pub fn mentions_me(m: &Message, me: Option<Uuid>) -> bool {
    m.mention_everyone || me.is_some_and(|me| m.mentions.contains(&me))
}

/// A picture the overview draws as one (`isImage`).
fn is_picture(att: &Attachment) -> bool {
    attachments::is_image(&att.content_type)
}

// ------------------------------------------------------------------ page

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid) {
    let theme = Theme::of(ui.ctx());
    crate::gradient::paint_page(ui.painter(), rect);
    let detail = app.client.with_state(|s| s.detail(server).cloned());
    // `ServerPage`: without the server, its error in place of the page.
    if detail.is_none() && load_error(ui, app, rect, server) {
        return;
    }
    let whiteboard = detail.as_ref().is_some_and(|d| d.server.whiteboard);
    if bar(ui, &theme, rect, whiteboard) {
        crate::screens::whiteboard::open(app, server);
    }
    let Some(detail) = detail else {
        skeleton(ui, rect);
        return;
    };

    let rooms = calls(app, &detail);
    let streams = streams(app, &detail);
    // Before the read state is in, "Alles gelesen." would not be known.
    let read_loaded = app.client.with_state(|s| {
        detail
            .channels
            .iter()
            .any(|ch| has_chat(ch.kind) && s.read.contains_key(&ch.id))
    });
    let forums_read = forums_read(app, &detail);
    let unread = unread_channels(app, &detail);
    let single = unread.len() == 1;
    let (cards, more_channels) = cards(unread);
    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 52.0), rect.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(body));
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt(("overview-scroll", server))
        .max_height(body.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let origin = ui.max_rect().min;
            let width = (body.width() - 2.0 * PAD_X).max(0.0);
            let left = origin.x + PAD_X;
            let top = origin.y + PAD_Y;
            // The cards come first: "Geteilt" leaves out what they show.
            let mut in_cards = HashSet::new();
            let fetched: Vec<Option<Vec<Message>>> = cards
                .iter()
                .map(|card| {
                    if card.hidden {
                        return None;
                    }
                    let (count, _) = card_look(card.unread, card.mentions, single);
                    let page = missed_messages(ui, app, card.channel, card.latest)?;
                    // As the chat folds them: whoever the user blocks is
                    // left out here, and counted in "x weitere".
                    let shown: Vec<Message> = unread_tail(&page, card.read, count)
                        .into_iter()
                        .filter(|m| !app.client.with_state(|s| s.blocks_user(m.author.id)))
                        .collect();
                    in_cards.extend(shown.iter().map(|m| m.id));
                    Some(shown)
                })
                .collect();
            let mut files = shared_files(ui, app, &detail);
            files.retain(|f| {
                app.client.with_state(|s| {
                    !s.blocks_user(f.author.id) && !s.content_hidden(server, f.channel_id)
                })
            });
            let shared = shared_shown(&files, &in_cards);
            let two = body.width() >= TWO_COLUMNS;
            let left_w = if two { width - SIDE - GAP } else { width };

            // Nothing missed: "Alles gelesen" beside the greeting, no
            // "Verpasst" box (GEL-75).
            let all_read = read_loaded && cards.is_empty() && forums_read;
            let top = notices(ui, app, &theme, (left, top, left_w));
            let top = join_requests(ui, app, &theme, server, (left, top, left_w));
            let steps = FirstSteps::of(ui, app, &detail);
            let mut y = greet(ui, app, &theme, (left, top, left_w), all_read);
            if let Some(mode) = detail.directory_join_mode {
                y = listed(ui, &theme, mode, (left, y + 10.0, left_w));
            }
            if all_read
                && steps.leave_the_hint()
                && detail.people() == 1
                && detail.server.may_invite()
            {
                y = alone(ui, &theme, &detail, left, y + 10.0, left_w);
            }
            y = welcome::show(ui, app, &detail, steps.shown(), (left, y, left_w), GAP);
            y = super::rules::link(ui, &detail, (left, y), GAP);
            y = steps.show(ui, app, &detail, (left, y, left_w), GAP);
            if !rooms.is_empty() {
                y = calls_block(ui, app, &theme, server, (left, y + GAP, left_w), &rooms);
            }
            if !streams.is_empty() {
                y = streams_block(ui, app, &theme, server, (left, y + GAP, left_w), &streams);
            }
            y = super::events::show(ui, app, &detail, (left, y, left_w), GAP);
            if !cards.is_empty() {
                y = missed(
                    ui,
                    app,
                    &theme,
                    &detail,
                    (left, y + GAP, left_w),
                    &cards,
                    &fetched,
                    more_channels,
                    single,
                );
            }
            if two && !shared.is_empty() {
                let side = shared_column(
                    ui,
                    app,
                    &theme,
                    &detail,
                    left + left_w + GAP,
                    top,
                    SIDE,
                    &shared,
                );
                y = y.max(side);
            } else if !shared.is_empty() {
                y = shared_column(ui, app, &theme, &detail, left, y + GAP, width, &shared);
            }
            ui.allocate_exact_size(
                Vec2::new(body.width(), y + PAD_Y - origin.y),
                egui::Sense::hover(),
            );
        });

    // A picture of a card shown large, as the chat shows it.
    let mut view = state::with(ui.ctx(), |s| s.lightbox.take());
    if let Some(from) = attachments::show_lightbox(ui.ctx(), app, &mut view) {
        open_message(ui, app, server, from.channel, from.message);
    }
    state::with(ui.ctx(), |s| {
        if s.lightbox.is_none() {
            s.lightbox = view;
        }
    });
    let mut view = state::with(ui.ctx(), |s| s.text_view.take());
    text_file::show(ui.ctx(), app, &mut view);
    state::with(ui.ctx(), |s| {
        if s.text_view.is_none() {
            s.text_view = view;
        }
    });

    // A server just created asks for its first invite once its page is up.
    let prompt = state::with(ui.ctx(), |s| {
        s.invite_prompt.take_if(|(id, _)| *id == server)
    });
    if let Some((id, name)) = prompt {
        super::dialogs::open_invite(ui.ctx(), id, &name);
    }
}

/// The bar: the chat icon and "Übersicht", then on the right the search
/// field look-alike with the quick switcher's shortcut, which opens it, and
/// the way to the whiteboard. Whether that was pressed.
fn bar(ui: &mut Ui, theme: &Theme, rect: Rect, whiteboard: bool) -> bool {
    let c = theme.c;
    let painter = ui.painter().clone();
    // `.community-overview__bar`: 52 from the left, after the channel
    // list's button.
    icons::paint(
        &painter,
        Icon::Chat,
        pos2(rect.left() + 52.0, rect.top() + 16.5),
        18.0,
        c.muted,
    );
    let title = Block::single(
        ui,
        servers::overview_label(),
        text::TITLE_SM.size(15.0),
        c.text,
    );
    let title_left = rect.left() + 52.0 + 18.0 + 10.0;
    paint_mid(&painter, &title, title_left, rect.top() + 25.5);
    hairline_h(
        &painter,
        theme,
        rect.left()..=rect.right(),
        rect.top() + 51.0,
    );

    // The member list's toggle at the end, as in a channel's header.
    let toggle = Rect::from_min_size(
        pos2(rect.right() - 16.0 - 32.0, rect.top() + 25.5 - 16.0),
        Vec2::splat(32.0),
    );
    chat::members_toggle(ui, toggle, Id::unique("overview-members"));
    let mut right = toggle.left() - 10.0;
    let start = title_left + title.width() + 16.0;
    let mut opened = false;
    if whiteboard {
        let label = gelabber_i18n::whiteboard::title();
        let button = || Button::new(label).small().icon(Icon::Whiteboard);
        let width = button().natural_width(ui);
        // Its label goes before the search field does.
        let named = right - width - 10.0 - start >= 140.0;
        let width = if named { width } else { 32.0 };
        let at = Rect::from_min_size(pos2(right - width, toggle.top()), vec2(width, 32.0));
        opened = if named {
            ui.put(at, button())
        } else {
            ui.add(IconButton::new(Icon::Whiteboard, label).secondary().at(at))
        }
        .clicked();
        right = at.left() - 10.0;
    }
    // `.overview-jump`: 248 × 32, the panel's fill, a hairline.
    let w = (right - start).min(248.0);
    if w < 140.0 {
        return opened;
    }
    let field = Rect::from_min_size(pos2(right - w, rect.top() + 25.5 - 16.0), vec2(w, 32.0));
    let response = common::click(ui, field, Id::unique("overview-search"));
    let label = shell::switcher_open();
    crate::widgets::announce(&response, egui::Role::Button, label);
    painter.rect(
        field,
        corner(theme.radius.md),
        c.panel,
        Stroke::new(
            1.0,
            if response.hovered() {
                c.border_strong
            } else {
                c.border
            },
        ),
        StrokeKind::Inside,
    );
    let cy = field.center().y;
    icons::paint(
        &painter,
        Icon::Search,
        pos2(field.left() + 10.0, cy - 7.5),
        15.0,
        c.muted,
    );
    let keys = format!("{} K", shell::keys_ctrl());
    let kbd = kbd(ui, &painter, &keys, field.right() - 6.0, cy, theme);
    let words = line(
        ui,
        label,
        TextStyle::new(13.0, 400.0, 1.3),
        if response.hovered() { c.text } else { c.muted },
        kbd.left() - 8.0 - (field.left() + 33.0),
    );
    paint_mid(&painter, &words, field.left() + 33.0, cy);
    common::focus_visible(ui, &response, field, theme.radius.md);
    if response.clicked() {
        super::overlays::open_switcher(ui.ctx());
    }
    opened
}

/// A `<kbd>`: 500 11px, padding 3 5, a strong hairline, radius 5, its
/// right edge at `right`.
fn kbd(ui: &Ui, painter: &egui::Painter, keys: &str, right: f32, cy: f32, theme: &Theme) -> Rect {
    let c = theme.c;
    let block = Block::single(ui, keys, TextStyle::new(11.0, 500.0, 1.0), c.muted);
    let r = Rect::from_min_max(
        pos2(right - block.width() - 12.0, cy - 9.5),
        pos2(right, cy + 9.5),
    );
    painter.rect_stroke(
        r,
        corner(5.0),
        Stroke::new(1.0, c.border_strong),
        StrokeKind::Inside,
    );
    paint_mid(painter, &block, r.left() + 6.0, cy);
    r
}

/// "Guten Abend, Rafi": 600 20px/1.25, -0.01em, and beside it, when
/// nothing was missed, the green "Alles gelesen" (`.overview-all-read`).
/// Returns the bottom.
fn greet(
    ui: &mut Ui,
    app: &AppCtx,
    theme: &Theme,
    (left, top, width): (f32, f32, f32),
    all_read: bool,
) -> f32 {
    let c = theme.c;
    let name = app
        .client
        .with_state(|s| s.me().map(|m| m.name.clone()))
        .unwrap_or_default();
    let words = greeting(&name, Local::now().hour());
    let style = text::TITLE.tracking(-0.01);
    let block = Block::wrapped(ui, &words, style, c.text, width);
    block.paint(ui.painter(), pos2(left, top));
    let r = Rect::from_min_size(pos2(left, top), block.size());
    let response = ui.interact(r, Id::unique("overview-greeting"), egui::Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, &words);
    let mut bottom = top + block.height();
    if !all_read {
        return bottom;
    }
    // The tag: 24 high, padding 0 10 0 8, the check 14, gap 6, 600 12px.
    let label = servers::overview_all_read();
    let tag_text = Block::single(ui, label, TextStyle::new(12.0, 600.0, 1.0), c.online_text);
    let tag_w = 8.0 + 14.0 + 6.0 + tag_text.width() + 10.0;
    let one_line = block.height() <= style.size * 1.25 + 1.0;
    let at = if one_line && left + block.width() + 12.0 + tag_w <= left + width {
        pos2(
            left + block.width() + 12.0,
            top + block.height() / 2.0 - 12.0,
        )
    } else {
        pos2(left, bottom + 8.0)
    };
    let tag = Rect::from_min_size(at, vec2(tag_w, 24.0));
    ui.painter()
        .rect_filled(tag, corner(12.0), mix(c.bg, c.online, 0.16));
    icons::paint(
        ui.painter(),
        Icon::Check,
        pos2(tag.left() + 8.0, tag.center().y - 7.0),
        14.0,
        c.online_text,
    );
    paint_mid(ui.painter(), &tag_text, tag.left() + 28.0, tag.center().y);
    let mark = ui.interact(tag, Id::unique("overview-all-read"), egui::Sense::hover());
    crate::widgets::announce(&mark, egui::Role::Label, label);
    bottom = bottom.max(tag.bottom());
    bottom
}

/// "In Entdecken gelistet · Beitritt offen" (`.overview-listed`, GEL-168).
/// Returns the bottom.
fn listed(ui: &mut Ui, theme: &Theme, mode: JoinMode, (left, top, width): (f32, f32, f32)) -> f32 {
    let words = crate::screens::discover::listed_notice(mode);
    let block = Block::wrapped(ui, words, text::META, theme.c.muted, width);
    let at = Rect::from_min_size(pos2(left, top), block.size());
    block.paint(ui.painter(), at.min);
    let line = ui.interact(at, Id::unique("overview-listed"), egui::Sense::hover());
    crate::widgets::announce(&line, egui::Role::Label, words);
    at.bottom()
}

/// "Hinweise" (GEL-136): one row per handled report, newest first, each
/// with "Ausblenden", on every server's overview until dismissed. Returns
/// where the greeting starts.
fn notices(ui: &mut Ui, app: &AppCtx, theme: &Theme, (left, top, width): (f32, f32, f32)) -> f32 {
    let list = app.client.with_state(|s| s.report_notices.clone());
    if list.is_empty() {
        return top;
    }
    let c = theme.c;
    let pad = 12.0;
    let inner = (width - 2.0 * pad).max(0.0);
    let title = gelabber_i18n::discovery::notices_title();
    let dismiss = gelabber_i18n::discovery::notices_dismiss();
    let button_w = Button::new(dismiss).small().natural_width(ui);
    let heading = Block::single(ui, title, H2, c.text);
    let rows: Vec<(Uuid, String, Block)> = list
        .iter()
        .map(|n| {
            let words = n.text();
            let block = Block::wrapped(
                ui,
                &words,
                text::BODY,
                c.text,
                (inner - 12.0 - button_w).max(40.0),
            );
            (n.id, words, block)
        })
        .collect();
    let row_h = |b: &Block| b.height().max(32.0);
    let height =
        pad + heading.height() + rows.iter().map(|(.., b)| 8.0 + row_h(b)).sum::<f32>() + pad;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
    ui.painter().rect(
        rect,
        corner(theme.radius.md),
        c.panel,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    heading.paint(ui.painter(), pos2(left + pad, top + pad));
    let head = ui.interact(
        Rect::from_min_size(pos2(left + pad, top + pad), heading.size()),
        Id::unique("overview-notices"),
        egui::Sense::hover(),
    );
    crate::widgets::announce(&head, egui::Role::Heading, title);
    let mut y = top + pad + heading.height();
    for (id, words, block) in &rows {
        y += 8.0;
        let h = row_h(block);
        let at = pos2(left + pad, y + (h - block.height()) / 2.0);
        block.paint(ui.painter(), at);
        let read = ui.interact(
            Rect::from_min_size(at, block.size()),
            Id::unique(("overview-notice", *id)),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&read, egui::Role::Label, words);
        let button = Rect::from_min_size(
            pos2(left + width - pad - button_w, y + h / 2.0 - 16.0),
            vec2(button_w, 32.0),
        );
        let response = ui.put(button, Button::new(dismiss).small().ghost());
        let described = words.clone();
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(described));
        if response.clicked() {
            app.client.dismiss_report_notice(*id);
        }
        y += h;
    }
    rect.bottom() + GAP
}

/// `JoinRequestsCard`: the requests to join that wait for the account's
/// answer, with the way to their queue (GEL-146); in the calls' card.
/// Returns where the greeting starts.
fn join_requests(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    server: Uuid,
    (left, top, width): (f32, f32, f32),
) -> f32 {
    let open = app.client.with_state(|s| s.open_join_requests(server));
    if open == 0 {
        return top;
    }
    let c = theme.c;
    let title = servers::overview_join_requests();
    let heading = Block::single(ui, title, H2, c.text);
    heading.paint(ui.painter(), pos2(left, top));
    let head = ui.interact(
        Rect::from_min_size(pos2(left, top), heading.size()),
        Id::unique("overview-join-requests"),
        egui::Sense::hover(),
    );
    crate::widgets::announce(&head, egui::Role::Heading, title);
    let card = Rect::from_min_size(
        pos2(left, top + heading.height() + 10.0),
        vec2(width, CALL_ROW_H),
    );
    ui.painter().rect(
        card,
        corner(theme.radius.lg),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let middle = card.center().y;
    icons::paint(
        ui.painter(),
        Icon::UserPlus,
        pos2(card.left() + 16.0, middle - 8.0),
        16.0,
        c.muted,
    );
    let button = Button::new(servers::overview_join_requests_open()).small();
    let button_w = button.natural_width(ui);
    let at = Rect::from_min_size(
        pos2(card.right() - 12.0 - button_w, middle - 16.0),
        vec2(button_w, 32.0),
    );
    let words = servers::overview_join_requests_waiting(open);
    let text_left = card.left() + 16.0 + 16.0 + 8.0;
    let room = (at.left() - 16.0 - text_left).max(0.0);
    let block = line(ui, &words, text::UI, c.text, room);
    let text_at = pos2(text_left, middle - block.height() / 2.0);
    block.paint(ui.painter(), text_at);
    let read = ui.interact(
        Rect::from_min_size(text_at, block.size()),
        Id::unique("overview-join-requests-waiting"),
        egui::Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Label, &words);
    let response = ui.put(at, button);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_description(words));
    if response.clicked() {
        app.nav
            .navigate(&crate::platform::notify::rules::join_requests_path(server));
    }
    card.bottom() + GAP
}

/// `.overview-alone`: "Noch keine weiteren Mitglieder." (muted 13px) and
/// "Einladen", side by side where they fit. Returns the bottom.
fn alone(
    ui: &mut Ui,
    theme: &Theme,
    detail: &ServerDetail,
    left: f32,
    top: f32,
    width: f32,
) -> f32 {
    let words = servers::overview_alone();
    let block = Block::wrapped(
        ui,
        words,
        TextStyle::new(13.0, 400.0, 1.45),
        theme.c.muted,
        width,
    );
    let button_w = Button::new(servers::overview_invite())
        .small()
        .natural_width(ui);
    let beside = block.width() + 12.0 + button_w <= width;
    let row_h = if beside {
        32.0_f32.max(block.height())
    } else {
        block.height()
    };
    let text_at = pos2(left, top + (row_h - block.height()) / 2.0);
    block.paint(ui.painter(), text_at);
    let response = ui.interact(
        Rect::from_min_size(text_at, block.size()),
        Id::unique("overview-alone"),
        egui::Sense::hover(),
    );
    crate::widgets::announce(&response, egui::Role::Label, words);
    let button = if beside {
        Rect::from_min_size(
            pos2(left + block.width() + 12.0, top + row_h / 2.0 - 16.0),
            vec2(button_w, 32.0),
        )
    } else {
        Rect::from_min_size(pos2(left, top + row_h + 8.0), vec2(button_w, 32.0))
    };
    if ui
        .put(button, Button::new(servers::overview_invite()).small())
        .clicked()
    {
        super::dialogs::open_invite(ui.ctx(), detail.server.id, &detail.server.name);
    }
    button.bottom().max(top + row_h)
}

// --------------------------------------------------------------- im call

/// Someone in a call of "Im Anruf".
struct Seated {
    id: Uuid,
    /// As the viewer sees them in the server (GEL-91).
    name: String,
    /// The account's name, for the avatar's initials.
    account: String,
    avatar: Option<String>,
    me: bool,
}

/// A voice channel with someone in it, for "Im Anruf".
struct CallRoom {
    channel: Uuid,
    name: String,
    /// Who sits there, by name as the sidebar.
    people: Vec<Seated>,
    /// Someone there shares a screen.
    live: bool,
    /// The user's own call.
    mine: bool,
    /// The user is in another call: joining switches.
    elsewhere: bool,
    /// The user may join voice channels (`join_voice`).
    allowed: bool,
}

/// "Im Anruf"'s order (`callRooms`, overview.ts): the user's own call first,
/// then the fullest, then the sidebar's order. `rooms` holds per room in
/// the sidebar's order whether it is the own call and how many sit there;
/// returns their indices.
pub fn call_order(rooms: &[(bool, usize)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rooms.len()).collect();
    order.sort_by(|&a, &b| {
        rooms[b]
            .0
            .cmp(&rooms[a].0)
            .then(rooms[b].1.cmp(&rooms[a].1))
            .then(a.cmp(&b))
    });
    order
}

/// The server's voice channels with someone in them, as [`call_order`]
/// sorts them.
fn calls(app: &AppCtx, detail: &ServerDetail) -> Vec<CallRoom> {
    let server = detail.server.id;
    let call = app.call.state();
    let voice_rooms: Vec<Uuid> = super::channel_sidebar::channel_order(detail)
        .into_iter()
        .filter(|id| {
            detail
                .channels
                .iter()
                .any(|c| c.id == *id && c.kind == ChannelKind::Voice)
        })
        .collect();
    let rooms: Vec<CallRoom> = app.client.with_state(|s| {
        voice_rooms
            .into_iter()
            .filter_map(|channel| {
                let room = voice::session::build(s, &call, server, channel)?;
                if room.occupants.is_empty() {
                    return None;
                }
                let mut people: Vec<(Uuid, Seated)> = room
                    .occupants
                    .iter()
                    .map(|p| {
                        let seated = Seated {
                            id: p.id,
                            name: p.name.clone(),
                            account: p.account.clone(),
                            avatar: p.avatar.clone(),
                            me: p.me,
                        };
                        (p.id, seated)
                    })
                    .collect();
                people.sort_by_cached_key(|(id, p)| (collation_key(&p.name), *id));
                let people = people.into_iter().map(|(_, p)| p).collect();
                Some(CallRoom {
                    channel,
                    name: room.channel_name.clone(),
                    people,
                    live: room.occupants.iter().any(|p| p.live),
                    mine: room.here,
                    elsewhere: room.elsewhere,
                    allowed: room.allowed,
                })
            })
            .collect()
    });
    let keys: Vec<(bool, usize)> = rooms.iter().map(|r| (r.mine, r.people.len())).collect();
    let mut slots: Vec<Option<CallRoom>> = rooms.into_iter().map(Some).collect();
    call_order(&keys)
        .into_iter()
        .filter_map(|i| slots[i].take())
        .collect()
}

/// One row's parts, laid out before the card is painted.
struct CallLayout {
    name: Block,
    live: Option<Block>,
    count: Block,
    /// Each person's avatar rect and name block, and "+n".
    people: Vec<(Rect, Block)>,
    more: Option<(Block, Rect)>,
    actions: f32,
    height: f32,
}

/// `.overview-calls` (GEL-75): "Im Anruf" and one card, a row per voice
/// channel: the speaker and the channel (≤ 240 wide), LIVE, the count; who
/// sits there (24 px avatars, at most [`CALL_SHOWN`], wrapping); on the
/// right "Beitreten" ("Hierher wechseln" from another call), "Du bist hier"
/// and "Öffnen" in the own call, only "Öffnen" without `join_voice`.
/// Narrower than 560 the people go under the channel. Returns the bottom.
fn calls_block(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    server: Uuid,
    at: (f32, f32, f32),
    rooms: &[CallRoom],
) -> f32 {
    let c = theme.c;
    let (left, top, width) = at;
    let h2 = Block::single(ui, servers::overview_calls(), H2, c.text);
    h2.paint(ui.painter(), pos2(left, top));
    let card_top = top + h2.height() + 10.0;
    let narrow = width <= 560.0;
    let inner_l = left + 16.0;
    let inner_r = left + width - 12.0;

    // The way in on the right, per row: its width.
    let action_w = |room: &CallRoom| -> f32 {
        if room.mine {
            let here = Block::single(
                ui,
                servers::overview_call_here(),
                TextStyle::new(12.0, 400.0, 1.3),
                c.muted,
            );
            here.width()
                + 10.0
                + Button::new(servers::overview_open())
                    .small()
                    .natural_width(ui)
        } else if room.allowed {
            Button::new(join_label(room))
                .small()
                .icon(Icon::Speaker)
                .natural_width(ui)
        } else {
            Button::new(servers::overview_open())
                .small()
                .natural_width(ui)
        }
    };

    let mut layouts = Vec::with_capacity(rooms.len());
    let mut y = card_top;
    for room in rooms {
        let actions = action_w(room);
        // The head: the channel's name up to 240 with its parts.
        let count = Block::single(
            ui,
            &servers::overview_call_people(room.people.len() as u64),
            TextStyle::new(12.0, 400.0, 1.3),
            c.muted,
        );
        let live = room.live.then(|| {
            Block::single(
                ui,
                "LIVE",
                TextStyle::new(10.0, 700.0, 1.0).tracking(0.04),
                c.on_live,
            )
        });
        let extras = 8.0 + count.width() + live.as_ref().map_or(0.0, |b| 8.0 + b.width() + 12.0);
        let name_max = (240.0 - 16.0 - 8.0 - extras)
            .min(inner_r - actions - 16.0 - inner_l - 24.0 - extras)
            .max(40.0);
        let name = line(ui, &room.name, NAME, c.text, name_max);
        let head_w = 16.0 + 8.0 + name.width() + extras;
        // Who sits there: beside the head, or on its own line when narrow.
        let (px0, px1) = if narrow {
            (inner_l, inner_r)
        } else {
            (inner_l + head_w + 16.0, inner_r - actions - 16.0)
        };
        let shown = room.people.len().min(CALL_SHOWN);
        let rest = room.people.len() - shown;
        let mut chips: Vec<(f32, Block)> = room.people[..shown]
            .iter()
            .map(|p| {
                let shown_name = if p.me {
                    servers::overview_you()
                } else {
                    p.name.as_str()
                };
                let block = line(ui, shown_name, SMALL, c.text, 140.0 - 30.0);
                (24.0 + 6.0 + block.width(), block)
            })
            .collect();
        let more = (rest > 0).then(|| {
            Block::single(
                ui,
                &servers::overview_call_more(rest as u64),
                TextStyle::new(12.0, 500.0, 1.3),
                c.muted,
            )
        });
        // Wrap the chips into lines of 24, 6 apart.
        let mut placed: Vec<(f32, usize)> = Vec::new();
        let (mut x, mut line_no) = (px0, 0usize);
        let mut place = |w: f32| -> (f32, usize) {
            if x > px0 && x + w > px1 {
                x = px0;
                line_no += 1;
            }
            let at = (x, line_no);
            x += w + 12.0;
            at
        };
        for (w, _) in &chips {
            placed.push(place(*w));
        }
        let more_at = more.as_ref().map(|b| place(b.width()));
        let lines = placed
            .iter()
            .map(|p| p.1)
            .chain(more_at.map(|p| p.1))
            .max()
            .map_or(0, |l| l + 1) as f32;
        let people_h = if lines > 0.0 {
            lines * 24.0 + (lines - 1.0) * 6.0
        } else {
            0.0
        };
        let (height, people_top) = if narrow {
            let h = 8.0 + 32.0 + 8.0 + people_h + 8.0;
            (h.max(CALL_ROW_H), y + 8.0 + 32.0 + 8.0)
        } else {
            let h = (people_h.max(32.0) + 16.0).max(CALL_ROW_H);
            (h, y + (h - people_h) / 2.0)
        };
        let people: Vec<(Rect, Block)> = chips
            .drain(..)
            .zip(placed)
            .map(|((_, block), (x, l))| {
                let rect =
                    Rect::from_min_size(pos2(x, people_top + l as f32 * 30.0), Vec2::splat(24.0));
                (rect, block)
            })
            .collect();
        let more = more.zip(more_at).map(|(block, (x, l))| {
            let rect = Rect::from_min_size(
                pos2(x, people_top + l as f32 * 30.0),
                vec2(block.width(), 24.0),
            );
            (block, rect)
        });
        layouts.push(CallLayout {
            name,
            live,
            count,
            people,
            more,
            actions,
            height,
        });
        y += height;
    }
    let card = Rect::from_min_max(pos2(left, card_top), pos2(left + width, y));
    ui.painter().rect(
        card,
        corner(theme.radius.lg),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );

    let mut y = card_top;
    for (i, (room, lay)) in rooms.iter().zip(&layouts).enumerate() {
        let painter = ui.painter().clone();
        if i > 0 {
            hairline_h(&painter, theme, (left + 1.0)..=(left + width - 1.0), y);
        }
        let row = Rect::from_min_size(pos2(left, y), vec2(width, lay.height));
        let head_cy = if narrow {
            y + 8.0 + 16.0
        } else {
            row.center().y
        };
        let mut x = inner_l;
        icons::paint(
            &painter,
            Icon::Speaker,
            pos2(x, head_cy - 8.0),
            16.0,
            c.online_text,
        );
        x += 16.0 + 8.0;
        let name = &lay.name;
        paint_mid(&painter, name, x, head_cy);
        let response = ui.interact(
            Rect::from_min_size(pos2(x, head_cy - 10.0), vec2(name.width(), 20.0)),
            Id::unique(("overview-call", room.channel)),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&response, egui::Role::Label, &room.name);
        x += name.width() + 8.0;
        if let Some(live) = &lay.live {
            let tag = Rect::from_min_size(pos2(x, head_cy - 9.0), vec2(live.width() + 12.0, 18.0));
            painter.rect_filled(tag, corner(4.0), c.live);
            paint_mid(&painter, live, tag.left() + 6.0, head_cy);
            x = tag.right() + 8.0;
        }
        paint_mid(&painter, &lay.count, x, head_cy);

        for ((rect, block), person) in lay.people.iter().zip(&room.people) {
            common::avatar(
                ui,
                app.images,
                *rect,
                Some(person.id),
                &person.account,
                person.avatar.as_deref(),
                10.0,
                1.0,
                c.surface,
            );
            paint_mid(&painter, block, rect.right() + 6.0, rect.center().y);
        }
        if let Some((block, rect)) = &lay.more {
            paint_mid(&painter, block, rect.left(), rect.center().y);
        }

        // The way in, right-aligned and centred on the head.
        let mut ax = inner_r - lay.actions;
        let button_at =
            |x: f32, w: f32| Rect::from_min_size(pos2(x, head_cy - 16.0), vec2(w, 32.0));
        let open = |app: &mut AppCtx| {
            app.nav.navigate(&format!("/s/{server}/c/{}", room.channel));
        };
        if room.mine {
            let here = Block::single(
                ui,
                servers::overview_call_here(),
                TextStyle::new(12.0, 400.0, 1.3),
                c.muted,
            );
            paint_mid(&painter, &here, ax, head_cy);
            ax += here.width() + 10.0;
            let button = Button::new(servers::overview_open()).small();
            let w = button.natural_width(ui);
            if ui.put(button_at(ax, w), button).clicked() {
                open(app);
            }
        } else if room.allowed {
            let button = Button::new(join_label(room))
                .small()
                .primary()
                .icon(Icon::Speaker);
            let w = button.natural_width(ui);
            if ui.put(button_at(ax, w), button).clicked() {
                // As "Beitreten" on the voice page: the page opens and the
                // call starts.
                open(app);
                voice::session::join(ui.ctx(), app, server, room.channel);
            }
        } else {
            let button = Button::new(servers::overview_open()).small();
            let w = button.natural_width(ui);
            if ui.put(button_at(ax, w), button).clicked() {
                open(app);
            }
        }
        y += lay.height;
    }
    y
}

/// "Beitreten", or "Hierher wechseln" from another call (as the voice page).
fn join_label(room: &CallRoom) -> &'static str {
    if room.elsewhere {
        gelabber_i18n::voice::room_switch_here()
    } else {
        servers::overview_join()
    }
}

// --------------------------------------------------------------- streams

/// Someone live with a screen in one of the server's voice channels.
struct Stream {
    owner: Uuid,
    channel: Uuid,
    /// The voice channel's name, under the person's.
    channel_name: String,
    /// The member as the viewer sees them in the server (GEL-91).
    name: String,
    /// The account's name, for the avatar's initials.
    account: String,
    avatar: Option<String>,
    own: bool,
    /// This client sits in that call.
    here: bool,
    /// The user may join voice channels (`join_voice`).
    allowed: bool,
    viewers: usize,
    key: Option<VideoKey>,
}

/// Who is live in the server's voice channels (the roster's live map, the
/// own Live from the call), in the sidebar's order.
fn streams(app: &AppCtx, detail: &ServerDetail) -> Vec<Stream> {
    let server = detail.server.id;
    let call = app.call.state();
    let rooms: Vec<Uuid> = super::channel_sidebar::channel_order(detail)
        .into_iter()
        .filter(|id| {
            detail
                .channels
                .iter()
                .any(|c| c.id == *id && c.kind == ChannelKind::Voice)
        })
        .collect();
    app.client.with_state(|s| {
        let mut out = Vec::new();
        for channel in rooms {
            let Some(room) = voice::session::build(s, &call, server, channel) else {
                continue;
            };
            let channel_name = detail
                .channels
                .iter()
                .find(|c| c.id == channel)
                .map(|c| c.name().to_owned())
                .unwrap_or_default();
            for p in room.occupants.iter().filter(|p| p.live) {
                let share = room.shares.iter().find(|pic| pic.id.user == p.id);
                let key = share
                    .and_then(|pic| pic.key)
                    .or_else(|| (p.me && room.here).then(|| VideoKey::live(p.id)));
                out.push(Stream {
                    owner: p.id,
                    channel,
                    channel_name: channel_name.clone(),
                    name: p.name.clone(),
                    account: p.account.clone(),
                    avatar: p.avatar.clone(),
                    own: p.me,
                    here: room.here,
                    allowed: room.allowed,
                    viewers: voice::watchers::count(&room, p.id),
                    key,
                });
            }
        }
        out
    })
}

/// `.overview-streams` (GEL-75): flat cards of [`STREAM_W`], as many per
/// row as fit, gap 12. Each the 16:9 picture on the left (the video where
/// the call has it, else the owner's avatar) with LIVE and the viewers on
/// it; beside it the avatar and name, the voice channel, and "Zuschauen"
/// ("Öffnen" for the own). `at` is the column's left, top and width;
/// returns the bottom.
fn streams_block(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    server: Uuid,
    at: (f32, f32, f32),
    streams: &[Stream],
) -> f32 {
    let c = theme.c;
    let (left, top, width) = at;
    let cols = (((width + STREAM_GAP) / (STREAM_W + STREAM_GAP)).floor() as usize).max(1);
    let card_w = STREAM_W.min(width);
    let card_h = STREAM_PIC.y + 16.0;
    let radius = theme.radius.md;
    for (i, st) in streams.iter().enumerate() {
        let at = pos2(
            left + (i % cols) as f32 * (STREAM_W + STREAM_GAP),
            top + (i / cols) as f32 * (card_h + STREAM_GAP),
        );
        let card = Rect::from_min_size(at, vec2(card_w, card_h));
        let pic = Rect::from_min_size(at + vec2(8.0, 8.0), STREAM_PIC);
        let id = Id::unique(("overview-stream", st.owner));
        let response = common::click(ui, card, id);
        let label = if st.own {
            servers::overview_own_screen().to_owned()
        } else {
            servers::overview_watch(&st.name)
        };
        crate::widgets::announce(&response, egui::Role::Button, &label);
        let painter = ui.painter().clone();
        painter.rect(
            card,
            corner(theme.radius.lg),
            c.surface,
            Stroke::new(
                1.0,
                if response.hovered() {
                    c.border_strong
                } else {
                    c.border
                },
            ),
            StrokeKind::Inside,
        );
        // The video only where the call already has it: the own screen, or a
        // Live watched in the call this client is in. Else the Live's
        // preview picture (GEL-222) or the avatar.
        let frame = st
            .key
            .filter(|_| st.here)
            .and_then(|key| app.call.frame(key).map(|f| (key, f)));
        match frame {
            Some((key, frame)) => {
                painter.rect_filled(pic, corner(radius), Color32::BLACK);
                let fit = voice::video::Fit::Cover;
                voice::video::request_fit(ui, app.call, key, pic, Some(&frame), fit, 15);
                if !st.own {
                    voice::video::received(ui, pic);
                }
                voice::video::paint(ui, id.with("video"), pic, frame, fit, false, radius);
            }
            None => {
                // `.overview-stream__stand-in`: the avatar on the panel.
                painter.rect_filled(pic, corner(radius), c.panel);
                let live = (server, st.channel, st.owner);
                let preview = (!st.own && ui.is_rect_visible(pic))
                    .then(|| voice::live_preview::texture(ui.ctx(), app.client, live))
                    .flatten();
                if let Some(preview) = preview {
                    voice::live_preview::cover(&painter, pic, radius, &preview);
                } else {
                    let avatar = Rect::from_center_size(pic.center(), Vec2::splat(48.0));
                    common::avatar(
                        ui,
                        app.images,
                        avatar,
                        Some(st.owner),
                        &st.account,
                        st.avatar.as_deref(),
                        16.0,
                        1.0,
                        c.panel,
                    );
                }
            }
        }
        // LIVE: the live fill, 700 10px, 18 high, radius 4.
        let live = Block::single(
            ui,
            "LIVE",
            TextStyle::new(10.0, 700.0, 1.0).tracking(0.04),
            c.on_live,
        );
        let tag = Rect::from_min_size(
            pos2(pic.left() + 6.0, pic.top() + 6.0),
            vec2(live.width() + 12.0, 18.0),
        );
        painter.rect_filled(tag, corner(4.0), c.live);
        paint_mid(&painter, &live, tag.left() + 6.0, tag.center().y);
        // The viewers: the eye and the count on a dark chip.
        let count = Block::single(
            ui,
            &st.viewers.to_string(),
            TextStyle::new(11.0, 600.0, 1.0),
            ON_DARK,
        );
        let chip = Rect::from_min_max(
            pos2(
                pic.right() - 6.0 - (6.0 + 12.0 + 4.0 + count.width() + 6.0),
                pic.top() + 6.0,
            ),
            pos2(pic.right() - 6.0, pic.top() + 24.0),
        );
        painter.rect_filled(chip, corner(4.0), CHIP);
        icons::paint(
            &painter,
            Icon::Eye,
            pos2(chip.left() + 6.0, chip.center().y - 6.0),
            12.0,
            ON_DARK,
        );
        paint_mid(&painter, &count, chip.left() + 22.0, chip.center().y);
        let viewers = servers::overview_viewers(st.viewers as u64);
        ui.interact(chip, id.with("viewers"), egui::Sense::hover())
            .on_hover_text(&viewers)
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &viewers));

        // Beside it: the avatar 20 and the name ("Du" for the own), the
        // voice channel, and the button at the bottom.
        let x = pic.right() + 12.0;
        let info_w = (card.right() - 8.0 - x).max(0.0);
        let y0 = pic.top() + 2.0;
        common::avatar(
            ui,
            app.images,
            Rect::from_min_size(pos2(x, y0), Vec2::splat(20.0)),
            Some(st.owner),
            &st.account,
            st.avatar.as_deref(),
            9.0,
            1.0,
            c.surface,
        );
        let shown = if st.own {
            servers::overview_you()
        } else {
            st.name.as_str()
        };
        let name = line(
            ui,
            shown,
            TextStyle::new(14.0, 600.0, 1.2),
            c.text,
            info_w - 27.0,
        );
        paint_mid(&painter, &name, x + 27.0, y0 + 10.0);
        let cy = y0 + 20.0 + 5.0 + 8.0;
        icons::paint(&painter, Icon::Speaker, pos2(x, cy - 6.5), 13.0, c.muted);
        let room = line(
            ui,
            &st.channel_name,
            TextStyle::new(12.0, 400.0, 1.3),
            c.muted,
            info_w - 18.0,
        );
        paint_mid(&painter, &room, x + 18.0, cy);
        // `.overview-stream__go`: 30 high, padding 0 12, radius md; the
        // accent for "Zuschauen", the panel with a strong hairline for
        // "Öffnen".
        let go_label = if st.own {
            servers::overview_open()
        } else {
            servers::overview_watch_short()
        };
        let go_color = if st.own { c.text } else { c.accent_ink };
        let go_text = Block::single(ui, go_label, TextStyle::new(13.0, 600.0, 1.0), go_color);
        let icon_w = if st.own { 0.0 } else { 14.0 + 6.0 };
        let go = Rect::from_min_size(
            pos2(x, pic.bottom() - 2.0 - 30.0),
            vec2(12.0 + icon_w + go_text.width() + 12.0, 30.0),
        );
        if st.own {
            painter.rect(
                go,
                corner(radius),
                c.panel,
                Stroke::new(1.0, c.border_strong),
                StrokeKind::Inside,
            );
        } else {
            theme
                .accent_fill()
                .paint(&painter, go, corner(radius), Stroke::NONE);
            icons::paint(
                &painter,
                Icon::Eye,
                pos2(go.left() + 12.0, go.center().y - 7.0),
                14.0,
                go_color,
            );
        }
        paint_mid(&painter, &go_text, go.left() + 12.0 + icon_w, go.center().y);
        common::focus_visible(ui, &response, card, theme.radius.lg);
        if response.clicked() {
            // Outside a call this joins it with the Live watched from the
            // start; in another call only the page opens.
            if !st.own && !st.here && st.allowed {
                voice::hint::join_to_watch(ui.ctx(), app, server, st.channel, &[st.owner]);
            } else {
                app.nav.navigate(&format!("/s/{server}/c/{}", st.channel));
            }
        }
    }
    let rows = streams.len().div_ceil(cols) as f32;
    top + rows * card_h + (rows - 1.0).max(0.0) * STREAM_GAP
}

// -------------------------------------------------------------- verpasst

/// A channel with a chat: a text channel, or a voice channel's beside its
/// stage (GEL-211), which the overview counts alike (GEL-512).
fn has_chat(kind: ChannelKind) -> bool {
    matches!(kind, ChannelKind::Text | ChannelKind::Voice)
}

/// Where a card leads: the channel, a voice channel's page with its chat
/// open (`voice::chat::path`).
fn card_path(server: Uuid, card: &Unread) -> String {
    if card.kind == ChannelKind::Voice {
        voice::chat::path(server, card.channel)
    } else {
        format!("/s/{server}/c/{}", card.channel)
    }
}

/// Whether no followed post has unread replies: the sidebar counts them at
/// their forum, no card does.
fn forums_read(app: &AppCtx, detail: &ServerDetail) -> bool {
    let now = Utc::now();
    app.client.with_state(|s| {
        let mut forums = detail.channels.iter().filter(|ch| ch.kind.holds_posts());
        forums.all(|forum| s.channel_badge(forum.id, now).count == 0)
    })
}

/// The server's unread text channels and voice channel chats, as the
/// sidebar marks them.
fn unread_channels(app: &AppCtx, detail: &ServerDetail) -> Vec<Unread> {
    let now = Utc::now();
    let order = super::channel_sidebar::channel_order(detail);
    app.client.with_state(|s| {
        detail
            .channels
            .iter()
            .filter(|ch| has_chat(ch.kind))
            .filter_map(|ch| {
                let badge = s.channel_badge(ch.id, now);
                if badge.count == 0 && !badge.dot {
                    return None;
                }
                let read = s.read.get(&ch.id)?;
                Some(Unread {
                    channel: ch.id,
                    name: ch.name().to_owned(),
                    kind: ch.kind,
                    place: order
                        .iter()
                        .position(|id| *id == ch.id)
                        .unwrap_or(usize::MAX),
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

/// The newest messages of `channel`, oldest first: from a loaded history
/// that has the newest one, else fetched once per `latest` order.
fn missed_messages(
    ui: &Ui,
    app: &AppCtx,
    channel: Uuid,
    latest: Option<i64>,
) -> Option<Vec<Message>> {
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
            pending: Some(fetch_messages(app, channel)),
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
            entry.pending = Some(fetch_messages(app, channel));
        }
        entry.shown.clone()
    })
}

fn fetch_messages(app: &AppCtx, channel: Uuid) -> Pending<Option<Vec<Message>>> {
    let http = app.client.http().clone();
    Pending::spawn(app.client, async move {
        http.messages(channel, &HistoryQuery::latest(FETCHED))
            .await
            .ok()
            .map(|page| page.messages)
    })
}

/// "Verpasst": its heading, the cards, and how many channels more are
/// unread; only drawn with cards (nothing missed is "Alles gelesen" by the
/// greeting). `at` is the column's left, top and width;
/// returns the bottom.
#[allow(clippy::too_many_arguments)]
fn missed(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    detail: &ServerDetail,
    at: (f32, f32, f32),
    cards: &[Unread],
    fetched: &[Option<Vec<Message>>],
    more_channels: usize,
    single: bool,
) -> f32 {
    let c = theme.c;
    let (left, top, width) = at;
    let h2 = Block::single(ui, servers::overview_missed(), H2, c.text);
    h2.paint(ui.painter(), pos2(left, top));
    let mut y = top + h2.height() + 10.0;
    let names = app
        .client
        .with_state(|s| mentions::shown_names(&mentions::server_members(detail), s));
    let roles = content::role_tags(detail);
    let channels = app.client.with_state(mentions::known_channels);
    let me = app.client.with_state(|s| s.me().map(|m| m.id));
    let own = OwnEmoji {
        list: &detail.emoji,
        images: app.images,
    };
    let spoilers_shown = spoilers_shown(ui, detail);
    for (i, card) in cards.iter().enumerate() {
        let messages = fetched.get(i).cloned().flatten();
        y = missed_card(
            ui,
            app,
            theme,
            detail.server.id,
            (left, y, width),
            card,
            messages.as_deref(),
            i == 0 && detail.server.can(Permission::SendMessages),
            single,
            (&names, &roles, &channels, own, me, spoilers_shown),
        );
        y += 8.0;
    }
    y -= 8.0;
    if more_channels > 0 {
        y += 8.0;
        y = more_channels_button(ui, theme, detail.server.id, (left, y), more_channels);
    }
    y
}

/// "x weitere Kanäle": opens the inbox on "Ungelesen" with only this
/// server (GEL-221). Returns its bottom.
fn more_channels_button(
    ui: &mut Ui,
    theme: &Theme,
    server: Uuid,
    (left, top): (f32, f32),
    count: usize,
) -> f32 {
    let c = theme.c;
    let label = servers::overview_more_channels(count as u64);
    let words = Block::single(ui, &label, SMALL.line_height(1.4), c.muted);
    let rect = Rect::from_min_size(pos2(left, top), words.size());
    let response = ui.interact(
        rect.expand(2.0),
        Id::unique(("gelabber-overview-more-channels", server)),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    crate::screens::shell::common::focus_visible(ui, &response, rect.expand(2.0), 4.0);
    words.paint_tinted(
        ui.painter(),
        rect.min,
        response.hovered().then_some(c.accent_text),
    );
    if response.clicked() {
        super::overlays::open_inbox(
            ui.ctx(),
            super::overlays::InboxView::Unread {
                server: Some(server),
            },
        );
    }
    rect.bottom()
}

/// Who the missed messages name: by token key, the server's roles, the
/// channels the reader knows, the server's own emoji, and me; and whether
/// spoilers need no click here.
type People<'a> = (
    &'a HashMap<String, String>,
    &'a HashMap<Uuid, content::RoleTag>,
    &'a mentions::Channels,
    OwnEmoji<'a>,
    Option<Uuid>,
    bool,
);

fn spoilers_shown(ui: &Ui, detail: &ServerDetail) -> bool {
    let moderates = detail.server.can(Permission::ManageMessages);
    prefs::get(ui.ctx()).spoilers.shown(moderates)
}

/// The author of something in `channel` as the viewer sees them in its
/// server (GEL-91, GEL-94); the avatar's initials keep the account's name.
fn author_shown(app: &AppCtx, channel: Uuid, author: &Author) -> (String, Option<String>) {
    app.client.with_state(|s| {
        let shown = s.shown_author(channel, author);
        (shown.name.to_owned(), shown.avatar_url.map(str::to_owned))
    })
}

/// One card: the channel's head with "Als gelesen markieren" and "Öffnen",
/// its newest unread messages, "x weitere" and, on the first card, the reply field.
#[allow(clippy::too_many_arguments)]
fn missed_card(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    server: Uuid,
    at: (f32, f32, f32),
    card: &Unread,
    messages: Option<&[Message]>,
    first: bool,
    single: bool,
    people: People<'_>,
) -> f32 {
    let c = theme.c;
    let (left, top, width) = at;
    let channel = card.channel;
    let (count, dim) = card_look(card.unread, card.mentions, single);
    if dim {
        return missed_line(ui, app, theme, server, at, card, messages, people);
    }
    // The fill goes under what follows; its height is known at the end.
    let fill = ui.painter().add(egui::Shape::Noop);
    let inner_left = left + 20.0;
    let inner_right = left + width - 20.0;
    let mut y = top + 6.0;
    let open = card_path(server, card);

    // Head (42 high): "# name", "@", "x neu", then the actions.
    let cy = y + 21.0;
    let new = Block::single(
        ui,
        &servers::overview_new(card.unread as u64),
        SMALL,
        c.muted,
    );
    let at_pill = (card.mentions > 0)
        .then(|| Block::single(ui, "@", TextStyle::new(11.0, 700.0, 1.0), c.accent_ink));
    let fixed = card_fixed(new.width(), at_pill.as_ref().map(Block::width));
    let actions_left = card_actions(
        ui,
        app,
        theme,
        channel,
        &open,
        (inner_left, inner_right, cy),
        fixed,
    );
    let name_max = (actions_left - inner_left - fixed).max(24.0);
    let mut x = card_name(ui, app, theme, card, &open, (inner_left, cy), name_max) + 8.0;
    if let Some(pill) = &at_pill {
        let r = Rect::from_min_size(pos2(x, cy - 10.0), vec2(pill.width() + 14.0, 20.0));
        theme
            .accent_fill()
            .paint(ui.painter(), r, corner(10.0), Stroke::NONE);
        paint_mid(ui.painter(), pill, r.left() + 7.0, cy);
        let mark = ui.interact(
            r,
            Id::unique(("overview-at", channel)),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&mark, egui::Role::Image, servers::overview_mentioned());
        x = r.right() + 8.0;
    }
    paint_mid(ui.painter(), &new, x, cy);
    y += 42.0;

    if card.hidden {
        let words = servers::content_notice_hidden();
        let width = inner_right - inner_left;
        let block = Block::wrapped(ui, words, SMALL.weight(400.0), c.muted, width);
        let rect = Rect::from_min_size(pos2(inner_left, y + 4.0), block.size());
        block.paint(ui.painter(), rect.min);
        let id = Id::unique(("overview-hidden", channel));
        let line = ui.interact(rect, id, egui::Sense::hover());
        crate::widgets::announce(&line, egui::Role::Label, words);
        y = rect.bottom();
    }

    // The messages, as the chat draws them.
    let shown = messages.map_or(0, |m| m.len().min(count));
    if let Some(messages) = messages {
        for m in messages.iter().take(count) {
            let (bottom, media) = message_row(
                ui,
                app,
                theme,
                (inner_left, y, inner_right - inner_left),
                m,
                dim,
                people,
            );
            y = bottom;
            if let Some(media) = media {
                media_action(ui, app, media.of(m));
            }
        }
    }

    // "x weitere →" ("x ältere anzeigen" with one channel): to the first
    // unread message.
    // Until the messages are there, how many more is not known yet.
    let rest = if messages.is_some() {
        (card.unread - shown as i64).max(0) as u64
    } else {
        0
    };
    if rest > 0 {
        y += 4.0;
        let words = if single {
            servers::overview_older(rest)
        } else {
            servers::overview_more(rest)
        };
        let block = Block::single(ui, &words, SMALL, c.muted);
        let r = Rect::from_min_size(pos2(inner_left, y), vec2(block.width() + 6.0 + 14.0, 20.0));
        let response = common::click(ui, r, Id::unique(("overview-more", channel)));
        crate::widgets::announce(&response, egui::Role::Link, &words);
        let color = if response.hovered() { c.text } else { c.muted };
        block.paint_tinted(
            ui.painter(),
            pos2(r.left(), r.center().y - block.height() / 2.0),
            Some(color),
        );
        icons::paint(
            ui.painter(),
            Icon::ArrowRight,
            pos2(r.left() + block.width() + 6.0, r.center().y - 7.0),
            14.0,
            color,
        );
        common::focus_visible(ui, &response, r, 4.0);
        if response.clicked() {
            app.nav.navigate(&open);
        }
        y = r.bottom();
    }

    // The first card answers in place: Enter sends.
    if first && !card.hidden {
        y += 12.0;
        // Its people, roles, channels and emoji, as the chat names them: a
        // draft names people as the server does, never by the reader's own
        // nickname for them (GEL-313, GEL-91).
        let members: Vec<Member> = app
            .client
            .with_state(|s| {
                s.detail(server)
                    .map(|d| d.members.iter().map(Member::of_server).collect::<Vec<_>>())
            })
            .unwrap_or_default()
            .into_iter()
            .chain(people.1.iter().map(|(id, r)| Member {
                id: *id,
                name: r.name.clone(),
                kind: mentions::Kind::Role(r.color),
            }))
            .chain(
                people
                    .2
                    .iter()
                    .filter(|(_, channel)| channel.server == server)
                    .map(|(id, channel)| Member {
                        id: *id,
                        name: channel.name.clone(),
                        kind: mentions::Kind::Channel {
                            channel: channel.kind,
                            category: None,
                        },
                    }),
            )
            .chain(people.3.list.iter().map(Member::emoji))
            .collect();
        y = reply_field(
            ui,
            app,
            theme,
            (channel, &members),
            &common::channel_tag(card.kind, &card.name),
            Rect::from_min_size(pos2(inner_left, y), vec2(inner_right - inner_left, 42.0)),
        );
    }
    y += 14.0;
    let rect = Rect::from_min_max(pos2(left, top), pos2(left + width, y));
    ui.painter().set(
        fill,
        egui::epaint::RectShape::new(
            rect,
            corner(theme.radius.lg),
            c.surface,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        ),
    );
    y
}

/// The room a card's channel name keeps at least before "Als gelesen
/// markieren" gives up its text (GEL-250).
const NAME_MIN: f32 = 96.0;
/// The gap between "Als gelesen markieren" and "Öffnen".
const ACTIONS_GAP: f32 = 2.0;
/// "Als gelesen markieren" as its check alone: padding 10, the 15px icon.
const READ_COMPACT: f32 = 10.0 + 15.0 + 10.0;

/// What a card's head holds beside the name and the actions: the name's
/// icon and gap, "x neu" (`new`) and "@" (`at`, its pill) after their 8px
/// gaps, and the 12px before the actions.
fn card_fixed(new: f32, at: Option<f32>) -> f32 {
    24.0 + 8.0 + new + at.map_or(0.0, |w| 8.0 + w + 14.0) + 12.0
}

/// The same for the one-line card: the name's icon and gap, "x neu" after
/// 8px, and 8px either side of the preview, which takes only what is left.
fn line_fixed(new: f32) -> f32 {
    24.0 + 8.0 + new + 8.0 + 8.0
}

/// How wide the one-line card's channel name may be in the `room` left of
/// the actions, beside its icon and "x neu" (`new`): half the room, the
/// preview takes the rest. Where half leaves the name less than `NAME_MIN`
/// the preview gives way first, as the web's does (its name shrinks only
/// after the preview is gone); the name never runs past the room.
fn line_name_max(room: f32, new: f32) -> f32 {
    let beside = 24.0 + 8.0 + new;
    (room / 2.0 - beside)
        .max(NAME_MIN)
        .min(room - beside)
        .max(24.0)
}

/// Whether a card's read button is its check alone (GEL-250), as the web's
/// `.overview-card__action-text` goes on a narrow card: with its text
/// (`read` wide) the channel name would keep less than `NAME_MIN` of the
/// `inner` width beside the head's `fixed` parts and "Öffnen" (`open`).
fn read_compact(inner: f32, fixed: f32, open: f32, read: f32) -> bool {
    inner - fixed - open - ACTIONS_GAP - read < NAME_MIN
}

/// A card's "Als gelesen markieren" and "Öffnen" (ghosts, 30 high) ending
/// at `right`, on `cy`; the read button is its check alone where the name
/// would keep too little room beside `fixed` ([`read_compact`]). Both name
/// it in full and show it as their tooltip. Returns their left edge.
fn card_actions(
    ui: &Ui,
    app: &mut AppCtx,
    theme: &Theme,
    channel: Uuid,
    open: &str,
    (left, right, cy): (f32, f32, f32),
    fixed: f32,
) -> f32 {
    let open_label = servers::overview_open();
    let read_label = servers::overview_mark_read();
    let open_w = ghost_width(ui, open_label);
    let open_r = Rect::from_min_size(pos2(right - open_w, cy - 15.0), vec2(open_w, 30.0));
    let full_w = ghost_width(ui, read_label);
    let compact = read_compact(right - left, fixed, open_w, full_w);
    let read_w = if compact { READ_COMPACT } else { full_w };
    let read_r = Rect::from_min_size(
        pos2(open_r.left() - ACTIONS_GAP - read_w, cy - 15.0),
        vec2(read_w, 30.0),
    );
    let read = ghost(
        ui,
        theme,
        read_r,
        Id::unique(("overview-read", channel)),
        read_label,
        Icon::Check,
        if compact {
            IconAt::Alone
        } else {
            IconAt::Before
        },
    );
    Tooltip::new(read_label).on_hover(&read, Side::Above);
    if read.clicked() {
        app.client.mark_conversation_read(channel);
    }
    if ghost(
        ui,
        theme,
        open_r,
        Id::unique(("overview-open", channel)),
        open_label,
        Icon::ArrowRight,
        IconAt::After,
    )
    .clicked()
    {
        app.nav.navigate(open);
    }
    read_r.left()
}

/// A card's "# name" (a voice channel's speaker and name), a link to the
/// channel, from `left` on `cy`, the name at most `max` wide; returns its
/// right edge.
fn card_name(
    ui: &Ui,
    app: &mut AppCtx,
    theme: &Theme,
    card: &Unread,
    open: &str,
    (left, cy): (f32, f32),
    max: f32,
) -> f32 {
    let c = theme.c;
    let name = line(ui, &card.name, NAME, c.text, max);
    let name_r = Rect::from_min_max(
        pos2(left - 4.0, cy - 15.0),
        pos2(left + 24.0 + name.width() + 4.0, cy + 15.0),
    );
    let response = common::click(ui, name_r, Id::unique(("overview-channel", card.channel)));
    crate::widgets::announce(
        &response,
        egui::Role::Link,
        &common::channel_tag(card.kind, &card.name),
    );
    icons::paint(
        ui.painter(),
        common::channel_icon(card.kind),
        pos2(left, cy - 8.0),
        16.0,
        c.muted,
    );
    paint_mid(ui.painter(), &name, left + 24.0, cy);
    common::focus_visible(ui, &response, name_r, 6.0);
    if response.clicked() {
        app.nav.navigate(open);
    }
    name_r.right() - 4.0
}

/// `.overview-card--line` (GEL-75): a busy channel without a mention in one
/// 44-high line: "# name", "x neu", the newest message as plain text
/// ("Gondolf: …", cut with an ellipsis), "Als gelesen markieren" and
/// "Öffnen". Returns the bottom.
#[allow(clippy::too_many_arguments)]
fn missed_line(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    server: Uuid,
    (left, top, width): (f32, f32, f32),
    card: &Unread,
    messages: Option<&[Message]>,
    (names, _, channels, ..): People<'_>,
) -> f32 {
    let c = theme.c;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, 44.0));
    ui.painter().rect(
        rect,
        corner(theme.radius.lg),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let inner_left = left + 20.0;
    let inner_right = left + width - 20.0;
    let cy = rect.center().y;
    let open = card_path(server, card);
    let new = Block::single(
        ui,
        &servers::overview_new(card.unread as u64),
        SMALL,
        c.muted,
    );
    let actions_left = card_actions(
        ui,
        app,
        theme,
        card.channel,
        &open,
        (inner_left, inner_right, cy),
        line_fixed(new.width()),
    );
    let room = (actions_left - 8.0 - inner_left).max(0.0);
    let name_max = line_name_max(room, new.width());
    let x = card_name(ui, app, theme, card, &open, (inner_left, cy), name_max) + 8.0;
    paint_mid(ui.painter(), &new, x, cy);
    let x = x + new.width() + 8.0;
    let preview_w = actions_left - 8.0 - x;
    if card.hidden && preview_w > 40.0 {
        let style = TextStyle::new(13.0, 400.0, 1.3);
        let hidden = servers::content_notice_hidden();
        let words = line(ui, hidden, style, c.muted, preview_w);
        paint_mid(ui.painter(), &words, x, cy);
    }
    let last = messages.and_then(<[Message]>::last);
    let bot = last.and_then(|last| BotLabel::of(ui, last.author.kind()));
    let bot_w = bot_label::width(bot.as_ref());
    if let Some(last) = last
        && preview_w > 40.0 + bot_w
    {
        let text = poll::one_line(last, names, channels);
        let preview = notify_rules::preview_text(&text, &last.attachments, last.gif.is_some());
        let style = TextStyle::new(13.0, 400.0, 1.3);
        let (author, _) = author_shown(app, last.channel_id, &last.author);
        let bold = style.weight(500.0);
        let colon = Block::single(ui, ":", bold, c.text);
        let after = bot_w + colon.width();
        let who = line(ui, &author, bold, c.text, preview_w - after);
        paint_mid(ui.painter(), &who, x, cy);
        if let Some(bot) = &bot {
            bot.paint(ui, pos2(x + who.width(), cy));
        }
        let who = who.width() + after;
        paint_mid(ui.painter(), &colon, x + who - colon.width(), cy);
        let rest = preview_w - who - 4.0;
        if rest > 16.0 {
            let words = line(ui, &preview, style, c.muted, rest);
            paint_mid(ui.painter(), &words, x + who + 4.0, cy);
        }
    }
    rect.bottom()
}

/// A message as the chat has it, compact: avatar 32, name and time, the
/// text with its mentions as chips, pictures and files. One that mentions
/// me has the chat's mention fill. Returns the bottom.
fn message_row(
    ui: &mut Ui,
    app: &AppCtx,
    theme: &Theme,
    at: (f32, f32, f32),
    m: &Message,
    dim: bool,
    people: People<'_>,
) -> (f32, Option<attachments::MediaAction>) {
    let c = theme.c;
    let (left, top, width) = at;
    let (names, roles, channels, own, me, spoilers_shown) = people;
    let mut action = None;
    let fill = ui.painter().add(egui::Shape::Noop);
    let col_left = left + 32.0 + 12.0;
    let col_w = (width - 44.0).max(40.0);
    let mut y = top + 8.0;
    let (author, picture) = author_shown(app, m.channel_id, &m.author);
    common::avatar(
        ui,
        app.images,
        Rect::from_min_size(pos2(left, y), Vec2::splat(32.0)),
        Some(m.author.id),
        m.author.shown_name(),
        picture.as_deref(),
        12.0,
        1.0,
        c.surface,
    );
    let when = time::format_when(m.created_at, Utc::now());
    let stamp = Block::single(ui, &when, TextStyle::new(12.0, 400.0, 1.3), c.muted);
    let bot = BotLabel::of(ui, m.author.kind());
    let bot_w = bot_label::width(bot.as_ref());
    let room = col_w - stamp.width() - 8.0 - bot_w;
    let name = line(ui, &author, NAME, c.text, room);
    name.paint(ui.painter(), pos2(col_left, y));
    if let Some(bot) = &bot {
        bot.paint(ui, pos2(col_left + name.width(), y + name.height() / 2.0));
    }
    stamp.paint(
        ui.painter(),
        pos2(
            col_left + name.width() + bot_w + 8.0,
            common::baseline_top(NAME, y, TextStyle::new(12.0, 400.0, 1.3)),
        ),
    );
    y += name.height();
    let color = if dim { c.muted } else { c.text };
    if !m.content.trim().is_empty() {
        y += 3.0;
        let mentions = content::Mentions {
            names,
            roles,
            channels,
            me,
            everyone: m.mention_everyone,
            mentions: &m.mentions,
            mention_roles: &m.mention_roles,
            replied: m
                .reply
                .as_ref()
                .and_then(|r| r.author.as_ref())
                .map(|a| a.id),
            own: Some(own),
            spoilers_shown,
        };
        let laid = content::layout_plain(ui, &content::blocks_of(m), col_w, &mentions, color);
        laid.paint(
            ui,
            pos2(col_left, y),
            Id::unique(("overview-text", m.id)),
            false,
            None,
        );
        y += laid.height;
    } else if m.gif.is_some() {
        y += 3.0;
        let block = Block::single(ui, "GIF", text::BODY, c.muted);
        block.paint(ui.painter(), pos2(col_left, y));
        y += block.height();
    }
    // `AttachmentList`: the chat's pictures and files.
    let around = attachments::Around {
        spoilers_shown,
        ..Default::default()
    };
    if let Some(media) =
        attachments::layout(ui, app.images, app.call, &m.attachments, col_w, around)
    {
        y += 8.0;
        let mut text = None;
        action = media.paint(
            ui,
            app.images,
            pos2(col_left, y),
            Id::unique(("overview-media", m.id)),
            &mut text,
        );
        y += media.height;
    }
    y = y.max(top + 8.0 + 32.0) + 8.0;
    if mentions_me(m, me) {
        // `[data-mentioned]`: the chat's mention colour over the card, 10
        // past the column on both sides.
        let row = Rect::from_min_max(pos2(left - 10.0, top), pos2(left + width + 10.0, y));
        ui.painter().set(
            fill,
            egui::epaint::RectShape::filled(
                row,
                corner(theme.radius.md),
                mix(c.surface, c.warning, 0.13),
            ),
        );
    }
    (y, action)
}

/// What a card's picture or file asked for: a picture large, a download,
/// a link in the browser.
fn media_action(ui: &Ui, app: &mut AppCtx, action: attachments::MediaAction) {
    use attachments::MediaAction;
    let lightbox = match action {
        MediaAction::Open(view) => Some(view),
        MediaAction::Download { url, name } => {
            attachments::download(ui.ctx(), app.client, &url, &name);
            None
        }
        MediaAction::OpenOutside { id, name } => {
            attachments::open_outside(ui.ctx(), app.client, id, &name);
            None
        }
        MediaAction::External(url) => {
            let full = if url.starts_with('/') {
                app.client.http().url(&url)
            } else {
                url
            };
            super::overlays::open_link(ui.ctx(), app.client.http().base(), &full);
            None
        }
        // Only the own messages' alt texts and link previews, which the chat
        // edits, and the menu of a message, which a card has not.
        MediaAction::EditAlt { .. } | MediaAction::RemovePreviews(_) | MediaAction::Menu(_) => None,
        MediaAction::ExpandText(id, on) => {
            text_file::expand(ui.ctx(), id, on);
            None
        }
        MediaAction::OpenText(att) => {
            let view = text_file::TextView::new(*att);
            state::with(ui.ctx(), |s| s.text_view = Some(view));
            None
        }
        MediaAction::TryTheme(theme) => {
            themes::try_on_file(ui.ctx(), *theme);
            None
        }
        MediaAction::KeepTheme(theme) => {
            themes::keep_file(ui.ctx(), app, *theme);
            None
        }
        MediaAction::Audio(id, action) => {
            crate::screens::chat::player::run(app.call, id, action);
            None
        }
    };
    if lightbox.is_some() {
        state::with(ui.ctx(), |s| s.lightbox = lightbox);
    }
}

/// A shared picture in `rect`, cut to it (`object-fit: cover`): the
/// server's 400 thumbnail when it has one, its colour until it arrives.
fn picture(ui: &Ui, app: &AppCtx, theme: &Theme, att: &Attachment, rect: Rect, radius: f32) {
    let c = theme.c;
    let painter = ui.painter();
    let url = if att.thumbnail {
        format!("{}?size=400", pictures::original_url(att))
    } else {
        pictures::original_url(att)
    };
    match app.images.shown(ui.ctx(), &url, Fit::Inline) {
        ImageState::Ready(texture) => {
            painter.add(
                egui::epaint::RectShape::filled(rect, corner(radius), Color32::WHITE).with_texture(
                    texture.id(),
                    cover_uv(texture.resolution_vec2(), rect.size()),
                ),
            );
        }
        _ => {
            let under = pictures::placeholder(att).unwrap_or(c.panel);
            painter.rect_filled(rect, corner(radius), under);
        }
    }
    painter.rect_stroke(
        rect,
        corner(radius),
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
}

/// "Antworten in #name" ("Antworten in Sofa" in a voice channel's chat)
/// with "Enter": a single line whose Enter sends to the channel. Returns
/// the bottom.
fn reply_field(
    ui: &mut Ui,
    app: &AppCtx,
    theme: &Theme,
    (channel, members): (Uuid, &[Member]),
    name: &str,
    rect: Rect,
) -> f32 {
    let c = theme.c;
    let id = Id::unique(("overview-reply", channel));
    let focused = ui.memory(|m| m.has_focus(id));
    let painter = ui.painter().clone();
    // The field shell's frame and focus ring (#561).
    let f = theme.field;
    let border = if focused { f.border_focus } else { f.border };
    painter.rect(
        rect,
        corner(f.radius),
        f.bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if focused {
        crate::widgets::field_focus_ring(&painter, rect, f.radius, border);
    }
    let kbd = kbd(
        ui,
        &painter,
        "Enter",
        rect.right() - 12.0,
        rect.center().y,
        theme,
    );
    let placeholder = servers::overview_reply(name);
    let mut draft = state::with(ui.ctx(), |s| {
        s.replies.get(&channel).cloned().unwrap_or_default()
    });
    let color = c.text;
    let mut layouter = move |ui: &Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
        let mut job = LayoutJob::single_section(buf.as_str().to_owned(), text::BODY.format(color));
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let inner = Rect::from_min_max(
        pos2(rect.left() + 12.0, rect.top() + 1.0),
        pos2(kbd.left() - 8.0, rect.bottom() - 1.0),
    );
    let edit = egui::TextEdit::singleline(&mut draft)
        .id(id)
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 9)))
        .desired_width(inner.width())
        .min_size(inner.size())
        .text_color(color)
        .layouter(&mut layouter)
        .char_limit(4000)
        .hint_text(LayoutJob::single_section(
            placeholder.clone(),
            text::BODY.format(c.muted),
        ));
    let output = ui
        .scope_builder(UiBuilder::new().max_rect(inner), |ui| edit.show(ui))
        .inner;
    let response = output
        .response
        .response
        .accessible_name(placeholder.as_str());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    let sent = response.lost_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
    if sent && !draft.trim().is_empty() {
        // A typed `@Name` of a member is sent as their mention and a
        // `:name:` as its emoji, as the composer sends them.
        let wire = draft_to_wire(ui.ctx(), draft.trim(), members, &HashMap::new());
        app.client.send_message(channel, &wire, None);
        draft.clear();
    }
    state::with(ui.ctx(), |s| {
        if draft.is_empty() {
            s.replies.remove(&channel);
        } else {
            s.replies.insert(channel, draft);
        }
    });
    rect.bottom()
}

/// A ghost button's width: padding 10, a 15px icon, gap 6, 500 13px.
fn ghost_width(ui: &Ui, label: &str) -> f32 {
    Block::single(ui, label, SMALL, Color32::WHITE).width() + 20.0 + 15.0 + 6.0
}

/// Where a ghost button's icon goes: before its label, after it, or alone
/// with the label only as its name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum IconAt {
    Before,
    After,
    Alone,
}

/// `.overview-card__action`: muted, the card's hover fill under the
/// pointer; the icon before the label, after it, or alone (`at`).
fn ghost(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    id: Id,
    label: &str,
    icon: Icon,
    at: IconAt,
) -> egui::Response {
    let c = theme.c;
    let response = common::click(ui, rect, id);
    crate::widgets::announce(&response, egui::Role::Button, label);
    let hot = response.hovered() || response.has_focus();
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.hover);
    }
    let color = if hot { c.text } else { c.muted };
    let cy = rect.center().y;
    match at {
        IconAt::Alone => icons::paint(
            ui.painter(),
            icon,
            pos2(rect.left() + 10.0, cy - 7.5),
            15.0,
            color,
        ),
        IconAt::After => {
            let block = Block::single(ui, label, SMALL, color);
            paint_mid(ui.painter(), &block, rect.left() + 10.0, cy);
            icons::paint(
                ui.painter(),
                icon,
                pos2(rect.left() + 10.0 + block.width() + 6.0, cy - 7.5),
                15.0,
                color,
            );
        }
        IconAt::Before => {
            let block = Block::single(ui, label, SMALL, color);
            icons::paint(
                ui.painter(),
                icon,
                pos2(rect.left() + 10.0, cy - 7.5),
                15.0,
                color,
            );
            paint_mid(ui.painter(), &block, rect.left() + 10.0 + 15.0 + 6.0, cy);
        }
    }
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    response
}

// --------------------------------------------------------------- geteilt

/// The server's newest shared files, fetched again once a channel of it
/// has a newer message.
fn shared_files(ui: &Ui, app: &AppCtx, detail: &ServerDetail) -> Vec<SharedFile> {
    let server = detail.server.id;
    let key = app.client.with_state(|s| {
        detail
            .channels
            .iter()
            .filter_map(|ch| s.read.get(&ch.id).and_then(|r| r.latest_order))
            .max()
    });
    state::with(ui.ctx(), |s| {
        let entry = s.shared.entry(server).or_insert_with(|| SharedFiles {
            key,
            shown: Vec::new(),
            pending: Some(fetch_shared(app, server)),
            retry_at: None,
        });
        if let Some(files) = entry.pending.as_ref().and_then(Pending::take) {
            // A failed fetch keeps what was there and asks again later.
            if let Some(files) = files {
                entry.shown = files;
                entry.retry_at = None;
            } else {
                entry.retry_at = Some(Instant::now() + RETRY_AFTER);
                ui.ctx().request_repaint_after(RETRY_AFTER);
            }
            entry.pending = None;
        }
        let retry = entry.retry_at.is_some_and(|at| Instant::now() >= at);
        if (entry.key != key || retry) && entry.pending.is_none() {
            entry.key = key;
            entry.retry_at = None;
            entry.pending = Some(fetch_shared(app, server));
        }
        entry.shown.clone()
    })
}

fn fetch_shared(app: &AppCtx, server: Uuid) -> Pending<Option<Vec<SharedFile>>> {
    let http = app.client.http().clone();
    Pending::spawn(app.client, async move {
        http.shared_files(server, SHARED_LIMIT).await.ok()
    })
}

/// Whether "Geteilt" names each file's channel: only where the files shown
/// come from more than one.
fn tags_channels(files: &[SharedFile]) -> bool {
    files.iter().any(|f| f.channel_id != files[0].channel_id)
}

/// "Geteilt" (GEL-75): tiles of [`TILE`] for pictures and files alike,
/// as many per row as fit (`repeat(auto-fill, 160px)`, gap 14 12), never
/// stretched; under each the sender's avatar 18, name and time. A picture
/// carries the channel top right where the files come from more than one
/// channel (`tags_channels`); a file shows its icon, name and size. A
/// click opens the channel at the message. Returns the bottom.
#[allow(clippy::too_many_arguments)]
fn shared_column(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    detail: &ServerDetail,
    left: f32,
    top: f32,
    width: f32,
    files: &[SharedFile],
) -> f32 {
    let c = theme.c;
    let server = detail.server.id;
    let h2 = Block::single(ui, servers::overview_shared(), H2, c.text);
    h2.paint(ui.painter(), pos2(left, top));
    let y = top + h2.height() + 10.0;
    let chats: Vec<(Uuid, String)> = detail
        .channels
        .iter()
        .filter(|ch| has_chat(ch.kind))
        .map(|ch| (ch.id, common::channel_tag(ch.kind, ch.name())))
        .collect();
    let several = tags_channels(files);
    let channel_name = |id: Uuid| {
        chats
            .iter()
            .find(|(c, _)| *c == id)
            .map(|(_, n)| n.as_str())
    };
    let cols = (((width + TILE_GAP_X) / (TILE.x + TILE_GAP_X)).floor() as usize).max(1);
    // The tile and, 7 under it, the 18-high sender line.
    let item_h = TILE.y + 7.0 + 18.0;
    let radius = theme.radius.md;
    let now = Utc::now();
    let spoilers_shown = spoilers_shown(ui, detail);
    for (n, f) in files.iter().enumerate() {
        let covered = f.attachment.spoiler && !spoilers_shown;
        let at = pos2(
            left + (n % cols) as f32 * (TILE.x + TILE_GAP_X),
            y + (n / cols) as f32 * (item_h + TILE_GAP_Y),
        );
        let tile = Rect::from_min_size(at, TILE);
        let item = Rect::from_min_size(at, vec2(TILE.x, item_h));
        let id = Id::unique(("overview-shared", f.attachment.id));
        let response = common::click(ui, item, id);
        let hot = response.hovered();
        if is_picture(&f.attachment) {
            crate::widgets::announce(
                &response,
                egui::Role::Button,
                &f.attachment
                    .description
                    .clone()
                    .filter(|_| !covered)
                    .unwrap_or_else(|| {
                        servers::overview_picture_by(&author_shown(app, f.channel_id, &f.author).0)
                    }),
            );
            if covered {
                attachments::paint_spoiler(ui, tile, attachments::RADIUS);
            } else {
                picture(ui, app, theme, &f.attachment, tile, radius);
            }
            // The channel, top right, when there is more than one.
            if several && let Some(channel) = channel_name(f.channel_id) {
                let tag = line(
                    ui,
                    channel,
                    TextStyle::new(11.0, 600.0, 1.0),
                    ON_DARK,
                    TILE.x - 24.0,
                );
                let t = Rect::from_min_max(
                    pos2(tile.right() - 6.0 - tag.width() - 12.0, tile.top() + 6.0),
                    pos2(tile.right() - 6.0, tile.top() + 6.0 + 17.0),
                );
                ui.painter().rect_filled(t, corner(5.0), CHIP);
                paint_mid(ui.painter(), &tag, t.left() + 6.0, t.center().y);
            }
        } else {
            let name = if covered {
                gelabber_i18n::chat::attachment_spoiler().to_owned()
            } else {
                f.attachment.shown_name()
            };
            crate::widgets::announce(&response, egui::Role::Button, &name);
            ui.painter().rect_filled(tile, corner(radius), c.surface);
            // `.overview-shared__file`: padding 12, the icon 22 at the top,
            // name and size at the bottom.
            icons::paint(
                ui.painter(),
                Icon::File,
                pos2(tile.left() + 12.0, tile.top() + 12.0),
                22.0,
                c.accent_text,
            );
            let size = attachments::format_size(f.attachment.size);
            let meta = match channel_name(f.channel_id).filter(|_| several) {
                Some(channel) => format!("{channel} · {size}"),
                None => size,
            };
            let w = TILE.x - 24.0;
            let second = line(ui, &meta, TextStyle::new(12.0, 400.0, 1.4), c.muted, w);
            let first = line(ui, &name, TextStyle::new(13.0, 600.0, 1.3), c.text, w);
            let bottom = tile.bottom() - 12.0;
            second.paint(
                ui.painter(),
                pos2(tile.left() + 12.0, bottom - second.height()),
            );
            first.paint(
                ui.painter(),
                pos2(
                    tile.left() + 12.0,
                    bottom - second.height() - first.height(),
                ),
            );
        }
        ui.painter().rect_stroke(
            tile,
            corner(radius),
            Stroke::new(1.0, if hot { c.border_strong } else { c.border }),
            StrokeKind::Inside,
        );
        // Under it: avatar 18, the name (600, text) and "· time" (muted).
        let cy = tile.bottom() + 7.0 + 9.0;
        let (author, picture) = author_shown(app, f.channel_id, &f.author);
        common::avatar(
            ui,
            app.images,
            Rect::from_min_size(pos2(at.x, cy - 9.0), Vec2::splat(18.0)),
            Some(f.author.id),
            f.author.shown_name(),
            picture.as_deref(),
            8.0,
            1.0,
            c.bg,
        );
        let style = TextStyle::new(12.0, 400.0, 1.0);
        let when = format!("· {}", time::format_when(f.created_at, now));
        let stamp = Block::single(ui, &when, style, c.muted);
        let bot = BotLabel::of(ui, f.author.kind());
        let bot_w = bot_label::width(bot.as_ref());
        let name = line(
            ui,
            &author,
            style.weight(600.0),
            c.text,
            (TILE.x - 24.0 - 6.0 - stamp.width() - bot_w).max(16.0),
        );
        paint_mid(ui.painter(), &name, at.x + 24.0, cy);
        let end = at.x + 24.0 + name.width();
        if let Some(bot) = &bot {
            bot.paint(ui, pos2(end, cy));
        }
        paint_mid(ui.painter(), &stamp, end + bot_w + 6.0, cy);
        common::focus_visible(ui, &response, tile, radius);
        if response.clicked() {
            open_message(ui, app, server, f.channel_id, f.message_id);
        }
    }
    let rows = files.len().div_ceil(cols) as f32;
    y + rows * item_h + (rows - 1.0).max(0.0) * TILE_GAP_Y
}

/// The page with the channel's chat; a voice channel's with it open.
pub(crate) fn chat_path(client: &Client, server: Uuid, channel: Uuid) -> String {
    let voice =
        client.with_state(|s| s.channel(channel).map(|ch| ch.kind)) == Some(ChannelKind::Voice);
    if voice {
        voice::chat::path(server, channel)
    } else {
        format!("/s/{server}/c/{channel}")
    }
}

/// The channel's page at `message`; a voice channel's with its chat open.
pub(crate) fn open_message(ui: &Ui, app: &mut AppCtx, server: Uuid, channel: Uuid, message: Uuid) {
    chat::open_at(ui.ctx(), channel, message);
    app.nav.navigate(&chat_path(app.client, server, channel));
}

// ----------------------------------------------------------- the rest

fn failed_id(server: Uuid) -> Id {
    Id::unique(("gelabber-overview-failed", server))
}

/// `LoadError` "Der Server konnte nicht geladen werden." with "Erneut
/// versuchen" ("Wird geladen…" while it runs) at the page's 24px padding;
/// false while the server just loads.
pub(crate) fn load_error(ui: &mut Ui, app: &AppCtx, rect: Rect, server: Uuid) -> bool {
    let op = app
        .client
        .with_state(|s| s.op(&format!("server:{server}")).cloned());
    let ctx = ui.ctx().clone();
    let failed_before: bool = ctx.data(|d| d.get_temp(failed_id(server))).unwrap_or(false);
    let failed = matches!(op, Some(gelabber_client::OpState::Failed(_)));
    let pending = matches!(op, Some(gelabber_client::OpState::Pending));
    if failed != failed_before && !pending {
        ctx.data_mut(|d| d.insert_temp(failed_id(server), failed));
    }
    // The error stays while the retry runs, as a query keeps its error.
    if !failed && !(pending && failed_before) {
        return false;
    }
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let area = Rect::from_min_size(
        pos2(rect.left() + 24.0, rect.top() + 24.0),
        Vec2::new(rect.width() - 48.0, 200.0),
    );
    let msg = servers::load_server();
    let block = Block::wrapped(ui, msg, text::BODY, c.text, area.width() - 30.0);
    let h = 20.0 + block.height() + 12.0 + 32.0;
    let r = Rect::from_min_size(area.min, Vec2::new(area.width(), h));
    ui.painter()
        .rect_filled(r, corner(theme.radius.sm), mix(c.panel, c.danger_bg, 0.18));
    let bar = Rect::from_min_max(r.min, pos2(r.left() + 3.0, r.bottom()));
    ui.painter()
        .with_clip_rect(bar)
        .rect_filled(r, corner(theme.radius.sm), c.danger);
    let text_rect = Rect::from_min_size(pos2(r.left() + 15.0, r.top() + 10.0), block.size());
    block.paint(ui.painter(), text_rect.min);
    ui.interact(
        text_rect,
        Id::unique(("overview-load-error", server)),
        egui::Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, msg));
    let label = gelabber_i18n::common::try_again();
    let bw = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 26.0;
    let br = Rect::from_min_size(
        pos2(r.left() + 15.0, r.top() + 10.0 + block.height() + 12.0),
        Vec2::new(bw, 32.0),
    );
    let button = Button::new(label)
        .small()
        .pending(pending.then_some(gelabber_i18n::common::loading()));
    if ui.put(br, button).clicked() && !pending {
        app.client.refresh_server(server);
    }
    true
}

/// `MainSkeleton kind="overview"` while the server loads: a few quiet bars.
fn skeleton(ui: &Ui, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let k = crate::widgets::skeleton::pulse(ui);
    let left = rect.left() + 32.0;
    let bars = [
        (84.0, 260.0, 32.0),
        (124.0, 120.0, 16.0),
        (172.0, 680.0, 120.0),
    ];
    for (top, w, h) in bars {
        let bar = Rect::from_min_size(pos2(left, rect.top() + top), Vec2::new(w, h));
        ui.painter().rect_filled(
            bar,
            corner(theme.radius.md),
            theme.c.surface.gamma_multiply(k),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GEL-152: a Live watched in the call plays on its card too and keeps
    /// the screen on there. The own screen is a preview, and the card of a
    /// Live in another call shows the avatar.
    #[test]
    fn a_card_drawing_a_watched_live_keeps_the_screen_on() {
        use crate::app::{Nav, Session};
        use crate::platform::inhibit;
        let owner = Uuid::from_u128(0x7c);
        let key = VideoKey::live(owner);
        for (what, own, here, kept) in [
            ("someone's Live watched in this call", false, true, true),
            ("the own screen", true, true, false),
            ("a Live in another call", false, false, false),
        ] {
            let client = gelabber_client::Client::new("http://127.0.0.1:9").expect("client");
            let call = gelabber_call::Call::new(client.clone());
            call.show_frame(key, voice::video::tests::solid(64, 36, 128, 128, 128, 1));
            let images = crate::images::Images::new(client.clone());
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx);
            crate::theme::set(&ctx, Theme::dark());
            let stream = Stream {
                owner,
                channel: Uuid::from_u128(0x20),
                channel_name: "Sofa".into(),
                name: "Jonas".into(),
                account: "Jonas".into(),
                avatar: None,
                own,
                here,
                allowed: true,
                viewers: 1,
                key: Some(key),
            };
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let mut nav = Nav::new("/");
                let mut session = Session::new();
                let mut toasts = crate::toasts::Toasts::default();
                let mut app = AppCtx {
                    client: &client,
                    call: &call,
                    images: &images,
                    nav: &mut nav,
                    session: &mut session,
                    account_mail: None,
                    toasts: &mut toasts,
                    public_pages: None,
                };
                let theme = Theme::of(ui.ctx());
                streams_block(
                    ui,
                    &mut app,
                    &theme,
                    Uuid::from_u128(0x10),
                    (24.0, 24.0, 600.0),
                    std::slice::from_ref(&stream),
                );
            });
            out.textures_delta.clear();
            assert_eq!(inhibit::watching(&ctx).last().is_some(), kept, "{what}");
        }
    }

    #[test]
    fn calls_put_the_own_first_then_the_fullest_then_the_sidebar() {
        // (own call, people) in the sidebar's order.
        assert_eq!(
            call_order(&[(false, 1), (false, 2), (true, 1)]),
            vec![2, 1, 0]
        );
        assert_eq!(call_order(&[(false, 1), (false, 1)]), vec![0, 1]);
        assert_eq!(call_order(&[]), Vec::<usize>::new());
    }

    fn unread(n: u128, mentions: i64, latest: i64) -> Unread {
        Unread {
            channel: Uuid::from_u128(n),
            name: format!("c{n}"),
            kind: ChannelKind::Text,
            place: n as usize,
            unread: 3,
            mentions,
            latest: Some(latest),
            read: Some(0),
            hidden: false,
        }
    }

    fn message(order: i64) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(order as u128),
            "channel_id": Uuid::from_u128(1),
            "author": {"id": Uuid::from_u128(7), "name": "tino", "avatar_url": null},
            "content": format!("m{order}"),
            "created_at": "2026-11-23T22:00:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": order,
        }))
        .expect("message")
    }

    fn file(n: u128, message: u128) -> SharedFile {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(n), "filename": format!("f{n}.pdf"),
            "content_type": "application/pdf", "size": 1,
            "message_id": Uuid::from_u128(message), "channel_id": Uuid::from_u128(1),
            "author": {"id": Uuid::from_u128(7), "name": "tino", "avatar_url": null},
            "created_at": "2026-11-23T22:00:00Z",
        }))
        .expect("file")
    }

    #[test]
    fn the_greeting_follows_the_hour() {
        for (hour, part) in [
            (0, Daytime::Evening),
            (4, Daytime::Evening),
            (5, Daytime::Morning),
            (10, Daytime::Morning),
            (11, Daytime::Day),
            (17, Daytime::Day),
            (18, Daytime::Evening),
            (23, Daytime::Evening),
        ] {
            assert_eq!(daytime(hour), part, "{hour}:00");
        }
        assert_eq!(greeting("Rafi", 5), "Guten Morgen, Rafi");
        assert_eq!(greeting("Rafi", 12), "Guten Tag, Rafi");
        assert_eq!(greeting("Rafi", 22), "Guten Abend, Rafi");
    }

    #[test]
    fn cards_put_mentions_first_then_the_newest_and_stop_at_four() {
        let list = vec![
            unread(1, 0, 10),
            unread(2, 0, 50),
            unread(3, 2, 5),
            unread(4, 0, 30),
            unread(5, 1, 40),
            unread(6, 0, 20),
        ];
        let (shown, more) = cards(list);
        let ids: Vec<u128> = shown.iter().map(|u| u.channel.as_u128()).collect();
        assert_eq!(ids, [5, 3, 2, 4]);
        assert_eq!(more, 2);
        let (shown, more) = cards(vec![unread(1, 0, 10)]);
        assert_eq!(shown.len(), 1);
        assert_eq!(more, 0);
    }

    #[test]
    fn a_card_shows_two_one_when_busy_and_five_alone() {
        assert_eq!(card_look(3, 0, false), (2, false));
        assert_eq!(card_look(10, 0, false), (1, true));
        assert_eq!(
            card_look(10, 1, false),
            (2, false),
            "a mention is never dimmed"
        );
        assert_eq!(card_look(9, 0, false), (2, false));
        assert_eq!(card_look(40, 0, true), (5, false));
    }

    #[test]
    fn a_card_takes_the_newest_unread_oldest_first() {
        let page: Vec<Message> = (1..=5).map(message).collect();
        let orders = |list: Vec<Message>| list.iter().map(|m| m.created_order).collect::<Vec<_>>();
        assert_eq!(orders(unread_tail(&page, Some(2), 2)), [4, 5]);
        assert_eq!(orders(unread_tail(&page, Some(3), 5)), [4, 5]);
        assert_eq!(orders(unread_tail(&page, None, 3)), [3, 4, 5]);
        assert!(unread_tail(&page, Some(5), 2).is_empty());
    }

    #[test]
    fn shared_leaves_out_the_cards_messages_and_stops_at_four() {
        let files: Vec<SharedFile> = (1..=7).map(|n| file(n, 100 + n)).collect();
        let none = HashSet::new();
        assert_eq!(shared_shown(&files, &none).len(), 4);
        let in_cards: HashSet<Uuid> = [Uuid::from_u128(101), Uuid::from_u128(103)].into();
        let ids: Vec<u128> = shared_shown(&files, &in_cards)
            .iter()
            .map(|f| f.attachment.id.as_u128())
            .collect();
        assert_eq!(ids, [2, 4, 5, 6]);
    }

    /// GEL-250: "Als gelesen markieren" keeps its text where the channel
    /// name keeps `NAME_MIN` beside it, and is the check alone on a narrow
    /// card; either way name, marks and buttons do not overlap. The narrowest
    /// window (`MIN_SIZE` 480, `PAGE_MIN` 440) leaves a card 312–336 inside;
    /// 540 is the left column at 1000 px, 895 the one column just below.
    #[test]
    fn the_read_button_gives_up_its_text_on_a_narrow_card() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let widths = std::rc::Rc::new(std::cell::Cell::new([0.0_f32; 4]));
        let out = widths.clone();
        let mut harness = egui_kittest::Harness::builder().build_ui(move |ui| {
            crate::fonts::install(ui.ctx());
            let width = |words: &str, style: TextStyle| {
                Block::single(ui, words, style, Color32::WHITE).width()
            };
            out.set([
                ghost_width(ui, servers::overview_open()),
                ghost_width(ui, servers::overview_mark_read()),
                width(&servers::overview_new(42), SMALL),
                width("@", TextStyle::new(11.0, 700.0, 1.0)),
            ]);
        });
        harness.run_steps(3);
        let [open, read, new, at] = widths.get();
        assert!(read > READ_COMPACT, "the text is measured: {read}");
        for (kind, fixed) in [
            ("card", card_fixed(new, Some(at))),
            ("line", line_fixed(new)),
        ] {
            for inner in [312.0, 336.0] {
                assert!(read_compact(inner, fixed, open, read), "{kind} at {inner}");
                let name = inner - fixed - open - ACTIONS_GAP - READ_COMPACT;
                assert!(name >= 24.0, "{kind} at {inner}: the name keeps {name}");
            }
            for inner in [540.0, 895.0] {
                assert!(!read_compact(inner, fixed, open, read), "{kind} at {inner}");
            }
        }
        // The one-line card as `missed_line` lays it out, at every width from
        // the narrowest card up: the name's icon, the name and "x neu" end
        // before the actions, and beside the button's text the name itself
        // keeps `NAME_MIN` (the preview gives way first, as on the web).
        let fixed = line_fixed(new);
        for inner in (312..=1000).map(|w| w as f32) {
            let compact = read_compact(inner, fixed, open, read);
            let read_w = if compact { READ_COMPACT } else { read };
            let room = inner - open - ACTIONS_GAP - read_w - 8.0;
            let name = line_name_max(room, new);
            assert!(
                24.0 + name + 8.0 + new <= room,
                "at {inner}: name {name} and \"x neu\" run into the actions"
            );
            if !compact {
                assert!(name >= NAME_MIN, "at {inner}: the name keeps {name}");
            }
        }
    }

    #[test]
    fn shared_names_the_channels_only_where_the_files_come_from_several() {
        let mut files: Vec<SharedFile> = (1..=2).map(|n| file(n, 100 + n)).collect();
        assert!(!tags_channels(&files));
        assert!(!tags_channels(&[]));
        files[1].channel_id = Uuid::from_u128(2);
        assert!(tags_channels(&files));
    }
}
