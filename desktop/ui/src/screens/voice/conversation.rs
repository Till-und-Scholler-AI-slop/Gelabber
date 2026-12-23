//! A DM's or group's call (GEL-322) on the conversation's page. Whoever is
//! in it sees the stage of a voice channel (page.rs) with [`answers`] under
//! its header; the others see [`running`] over the messages.

use std::time::Instant;

use egui::{Id, Rect, Role, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::CallAnswer;
use gelabber_client::store::collation_key;
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session::{self, Room};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::shell::common::{self, paint_mid};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::Button;

const LINE: f32 = 44.0;
const ROW: f32 = 24.0;
const PAD: Vec2 = vec2(20.0, 6.0);

/// Whether the page of `conversation` is its call's stage.
pub fn on_stage(app: &AppCtx, conversation: Uuid) -> bool {
    session::in_own_call(app, conversation, conversation)
}

/// How many people are in the call of `conversation`.
pub fn people(app: &AppCtx, conversation: Uuid) -> usize {
    app.client
        .with_state(|s| s.voice_occupants(conversation, conversation).len())
}

fn word(answer: CallAnswer, rings: bool) -> Option<&'static str> {
    match answer {
        CallAnswer::Ringing if rings => Some(texts::call_ringing()),
        CallAnswer::Ringing => Some(texts::call_no_answer()),
        CallAnswer::Declined => Some(texts::call_declined()),
        CallAnswer::Limited => Some(texts::call_limited()),
        CallAnswer::Other => None,
    }
}

/// How the people this device called in `room` answer, from the top of
/// `page`; whoever joined is on the stage instead. Returns its height.
pub fn answers(ui: &mut Ui, app: &AppCtx, room: &Room, page: Rect) -> f32 {
    let now = Instant::now();
    let (until, mut called) = app.client.with_state(|s| {
        let Some(answers) = s.call_answers(room.channel) else {
            return (now, Vec::new());
        };
        let rings = answers.until > now;
        let called = answers
            .people
            .iter()
            .filter(|(user, _)| room.person(**user).is_none())
            .filter_map(|(user, answer)| {
                let peer = s.conversation_person(room.channel, *user)?;
                let name = s.display_name(*user, peer.shown_name()).to_owned();
                Some((*user, name, word(*answer, rings)?))
            })
            .collect();
        (answers.until, called)
    });
    if called.is_empty() {
        return 0.0;
    }
    if until > now {
        ui.ctx().request_repaint_after(until - now);
    }
    called.sort_by_cached_key(|(user, name, _)| (collation_key(name), *user));
    let c = Theme::of(ui.ctx()).c;
    let (left, right) = (page.left() + PAD.x, page.right() - PAD.x);
    let (mut x, mut mid) = (left, page.top() + PAD.y + ROW / 2.0);
    for (user, name, word) in called {
        let how = Block::single(ui, word, text::UI, c.muted);
        let room_for = (right - left - 6.0 - how.width()).max(24.0);
        let who = common::line(ui, &name, text::UI.weight(600.0), c.text, room_for);
        let width = who.width() + 6.0 + how.width();
        if x > left && x + width > right {
            (x, mid) = (left, mid + ROW);
        }
        paint_mid(ui.painter(), &who, x, mid);
        paint_mid(ui.painter(), &how, x + who.width() + 6.0, mid);
        let rect = Rect::from_min_size(pos2(x, mid - ROW / 2.0), vec2(width, ROW));
        let id = Id::unique(("gelabber-call-answer", room.channel, user));
        let said = ui.interact(rect, id, Sense::hover());
        crate::widgets::announce(&said, Role::Status, &format!("{name}: {word}"));
        ui.ctx()
            .accesskit_node_builder(id, |n| n.set_live(egui::accesskit::Live::Polite));
        x += width + 20.0;
    }
    let bottom = mid + ROW / 2.0 + PAD.y;
    crate::widgets::rule_h(ui.painter(), c.border, page.x_range(), bottom);
    bottom + 1.0 - page.top()
}

/// "Anruf läuft", with how many are in it and "Beitreten", from the top of
/// `page` while the call of `conversation` runs. Returns its height.
pub fn running(ui: &mut Ui, app: &mut AppCtx, conversation: Uuid, page: Rect) -> f32 {
    let count = people(app, conversation);
    if count == 0 || on_stage(app, conversation) {
        return 0.0;
    }
    let c = Theme::of(ui.ctx()).c;
    let rect = Rect::from_min_size(page.min, vec2(page.width(), LINE));
    ui.painter().rect_filled(rect, 0.0, c.panel);
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), rect.bottom() - 1.0);
    let mid = rect.top() + (LINE - 1.0) / 2.0;
    let join = Button::new(texts::room_join()).small().primary();
    let width = join.natural_width(ui);
    let button = Rect::from_min_size(
        pos2(rect.right() - PAD.x - width, mid - 16.0),
        vec2(width, 32.0),
    );
    let x = rect.left() + PAD.x;
    icons::paint(
        ui.painter(),
        Icon::Phone,
        pos2(x, mid - 8.0),
        16.0,
        c.online_text,
    );
    let x = x + 16.0 + 8.0;
    let said = format!("{} · {}", texts::call_running(), texts::call_people(count));
    let line = common::line(ui, &said, text::UI, c.text, button.left() - 10.0 - x);
    paint_mid(ui.painter(), &line, x, mid);
    let status = ui.interact(
        Rect::from_min_size(pos2(x, mid - line.height() / 2.0), line.size()),
        Id::unique(("gelabber-call-running", conversation)),
        Sense::hover(),
    );
    crate::widgets::announce(&status, Role::Status, &said);
    if ui.put(button, join).clicked() {
        session::join(ui.ctx(), app, conversation, conversation);
    }
    LINE
}
