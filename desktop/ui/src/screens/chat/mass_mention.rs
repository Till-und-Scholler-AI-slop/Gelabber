//! The question before an `@everyone` or `@here` in a large server (GEL-340;
//! web/src/messages/massMention.ts and Composer.tsx `MassMentionBar`).

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use egui::{Event, Id, Key, Modifiers, Pos2, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::markdown::{self, Inline};
use super::mentions::Member;
use crate::screens::settings::controls::place;
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner};
use crate::widgets::Button;

/// A server with more members than this asks.
const ASKS_ABOVE: usize = 25;

/// How many other people a mention reaches; not `exact` where it is at most
/// that many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    count: usize,
    exact: bool,
}

impl Reach {
    fn text(self) -> String {
        if self.exact {
            texts::composer_notifies(self.count as u64)
        } else {
            texts::composer_notifies_up_to(self.count as u64)
        }
    }
}

/// `massMentionReach`: whom sending `text` would notify all at once; `None`
/// where nobody asks: without `@everyone` or `@here`, in a small server and
/// where it reaches nobody. `audience` is who can see the channel.
pub fn reach(
    text: &str,
    members: &[Member],
    audience: &[Member],
    me: Option<Uuid>,
    online: Option<&HashSet<Uuid>>,
) -> Option<Reach> {
    if members.iter().filter(|m| m.is_person()).count() <= ASKS_ABOVE {
        return None;
    }
    let blocks = markdown::parse_message(text);
    let names = |word: &Inline| {
        blocks
            .iter()
            .flat_map(|b| b.inline_runs())
            .any(|r| holds(&r, word))
    };
    let everyone = names(&Inline::Everyone);
    if !everyone && !names(&Inline::Here) {
        return None;
    }
    let online = online.filter(|_| !everyone);
    let count = audience
        .iter()
        .filter(|m| m.is_person() && !m.is_bot() && Some(m.id) != me)
        .filter(|m| online.is_none_or(|online| online.contains(&m.id)))
        .count();
    (count > 0).then_some(Reach {
        count,
        exact: everyone || online.is_some(),
    })
}

fn holds(nodes: &[Inline], word: &Inline) -> bool {
    nodes.iter().any(|node| match node {
        Inline::Strong(c)
        | Inline::Em(c)
        | Inline::Underline(c)
        | Inline::Strike(c)
        | Inline::Spoiler(c) => holds(c, word),
        node => node == word,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Send,
    Edit,
}

/// The bar above the field, or in "Neuer Beitrag" above its buttons, for
/// this draft. It has the keyboard: Enter sends.
pub struct Question {
    pub draft: String,
    /// When the message is to go out; `None` sends it now.
    pub at: Option<DateTime<Utc>>,
    reach: Reach,
    /// The bar as the last frame drew it.
    bar: f32,
    /// "Senden" ("Planen") takes the keyboard with the next frame.
    focus: bool,
    /// One of its buttons has the keyboard, as the last frame drew it.
    keyed: bool,
}

/// The space under the bar.
const GAP: f32 = 8.0;
const PAD: f32 = 6.0;

impl Question {
    pub fn new(draft: String, reach: Reach, at: Option<DateTime<Utc>>) -> Self {
        Self {
            draft,
            at,
            reach,
            bar: control::SM + 2.0 * PAD,
            focus: true,
            keyed: false,
        }
    }

    /// Esc is its answer, not the dialog's around it.
    pub fn takes_esc(&self) -> bool {
        self.keyed
    }

    /// The height it takes above the field.
    pub fn height(&self) -> f32 {
        self.bar + GAP
    }

    /// `.lr-composer-ask`: the text and its two buttons, below it where the
    /// bar is too narrow.
    pub fn show(&mut self, ui: &mut Ui, at: Pos2, width: f32, id: Id) -> Option<Answer> {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let edit = Button::new(texts::composer_notifies_edit()).small().ghost();
        let send = match self.at {
            Some(_) => texts::schedule_confirm(),
            None => texts::composer_notifies_send(),
        };
        let send = Button::new(send).small().primary();
        let (edit_w, send_w) = (edit.natural_width(ui), send.natural_width(ui));
        let buttons = edit_w + GAP + send_w;
        let label = self.reach.text();
        let inner = width - 10.0 - PAD;
        let single = Block::single(ui, &label, text::UI, c.text);
        let beside = single.width() + GAP + buttons <= inner;
        let (line, bar) = if beside {
            (single, control::SM + 2.0 * PAD)
        } else {
            let wrapped = Block::wrapped(ui, &label, text::UI, c.text, inner);
            let bar = PAD + wrapped.height() + PAD + control::SM + PAD;
            (wrapped, bar)
        };
        let rect = Rect::from_min_size(at, vec2(width, self.bar));
        if bar != self.bar {
            self.bar = bar;
            ui.ctx().request_repaint();
        }
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.panel);
        // `inset 3px 0 0`, along the rounded corners.
        ui.painter()
            .with_clip_rect(rect.with_max_x(rect.left() + 3.0))
            .rect_filled(rect, corner(theme.radius.sm), c.accent);
        let text_y = if beside {
            rect.center().y - line.height() / 2.0
        } else {
            rect.top() + PAD
        };
        let text_rect = Rect::from_min_size(pos2(rect.left() + 10.0, text_y), line.size());
        line.paint(ui.painter(), text_rect.min);
        let read = ui.interact(text_rect, id.with("text"), Sense::hover());
        crate::widgets::announce(&read, egui::Role::Status, &label);

        // The Enter that asked, held down, does not answer.
        ui.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    Event::Key {
                        key: Key::Enter,
                        repeat: true,
                        pressed: true,
                        ..
                    }
                )
            });
        });
        let foot = rect.bottom() - PAD - control::SM;
        let send_at = pos2(rect.right() - PAD - send_w, foot);
        let edit_at = pos2(send_at.x - GAP - edit_w, foot);
        let mut button = |button: Button, at, width, salt| {
            let rect = Rect::from_min_size(at, vec2(width, control::SM));
            let builder = UiBuilder::new().max_rect(rect).id_salt(id.with(salt));
            place(ui, builder, |ui| ui.add(button))
        };
        let edit = button(edit, edit_at, edit_w, "edit");
        let send = button(send, send_at, send_w, "send");
        ui.ctx()
            .accesskit_node_builder(send.id, |node| node.set_description(label));
        if std::mem::take(&mut self.focus) {
            send.request_focus();
        }
        let has_keys = |id| ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id));
        self.keyed = has_keys(edit.id) || has_keys(send.id);
        let escaped = self.keyed && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if send.clicked() {
            Some(Answer::Send)
        } else {
            (edit.clicked() || escaped).then_some(Answer::Edit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `count` people; the first is me.
    fn people(count: u128) -> Vec<Member> {
        (1..=count)
            .map(|n| Member::person(Uuid::from_u128(n), format!("Person {n}")))
            .collect()
    }

    fn asked(text: &str, members: u128, online: Option<&[u128]>) -> Option<Reach> {
        let members = people(members);
        let online = online.map(|ids| ids.iter().map(|n| Uuid::from_u128(*n)).collect());
        let me = Some(Uuid::from_u128(1));
        reach(text, &members, &members, me, online.as_ref())
    }

    fn exactly(count: usize) -> Option<Reach> {
        Some(Reach { count, exact: true })
    }

    #[test]
    fn a_large_server_asks_for_everyone_and_here() {
        assert_eq!(asked("Hallo @everyone", 25, None), None);
        assert_eq!(asked("Hallo @everyone", 26, None), exactly(25));
        assert_eq!(asked("**@everyone** kommt", 40, None), exactly(39));
        // Only who is online, without me.
        assert_eq!(asked("@here", 40, Some(&[1, 2, 3])), exactly(2));
        let unknown = Reach {
            count: 39,
            exact: false,
        };
        assert_eq!(asked("@here", 40, None), Some(unknown));
        // Nobody else is there.
        assert_eq!(asked("@here", 40, Some(&[1])), None);
        for text in [
            "Hallo",
            "`@everyone`",
            "mail@here",
            "@everyones",
            "<@&role>",
        ] {
            assert_eq!(asked(text, 40, None), None, "{text}");
        }
    }

    #[test]
    fn only_who_sees_the_channel_counts() {
        let (members, mut audience) = (people(40), people(5));
        audience.push(Member {
            id: Uuid::from_u128(99),
            name: "Orga".into(),
            kind: super::super::mentions::Kind::Role(gelabber_client::RoleColor::Blue),
        });
        let me = Some(Uuid::from_u128(1));
        assert_eq!(
            reach("@everyone", &members, &audience, me, None),
            exactly(4)
        );
    }
}
