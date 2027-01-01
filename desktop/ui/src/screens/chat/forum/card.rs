//! A post in its forum's list: two lines, all of them one link to the post.
//! How much was answered is at its end.

use std::collections::HashMap;

use egui::{Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{ForumTag, PostCard, State, Timestamp};
use gelabber_i18n::forums as texts;

use super::chips;
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::chat::{markdown, mentions, time};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, space};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Avatar, announce, badge};

const PAD: Vec2 = vec2(space::S3, 10.0);
const AVATAR: f32 = 32.0;
const GAP: f32 = space::S3;
const TITLE: TextStyle = text::BODY.weight(600.0);
const TEXT: TextStyle = text::UI.weight(400.0);
const FACT: TextStyle = text::META;
const MARK: f32 = 14.0;
/// A mark and what is free after it.
const MARK_WIDTH: f32 = MARK + space::S1_5;
/// Less room than this is the title's alone.
const TAGS_FROM: f32 = 280.0;
/// Where a row's text starts, and the line between two of them.
pub const TEXT_LEFT: f32 = PAD.x + AVATAR + GAP;

/// What a card shows of a post, as this reader sees it.
pub struct Shown {
    /// The post's title, or whose it is.
    pub name: String,
    pub author: String,
    avatar: Option<String>,
    /// The start of the first message, how many files it has, or that a
    /// blocked person wrote it; "" for none of them.
    pub text: String,
    pub blocked: bool,
    pub unread: i64,
    tags: Vec<String>,
}

impl Shown {
    pub fn of(
        s: &State,
        post: &PostCard,
        tags: &[ForumTag],
        names: &HashMap<String, String>,
        channels: &mentions::Channels,
    ) -> Self {
        let blocked = s.blocks_user(post.author.id);
        let author = s.shown(
            Some(post.server_id),
            post.author.id,
            post.author.shown_name(),
            post.author.avatar_url.as_deref(),
        );
        let excerpt = post.excerpt.as_deref().unwrap_or_default();
        let text = if blocked {
            texts::card_blocked().to_owned()
        } else if !excerpt.is_empty() {
            mentions::readable(&markdown::plain_text(excerpt), names, channels)
        } else if post.files > 0 {
            texts::card_files(u64::from(post.files))
        } else {
            String::new()
        };
        Self {
            name: s.post_title(post),
            author: author.name.to_owned(),
            avatar: author.avatar_url.filter(|_| !blocked).map(str::to_owned),
            text,
            blocked,
            unread: s.post_unread(post.id),
            tags: chips::labels(tags, &post.tag_ids),
        }
    }
}

/// The row at the cursor, as wide as there is room; whether it was pressed.
pub fn show(ui: &mut Ui, images: &Images, post: &PostCard, shown: &Shown, now: Timestamp) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let unread = shown.unread > 0;
    let count = u32::try_from(shown.unread).unwrap_or(u32::MAX);

    // The end: when something was last written, and how much was answered.
    let replies = texts::card_replies(post.reply_count);
    let when = time::show_from_now(ui.ctx(), post.last_activity_at, now);
    let stamp = Block::single(ui, &when, FACT, c.muted);
    let answers = Block::single(ui, &post.reply_count.to_string(), FACT, c.muted);
    let below = if unread {
        badge::count_width(ui, count)
    } else {
        MARK_WIDTH + answers.width()
    };
    let end = stamp.width().max(below);

    let body = (width - TEXT_LEFT - PAD.x - end - GAP).max(40.0);
    let marks: Vec<(Icon, &str)> = [
        (post.pinned, Icon::Pin, texts::card_pinned()),
        (post.closed, Icon::Lock, texts::card_closed()),
    ]
    .into_iter()
    .filter(|(set, ..)| *set)
    .map(|(_, icon, label)| (icon, label))
    .collect();
    let marks_width = marks.len() as f32 * MARK_WIDTH;
    let tags = if body < TAGS_FROM { 0.0 } else { body * 0.4 };
    let tags = chips::width(ui, &shown.tags).min(tags);
    let weight = if unread { 700.0 } else { 600.0 };
    let room = body - marks_width - tags;
    let title = text::line(ui, &shown.name, TITLE.weight(weight), c.text, room);
    let said = if shown.text.is_empty() {
        shown.author.clone()
    } else {
        format!("{}: {}", shown.author, shown.text.replace('\n', " "))
    };
    let said = text::line(ui, &said, TEXT, c.muted, body);

    let inner = title.height() + 2.0 + said.height();
    let size = vec2(width, inner.max(AVATAR) + 2.0 * PAD.y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = egui::Id::unique(("gelabber-post-card", post.id));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    announce(&response, egui::Role::Link, &shown.name);
    let unread_label = texts::card_unread(shown.unread.max(0) as u64);
    ui.ctx().accesskit_node_builder(id, |node| {
        let marks = marks.iter().map(|(_, label)| *label);
        let mut said: Vec<&str> = marks.collect();
        said.extend(unread.then_some(unread_label.as_str()));
        said.extend([shown.author.as_str(), &replies, &when]);
        said.extend(shown.tags.iter().map(String::as_str));
        node.set_description(said.join(", "));
    });
    if !ui.is_rect_visible(rect) {
        return response.clicked();
    }
    let round = theme.radius.sm;
    if response.hovered() {
        ui.painter().rect_filled(rect, corner(round), c.hover);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_inset(ui.painter(), rect, round, &theme);
    }
    let face = pos2(rect.left() + PAD.x, rect.center().y - AVATAR / 2.0);
    Avatar::new(Some(post.author.id), &shown.author)
        .image(shown.avatar.as_deref(), images)
        .paint(ui, Rect::from_min_size(face, Vec2::splat(AVATAR)));
    let left = rect.left() + TEXT_LEFT;
    let top = rect.center().y - inner / 2.0;
    let mid = top + title.height() / 2.0;
    let mut x = left;
    for (i, (icon, label)) in marks.iter().enumerate() {
        let mark = Rect::from_min_size(pos2(x, mid - MARK / 2.0), Vec2::splat(MARK));
        icons::paint(ui.painter(), *icon, mark.min, MARK, c.muted);
        let named = ui.interact(mark, id.with(("mark", i)), Sense::hover());
        announce(&named, egui::Role::Image, label);
        Tooltip::new(label).on_hover(&named, Side::Above);
        x += MARK_WIDTH;
    }
    title.paint(ui.painter(), pos2(x, top));
    if tags > 0.0 {
        let from = x + title.width() + space::S2;
        chips::line(ui, &shown.tags, (from, left + body), mid, id);
    }
    let second = top + title.height() + 2.0;
    said.paint(ui.painter(), pos2(left, second));

    let right = rect.right() - PAD.x;
    let at = pos2(right - stamp.width(), mid - stamp.height() / 2.0);
    stamp.paint(ui.painter(), at);
    let mid = second + said.height() / 2.0;
    if unread {
        badge::count_badge(ui.painter(), ui, pos2(right, mid + 9.0), count, None);
    } else {
        let at = pos2(right - answers.width(), mid - answers.height() / 2.0);
        answers.paint(ui.painter(), at);
        let icon = pos2(at.x - MARK_WIDTH, mid - MARK / 2.0);
        icons::paint(ui.painter(), Icon::Chat, icon, MARK, c.muted);
    }
    response.clicked()
}
