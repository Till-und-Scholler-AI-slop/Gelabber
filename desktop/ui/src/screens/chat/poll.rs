//! Polls (GEL-90): the card in place of a message's text: each answer over
//! its bar, amber only where the reader voted;
//! and what a poll or a line of the server's says where a message has one
//! line.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use egui::{Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{Message, Poll};
use gelabber_i18n::polls as texts;

use super::{markdown, mentions};
use crate::icons::{self, Icon};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix, space};
use crate::widgets::{self, tooltip};

const WIDTH: f32 = 420.0;
const PAD: f32 = space::S3;
/// Between the question, the answers and the foot.
const GAP: f32 = space::S1;
/// How far a row's hover reaches past its text.
const REACH: f32 = 8.0;
const ROW_PAD: f32 = 7.0;
/// The bar under an answer, and the room over it.
const BAR: f32 = 4.0;
const BAR_GAP: f32 = 5.0;
const CHECK: f32 = 14.0;
/// Between an answer, its tag, the check and the share.
const NEXT: f32 = 6.0;
/// How long a bar takes to its new length.
const BAR_GROWS: f32 = 0.2;

const QUESTION: TextStyle = text::BODY.weight(600.0);
const ANSWER: TextStyle = text::BODY;
const NOTE: TextStyle = text::META;
const TAG: TextStyle = NOTE.weight(600.0);

/// `plainLine`: a poll or a line of the server's as one line of plain text;
/// `None` for a message someone wrote.
pub fn plain_line(message: &Message) -> Option<String> {
    if message.system.is_some() {
        return Some(super::system::text(message));
    }
    message
        .poll
        .as_ref()
        .map(|_| texts::summary(&message.content))
}

/// A message as the one plain line of a preview: [`plain_line`], else its
/// text without marks and with names for its mentions.
pub fn one_line(
    message: &Message,
    names: &HashMap<String, String>,
    channels: &mentions::Channels,
) -> String {
    plain_line(message).unwrap_or_else(|| {
        mentions::readable(&markdown::plain_text(&message.content), names, channels)
    })
}

/// Whole minutes until the poll ends, the started one counted; `None` once
/// it ended, also before the server says so.
fn minutes_left(poll: &Poll, now: DateTime<Utc>) -> Option<u64> {
    let left = (poll.ends_at - now).num_milliseconds();
    (!poll.ended(now)).then(|| u64::try_from(left).unwrap_or(0).div_ceil(60_000))
}

/// "Noch 2 Tage, 3 Personen haben abgestimmt".
pub fn foot(poll: &Poll, now: DateTime<Utc>) -> String {
    let people = u64::try_from(poll.voters).unwrap_or(0);
    let left = minutes_left(poll, now).map_or(texts::ended().into(), texts::time_left);
    if people == 0 {
        return left;
    }
    format!("{left}, {}", texts::voted(people))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PollAction {
    Vote(usize),
    /// Who voted for the answer, and its text.
    Voters(usize, String),
    /// The pointer rests on the answer, whose share is here: how many voted
    /// for it and who.
    Peek(usize, Rect),
    End,
}

/// What the reader may do with the poll.
#[derive(Clone, Copy, Debug)]
pub struct Rights {
    /// The card is in the conversation, not in a message's context.
    pub actions: bool,
    pub vote: bool,
    pub end: bool,
}

struct Answer {
    /// Relative to the card.
    rect: Rect,
    /// The share's button, at the right end of the row.
    count_rect: Rect,
    text: Block,
    tag: Option<Block>,
    /// "67 %".
    count: Block,
    share: f32,
    mine: bool,
    /// A click on the row does something.
    live: bool,
    /// The row's accessible name, and the count's, a button once someone
    /// voted.
    name: String,
    count_name: Option<String>,
}

pub struct Card {
    pub height: f32,
    width: f32,
    question: Block,
    hint: Option<(f32, Block)>,
    answers: Vec<Answer>,
    foot: (f32, Block),
    end: Option<(Rect, Block)>,
}

pub fn layout(
    ui: &Ui,
    question: &str,
    poll: &Poll,
    rights: Rights,
    now: DateTime<Utc>,
    column: f32,
) -> Card {
    let c = Theme::of(ui.ctx()).c;
    let ended = poll.ended(now);
    let width = column.min(WIDTH);
    let inner = width - 2.0 * PAD;
    let question = Block::wrapped(ui, question, QUESTION, c.text, inner);
    let mut y = PAD + question.height();
    let hint = (!ended).then(|| {
        let hint = if poll.multiple {
            texts::hint_multiple()
        } else {
            texts::hint_one()
        };
        let block = Block::wrapped(ui, hint, NOTE, c.muted, inner);
        y += 2.0;
        let top = y;
        y += block.height();
        (top, block)
    });
    y += GAP;
    let mut answers = Vec::new();
    for (index, answer) in poll.answers.iter().enumerate() {
        let won = ended && poll.leads(index);
        let mine = poll.voted(index);
        let percent = poll.percent(index);
        let votes = texts::votes(u64::try_from(answer.votes).unwrap_or(0));
        let share = texts::share(percent);
        let strong = mine || won;
        let count = Block::single(ui, &share, NOTE, if strong { c.text } else { c.muted });
        let tag = won.then(|| Block::single(ui, texts::winner(), TAG, c.muted));
        // The check has its place before there is a vote: nothing moves
        // aside for it.
        let end = count.width() + NEXT + CHECK + NEXT;
        let room = inner - end - tag.as_ref().map_or(0.0, |t| t.width() + NEXT);
        let style = if won { ANSWER.weight(600.0) } else { ANSWER };
        let text = Block::wrapped(ui, &answer.text, style, c.text, room.max(40.0));
        let height = (text.height() + BAR_GAP + BAR + 2.0 * ROW_PAD).round();
        let rect = Rect::from_min_size(pos2(PAD - REACH, y), vec2(inner + 2.0 * REACH, height));
        y += height;
        let mut name = format!("{}, {votes}, {share}", answer.text);
        if won {
            name = format!("{name}, {}", texts::winner());
        }
        let asked = (answer.votes > 0)
            .then(|| format!("{votes}, {share}, {}", texts::votes_for(&answer.text)));
        let at = pos2(PAD + inner - count.width(), rect.top() + ROW_PAD);
        let count_rect = Rect::from_min_size(at, vec2(count.width(), ANSWER.line_px()));
        answers.push(Answer {
            rect,
            count_rect: count_rect.expand2(vec2(REACH, 4.0)),
            text,
            tag,
            share: percent as f32 / 100.0,
            mine,
            live: rights.actions && !ended && (rights.vote || mine),
            name,
            count_name: asked,
            count,
        });
    }
    y += GAP;
    let foot_text = Block::wrapped(ui, &foot(poll, now), NOTE, c.muted, inner);
    let foot = (y, foot_text);
    y += foot.1.height();
    let end = (rights.actions && rights.end && !ended).then(|| {
        let label = Block::single(ui, texts::end(), NOTE, c.text);
        // On a line of its own where the card is too narrow for both.
        let at = if foot.1.width() + 12.0 + label.width() <= inner {
            pos2(width - PAD - label.width(), foot.0)
        } else {
            y += 4.0;
            let at = pos2(PAD, y);
            y += label.height();
            at
        };
        (Rect::from_min_size(at, label.size()), label)
    });
    Card {
        height: y + PAD,
        width,
        question,
        hint,
        answers,
        foot,
        end,
    }
}

pub struct Painted {
    pub action: Option<PollAction>,
    /// A right click anywhere on the card, which lies over the row.
    pub menu: bool,
}

impl Card {
    /// Paints the card at `at`; `text` is the message's selectable text.
    pub fn paint(
        &self,
        ui: &mut Ui,
        poll: &Poll,
        at: Pos2,
        id: egui::Id,
        now: DateTime<Utc>,
        text: &mut Option<egui::Response>,
    ) -> Painted {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let id = id.with("poll");
        let mut out = Painted {
            action: None,
            menu: false,
        };
        let card = widgets::snap(
            ui.ctx(),
            Rect::from_min_size(at, vec2(self.width, self.height)),
        );
        let at = card.min;
        ui.painter()
            .rect_filled(card, corner(theme.radius.sm), c.surface);
        let question_at = at + Vec2::splat(PAD);
        let selectable = self.question.select(ui, id.with("question"), question_at);
        self.question.paint_selectable(ui, &selectable, question_at);
        text::join(text, selectable);
        if let Some((y, hint)) = &self.hint {
            label(ui, hint, at + vec2(PAD, *y), id.with("hint"));
        }
        for (index, answer) in self.answers.iter().enumerate() {
            let id = id.with(index);
            let rect = answer.rect.translate(at.to_vec2());
            let sense = if answer.live {
                Sense::click()
            } else {
                Sense::hover()
            };
            let row = ui.interact(rect, id, sense);
            row.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::Button,
                    answer.live,
                    answer.mine,
                    &answer.name,
                )
            });
            let count = answer.count_name.as_ref().map(|name| {
                let rect = answer.count_rect.translate(at.to_vec2());
                let count = ui.interact(rect, id.with("count"), Sense::click());
                widgets::announce(&count, egui::Role::Button, name);
                count
            });
            answer.paint(ui, &theme, rect, &row, count.as_ref());
            if poll.answers[index].votes > 0
                && (tooltip::hovered(&row) || count.as_ref().is_some_and(tooltip::hovered))
            {
                let at = answer.count_rect.translate(at.to_vec2());
                out.action = Some(PollAction::Peek(index, at));
            }
            if row.clicked() {
                out.action = Some(PollAction::Vote(index));
            }
            if count.as_ref().is_some_and(|c| c.clicked()) {
                let name = poll.answers[index].text.clone();
                out.action = Some(PollAction::Voters(index, name));
            }
            out.menu |= row.secondary_clicked() || count.is_some_and(|c| c.secondary_clicked());
        }
        let foot_at = at + vec2(PAD, self.foot.0);
        label(ui, &self.foot.1, foot_at, id.with("foot"));
        if let Some((rect, block)) = &self.end {
            let rect = rect.translate(at.to_vec2());
            let end = ui.interact(rect, id.with("end"), Sense::click());
            widgets::announce(&end, egui::Role::Button, texts::end());
            text_button(ui, &theme, Some(&end), rect, block);
            if end.clicked() {
                out.action = Some(PollAction::End);
            }
            out.menu |= end.secondary_clicked();
        }
        if minutes_left(poll, now).is_some() {
            // The time left changes with the minute, not before.
            let left = (poll.ends_at - now).num_milliseconds();
            let next = u64::try_from((left - 1).rem_euclid(60_000)).unwrap_or(0) + 1;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(next));
        }
        out
    }
}

impl Answer {
    fn paint(
        &self,
        ui: &Ui,
        theme: &Theme,
        rect: Rect,
        row: &egui::Response,
        count: Option<&egui::Response>,
    ) {
        let c = theme.c;
        let radius = theme.radius.xs;
        let painter = ui.painter();
        let hovered = self.live && (row.hovered() || count.is_some_and(|c| c.hovered()));
        if hovered {
            painter.rect_filled(rect, corner(radius), c.hover);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let line = rect.shrink2(vec2(REACH, ROW_PAD));
        let first = line.top() + ANSWER.line_px() / 2.0;
        let middle = |block: &Block| first - block.height() / 2.0;
        self.text.paint(painter, line.min);
        if let Some(tag) = &self.tag {
            let at = pos2(line.left() + self.text.width() + NEXT, middle(tag));
            tag.paint(painter, at);
        }
        let shown = Rect::from_min_size(
            pos2(line.right() - self.count.width(), middle(&self.count)),
            self.count.size(),
        );
        if self.mine {
            let at = pos2(shown.left() - NEXT - CHECK, first - CHECK / 2.0);
            icons::paint(painter, Icon::Check, at, CHECK, c.accent_text);
        }
        text_button(ui, theme, count, shown, &self.count);

        let track = line.with_min_y(line.bottom() - BAR);
        painter.rect_filled(track, corner(BAR / 2.0), mix(c.surface, c.text, 0.1));
        let share = Rect::from_min_size(Pos2::ZERO, vec2(self.share, 1.0));
        let share = widgets::motion::moved_rect(ui.ctx(), row.id.with("bar"), share, BAR_GROWS);
        if share.width() > 0.0 {
            // Never shorter than its round ends.
            let width = (track.width() * share.width()).max(BAR);
            let mine = widgets::motion::toggled(ui.ctx(), row.id.with("mine"), self.mine);
            let fill = widgets::lerp(mix(c.surface, c.text, 0.45), c.accent, mine);
            painter.rect_filled(
                track.with_max_x(track.left() + width),
                corner(BAR / 2.0),
                fill,
            );
        }
        if row.has_focus() && widgets::keyboard_focus(ui.ctx()) {
            widgets::focus_ring_edge(painter, rect, radius, theme);
        }
    }
}

/// A button that is only its text: underlined under the pointer.
/// `None`: there is nothing to ask for, it is text.
fn text_button(
    ui: &Ui,
    theme: &Theme,
    response: Option<&egui::Response>,
    rect: Rect,
    block: &Block,
) {
    block.paint(ui.painter(), rect.min);
    let Some(response) = response else {
        return;
    };
    if response.hovered() {
        let color = block.galley.job.sections[0].format.color;
        widgets::link::underline(
            ui.painter(),
            block.style,
            rect.top(),
            rect.left(),
            rect.right(),
            color,
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() && widgets::keyboard_focus(ui.ctx()) {
        widgets::focus_ring(ui.painter(), rect, 2.0, theme);
    }
}

fn label(ui: &Ui, block: &Block, at: Pos2, id: egui::Id) {
    block.paint(ui.painter(), at);
    let response = ui.interact(Rect::from_min_size(at, block.size()), id, Sense::hover());
    widgets::announce(&response, egui::Role::Label, block.galley.text());
}
