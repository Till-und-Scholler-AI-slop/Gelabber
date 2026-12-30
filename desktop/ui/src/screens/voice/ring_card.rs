//! The card of someone who rings the account into a call (GEL-202,
//! GEL-322): larger than a message's, with who is there already.

use egui::{Id, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::store::State;
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::screens::shell::common;
use crate::screens::shell::overlays::message_toasts::{paint_card, sentence};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, motion as times, space};
use crate::widgets::{Button, motion};

/// The caller's picture, and one of those who are there already.
const CALLER: f32 = 56.0;
const FACE: f32 = 24.0;
/// How far the next face lies from the one before.
const FACE_STEP: f32 = 18.0;
/// So many faces, then "+3".
const FACES: usize = 4;
pub const HEIGHT: f32 = 2.0 * space::S4 + CALLER + space::S4 + control::FLOAT;

/// The edge pulses so often, each time so long, and then stands still.
const PULSES: f64 = 4.0;
const PULSE: f64 = 2.4;
/// How far a pulse reaches.
const REACH: f32 = 6.0;

/// Who rings, and into what.
pub struct Card<'a> {
    pub ring: Uuid,
    pub server: Uuid,
    pub channel: Uuid,
    /// The call of a conversation: "Annehmen" and "Ablehnen".
    pub call: bool,
    pub person: Option<Uuid>,
    pub name: &'a str,
    pub avatar: Option<&'a str>,
    /// The server.
    pub place: &'a str,
    /// "Mira holt dich in Sofa".
    pub words: &'a str,
}

struct Face {
    user: Uuid,
    name: String,
    avatar: Option<String>,
}

/// Who is in the channel besides the caller and the account itself.
fn faces(s: &State, card: &Card) -> Vec<Face> {
    let me = s.me().map(|me| me.id);
    let detail = s.server_details.get(&card.server);
    let here = s.voice_occupants(card.server, card.channel);
    here.into_iter()
        .map(|(user, _)| user)
        .filter(|user| Some(*user) != me && Some(*user) != card.person)
        .filter_map(|user| {
            let member = detail?.members.iter().find(|m| m.user_id == user)?;
            let shown = s.shown_member(member);
            Some(Face {
                user,
                name: member.name.clone(),
                avatar: shown.avatar_url.map(str::to_owned),
            })
        })
        .collect()
}

/// The light at the card's edge, 0 to 1 through a pulse; `None` once it
/// stands still.
fn pulse(since: f64, now: f64) -> Option<f32> {
    let at = (now - since) / PULSE;
    (at < PULSES).then(|| at.fract() as f32)
}

/// Draws the card into `rect`; whether it was answered, and with yes.
pub fn show(ui: &mut Ui, app: &AppCtx, rect: Rect, card: &Card) -> Option<bool> {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let id = Id::unique(("gelabber-ring-card", card.ring));
    let response = ui.interact(rect, id, egui::Sense::hover());
    crate::widgets::announce(&response, egui::Role::Status, card.words);
    ctx.accesskit_node_builder(id, |node| node.set_live(egui::accesskit::Live::Polite));

    let now = ui.input(|i| i.time);
    let since = ui.data_mut(|d| *d.get_temp_mut_or(id, now));
    if !times::reduced(&ctx)
        && let Some(at) = pulse(since, now)
    {
        let far = motion::ease_out(at);
        let ink = c.accent.gamma_multiply(0.5 * (1.0 - far));
        let edge = rect.expand(REACH * far);
        ui.painter().rect_stroke(
            edge,
            corner(theme.radius.lg + REACH * far),
            Stroke::new(2.0, ink),
            StrokeKind::Outside,
        );
        motion::keep_moving(&ctx);
    }
    let fill = paint_card(ui.painter(), &theme, rect, false, false);

    let inner = rect.shrink(space::S4);
    let caller = Rect::from_min_size(inner.min, Vec2::splat(CALLER));
    common::avatar(
        ui,
        app.images,
        caller,
        card.person,
        card.name,
        card.avatar,
        20.0,
        1.0,
        fill,
    );
    let left = caller.right() + space::S3;
    let width = inner.right() - left;
    let place = common::line(ui, card.place, text::META, c.muted, width);
    let words = sentence(ui, card.words, c.text, width, 2);
    let top = caller.center().y - (place.height() + words.height()) / 2.0;
    place.paint(ui.painter(), pos2(left, top));
    words.paint(ui.painter(), pos2(left, top + place.height()));

    let (yes, no) = if card.call {
        (texts::call_accept(), texts::call_decline())
    } else {
        (texts::ring_join(), texts::ring_later())
    };
    let row = Rect::from_min_max(
        pos2(inner.left(), inner.bottom() - control::FLOAT),
        inner.max,
    );
    let mut right = row.right();
    let mut put = |ui: &mut Ui, button: Button| {
        let size = vec2(button.natural_width(ui), control::FLOAT);
        let at = Rect::from_min_size(pos2(right - size.x, row.top()), size);
        right = at.left() - space::S2;
        let response = ui.put(at, button);
        ctx.accesskit_node_builder(response.id, |node| node.set_description(card.words));
        response.clicked()
    };
    let yes = put(ui, Button::new(yes).small().primary());
    let no = put(ui, Button::new(no).small());

    if !card.call {
        let there = app.client.with_state(|s| faces(s, card));
        let many = there.len();
        let mut x = row.left();
        for face in there.iter().take(FACES) {
            let size = Vec2::splat(FACE);
            let at = Rect::from_min_size(pos2(x, row.center().y - FACE / 2.0), size);
            // Each lies on the one before, with an edge of the card between.
            ui.painter()
                .circle_filled(at.center(), FACE / 2.0 + 2.0, fill);
            let avatar = face.avatar.as_deref();
            let user = Some(face.user);
            common::avatar(
                ui, app.images, at, user, &face.name, avatar, 10.0, 1.0, fill,
            );
            x += FACE_STEP;
        }
        if many > FACES {
            let more = format!("+{}", many - FACES);
            let more = Block::single(ui, &more, text::META, c.muted);
            let x = x + FACE - FACE_STEP + space::S1;
            common::paint_mid(ui.painter(), &more, x, row.center().y);
        }
    }
    (yes || no).then_some(yes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The edge pulses a few times and then stands still, so a ring nobody
    /// answers does not keep the window drawing.
    #[test]
    fn the_pulse_comes_to_rest() {
        assert_eq!(pulse(10.0, 10.0), Some(0.0));
        let half = pulse(10.0, 10.0 + PULSE / 2.0).expect("it pulses");
        assert!((half - 0.5).abs() < 0.01);
        assert_eq!(pulse(10.0, 10.0 + PULSE * PULSES), None);
    }
}
