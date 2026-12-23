//! A post in its forum's list (web forums/ForumCard.tsx): all of it is one
//! link to the post.

use std::collections::HashMap;

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::{ForumTag, PostCard, State, Timestamp};
use gelabber_i18n::forums as texts;

use super::chips::{self, Chip};
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::chat::{markdown, mentions, time};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Avatar, announce, badge};

const PAD: Vec2 = vec2(15.0, 13.0);
const AVATAR: f32 = 32.0;
const GAP: f32 = 12.0;
/// In the lines of the 16px text around it.
const TITLE: TextStyle = TextStyle::new(15.0, 600.0, 24.5 / 15.0);
const TEXT: TextStyle = TextStyle::new(14.0, 400.0, 1.5);
const FACT: TextStyle = TextStyle::new(13.0, 400.0, 1.5);
const MARK: f32 = 14.0;
/// Between the lines of a card.
const LINE_GAP: f32 = 4.0;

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

/// The card at the cursor, as wide as there is room; whether it was pressed.
pub fn show(ui: &mut Ui, images: &Images, post: &PostCard, shown: &Shown, now: Timestamp) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let unread = shown.unread > 0;
    let count = u32::try_from(shown.unread).unwrap_or(u32::MAX);
    let badge = if unread {
        badge::count_width(ui, count) + GAP
    } else {
        0.0
    };
    let body = (width - 2.0 * PAD.x - AVATAR - GAP - badge).max(40.0);

    let marks: Vec<(Icon, &str)> = [
        (post.pinned, Icon::Pin, texts::card_pinned()),
        (post.closed, Icon::Lock, texts::card_closed()),
    ]
    .into_iter()
    .filter(|(set, ..)| *set)
    .map(|(_, icon, label)| (icon, label))
    .collect();
    let marks_width = marks.len() as f32 * (MARK + 6.0);
    let weight = if unread { 750.0 } else { 600.0 };
    let title = Block::wrapped(
        ui,
        &shown.name,
        TITLE.weight(weight),
        c.text,
        body - marks_width,
    );
    let excerpt = (!shown.text.is_empty()).then(|| {
        let mut job = text::job(&shown.text, TEXT, c.muted, Some(body));
        job.wrap.max_rows = 2;
        Block::new(ui, job, TEXT)
    });
    let replies = texts::card_replies(post.reply_count);
    let when = time::format_from_now(post.last_activity_at, now);
    let facts: Vec<Block> = [shown.author.as_str(), &replies, &when]
        .into_iter()
        .map(|fact| text::line(ui, fact, FACT, c.muted, body))
        .collect();
    let tags: Vec<Chip> = shown
        .tags
        .iter()
        .map(|tag| Chip::new(ui, tag, body))
        .collect();
    let sizes = facts
        .iter()
        .map(|fact| (fact.size(), GAP))
        .chain(tags.iter().map(|tag| (tag.size(), chips::GAP)));
    let (spots, facts_height) = flow(sizes, body);

    let excerpt_height = excerpt.as_ref().map_or(0.0, |e| e.height() + LINE_GAP);
    let inner = title.height() + LINE_GAP + excerpt_height + facts_height;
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
    let (fill, border) = if response.hovered() {
        (c.hover, c.border_strong)
    } else {
        (c.panel, c.border)
    };
    let round = theme.radius.lg;
    let painter = ui.painter();
    painter.rect(
        rect,
        corner(round),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, rect, round, &theme);
    }
    let at = rect.min + PAD;
    Avatar::new(Some(post.author.id), &shown.author)
        .image(shown.avatar.as_deref(), images)
        .paint(ui, Rect::from_min_size(at, Vec2::splat(AVATAR)));
    let left = at.x + AVATAR + GAP;
    let mut x = left;
    for (i, (icon, label)) in marks.iter().enumerate() {
        let mark = Rect::from_min_size(
            pos2(x, at.y + (TITLE.line_px() - MARK) / 2.0),
            Vec2::splat(MARK),
        );
        icons::paint(ui.painter(), *icon, mark.min, MARK, c.muted);
        let named = ui.interact(mark, id.with(("mark", i)), Sense::hover());
        announce(&named, egui::Role::Image, label);
        Tooltip::new(label).on_hover(&named, Side::Above);
        x += MARK + 6.0;
    }
    title.paint(ui.painter(), pos2(x, at.y + 1.0));
    let mut y = at.y + title.height() + LINE_GAP;
    if let Some(excerpt) = &excerpt {
        excerpt.paint(ui.painter(), pos2(left, y));
        y += excerpt.height() + LINE_GAP;
    }
    let (fact_spots, tag_spots) = spots.split_at(facts.len());
    for (fact, spot) in facts.iter().zip(fact_spots) {
        fact.paint(ui.painter(), pos2(left, y) + *spot);
    }
    for (tag, spot) in tags.iter().zip(tag_spots) {
        tag.paint(ui, pos2(left, y) + *spot);
    }
    if unread {
        let corner = pos2(rect.right() - PAD.x, at.y + 18.0);
        badge::count_badge(ui.painter(), ui, corner, count, None);
    }
    response.clicked()
}

/// Where items of these sizes go in lines `width` wide, each with the gap
/// after it, centred in its line, and how tall the lines are together.
fn flow(items: impl Iterator<Item = (Vec2, f32)>, width: f32) -> (Vec<Vec2>, f32) {
    let line = FACT.line_px().max(chips::HEIGHT);
    let mut at = Vec2::ZERO;
    let mut gap = 0.0;
    let spots = items
        .map(|(size, after)| {
            if at.x > 0.0 && at.x + gap + size.x > width {
                at = vec2(0.0, at.y + line + LINE_GAP);
            } else {
                at.x += gap;
            }
            let spot = vec2(at.x, at.y + (line - size.y) / 2.0);
            at.x += size.x;
            gap = after;
            spot
        })
        .collect();
    (spots, at.y + line)
}
