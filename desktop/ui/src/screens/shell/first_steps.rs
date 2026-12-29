//! The room of a new server on its overview: the owner's seat beside free
//! ones, the way in and the link that brings someone else. It folds away
//! once someone joined, or when the owner hides it, which this device
//! keeps per account.

use chrono::{DateTime, TimeDelta, Utc};
use egui::{Align, Id, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{ChannelKind, Client, Role, ServerDetail};
use gelabber_i18n::{common as common_texts, servers};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common;
use super::new_server::first_channel;
use super::state::{self, InviteState};
use super::{dialogs, overlays};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::voice::{look, session};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::unfold::{openness, unfold};
use crate::widgets::{Button, ButtonVariant, IconButton, copy_button, travel};

const SHOWN_DAYS: i64 = 30;
/// The seats of [`seats`].
const SEATS: usize = 4;
/// The widest the link gets.
const LINK: f32 = 420.0;

/// What this device keeps of one server's first steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub hidden: bool,
}

/// Whether the reader owns the server, it is new and nobody else is there.
fn offered(detail: &ServerDetail, now: DateTime<Utc>) -> bool {
    let server = &detail.server;
    server.role == Role::Owner
        && now - server.created_at < TimeDelta::days(SHOWN_DAYS)
        && detail.people() <= 1
}

fn fold(server: Uuid) -> Id {
    Id::unique(("first-steps", server))
}

/// The first steps for whoever reads the overview.
pub struct FirstSteps {
    open: bool,
    hidden: bool,
    room: Option<Uuid>,
}

impl FirstSteps {
    pub fn of(ui: &Ui, app: &AppCtx, detail: &ServerDetail) -> Self {
        let me = app.client.with_state(|s| s.me().map(|m| m.id));
        let hidden = state::memory(ui.ctx(), me)
            .first_steps
            .get(&detail.server.id)
            .is_some_and(|kept| kept.hidden);
        Self {
            open: !hidden && offered(detail, Utc::now()),
            hidden,
            room: first_channel(detail, ChannelKind::Voice).map(|c| c.id),
        }
    }

    /// Whether they show.
    pub fn shown(&self) -> bool {
        self.open
    }

    /// Whether they show the call in `channel`.
    pub fn shows_room(&self, channel: Uuid) -> bool {
        self.open && self.room == Some(channel)
    }

    /// Whether the overview still says "Noch keine weiteren Mitglieder.".
    pub fn leave_the_hint(&self) -> bool {
        !self.open && !self.hidden
    }

    /// Draws them `gap` under `y` as far as they are open; returns the
    /// bottom.
    pub fn show(
        &self,
        ui: &mut Ui,
        app: &mut AppCtx,
        detail: &ServerDetail,
        (left, y, width): (f32, f32, f32),
        gap: f32,
    ) -> f32 {
        let id = fold(detail.server.id);
        let t = openness(ui.ctx(), id, self.open);
        if t <= 0.0 {
            return y;
        }
        let area = Rect::from_min_size(pos2(left, y + gap * t), vec2(width, f32::INFINITY));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(area)
                .layout(Layout::top_down(Align::Min)),
        );
        unfold(&mut child, id, self.open, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.content(ui, app, detail);
        });
        child.min_rect().bottom()
    }

    fn content(&self, ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let server = detail.server.id;
        let c = Theme::of(ui.ctx()).c;
        let room = detail.channels.iter().find(|c| Some(c.id) == self.room);
        let inside = room.is_some_and(|room| session::in_own_call(app, server, room.id));

        // The room's name, and on the right the way to be rid of it all.
        let size = vec2(ui.available_width(), control::SM);
        let (head, _) = ui.allocate_exact_size(size, Sense::hover());
        let name = room.map_or(servers::first_steps_title(), |room| room.name());
        let title = Block::single(ui, name, text::TITLE_SM, c.text);
        let at = pos2(head.left(), head.center().y - title.height() / 2.0);
        title.paint(ui.painter(), at);
        let read = ui.interact(
            Rect::from_min_size(at, title.size()),
            fold(server).with("title"),
            Sense::hover(),
        );
        crate::widgets::announce(&read, egui::Role::Heading, name);
        let close = Rect::from_min_size(
            pos2(head.right() - control::SM, head.top()),
            vec2(control::SM, control::SM),
        );
        let hide = IconButton::new(Icon::Close, servers::first_steps_hide()).at(close);
        if ui.add(hide).clicked() {
            set_hidden(ui.ctx(), app.client, server, true);
            app.toasts.steps_hidden(server);
        }

        if let Some(room) = room {
            ui.add_space(space::S3);
            let label = servers::first_steps_enter(room.name());
            let button = || Button::new(&label).primary();
            let button_w = button().natural_width(ui);
            let side = 48.0;
            let seats_w = seats_width(side);
            let beside = seats_w + space::S6 + button_w <= ui.available_width();
            let (row, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), seats_height(ui, side)),
                Sense::hover(),
            );
            let mine = inside.then_some(server);
            seats(ui, app, pos2(row.left(), row.top()), side, mine);
            if !inside {
                let entered = if beside {
                    let at = pos2(
                        row.left() + seats_w + space::S6,
                        row.top() + (side - control::MD) / 2.0,
                    );
                    let at = Rect::from_min_size(at, vec2(button_w, control::MD));
                    ui.put(at, button()).clicked()
                } else {
                    ui.add_space(space::S3);
                    ui.add(button()).clicked()
                };
                if entered {
                    session::join(ui.ctx(), app, server, room.id);
                }
            }
        }
        ui.add_space(space::S4);
        link(ui, app, detail, inside);
    }
}

/// The invite link and "Link kopieren"; `main` once it is the next step.
fn link(ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail, main: bool) {
    let server = detail.server.id;
    // The invite dialog may be asking for one itself.
    if overlays::is_open(ui.ctx()) {
        return;
    }
    let mut invite = state::with(ui.ctx(), |s| s.first_links.remove(&server))
        .unwrap_or_else(|| InviteState::new(server, &detail.server.name));
    dialogs::serve_invite(app, &mut invite);
    let link = invite
        .invite
        .as_ref()
        .map(|(i, _)| app.client.http().invite_link(&i.code));
    let label = servers::invite_copy();
    let copy_w = Button::new(label)
        .small()
        .icon(Icon::Copy)
        .natural_width(ui);
    let width = ui.available_width().min(LINK + space::S2 + copy_w);
    let (row, _) = ui.allocate_exact_size(vec2(width, control::MD), Sense::hover());
    let field = Rect::from_min_max(
        row.min,
        pos2(row.right() - copy_w - space::S2, row.bottom()),
    );
    let beside = Rect::from_min_max(
        pos2(field.right() + space::S2, row.top() + space::S1 / 2.0),
        row.max,
    );
    let mut end = ui.new_child(UiBuilder::new().max_rect(beside));
    match (&link, invite.error.clone()) {
        (Some(link), _) => {
            dialogs::link_box(ui, field, link);
            let variant = if main {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            };
            invite.handed_out |= copy_button(&mut end, label, link, variant);
        }
        (None, None) => dialogs::link_box(ui, field, servers::invite_making()),
        (None, Some(error)) => {
            dialogs::link_box(ui, field, &servers::invite_create_failed(&error));
            if end
                .add(Button::new(common_texts::try_again()).small())
                .clicked()
            {
                invite.error = None;
            }
        }
    }
    state::with(ui.ctx(), |s| s.first_links.insert(server, invite));
}

/// How wide [`seats`] are.
pub fn seats_width(side: f32) -> f32 {
    SEATS as f32 * side + (SEATS - 1) as f32 * space::S4
}

/// How high [`seats`] are, with the name under the own one.
pub fn seats_height(ui: &Ui, side: f32) -> f32 {
    let line = Block::single(ui, "N", text::META, egui::Color32::WHITE);
    side + space::S1 + line.height()
}

/// The user's own seat and free ones beside it, from `at`. `room` is the
/// server whose room this is, whose own seat may still be on its way here
/// from the page it was named on; without one the user sits in no room yet.
pub fn seats(ui: &Ui, app: &AppCtx, at: egui::Pos2, side: f32, room: Option<Uuid>) -> Rect {
    let c = Theme::of(ui.ctx()).c;
    let step = side + space::S4;
    let place = |i: usize| {
        let min = pos2(at.x + i as f32 * step, at.y);
        Rect::from_min_size(min, vec2(side, side))
    };
    for i in 0..SEATS {
        if i > 0 || room.is_none() {
            let seat = place(i);
            look::dashed_circle(
                ui.painter(),
                seat.center(),
                side / 2.0,
                1.5,
                c.border_strong,
            );
        }
    }
    if let Some(server) = room {
        sit(ui, app, place(0), Some(server));
    }
    place(0)
}

/// The user on the seat `rect`, with their name under it.
pub fn sit(ui: &Ui, app: &AppCtx, rect: Rect, arriving: Option<Uuid>) {
    let c = Theme::of(ui.ctx()).c;
    let Some((id, name, avatar)) = app
        .client
        .with_state(|s| s.me().map(|m| (m.id, m.name.clone(), m.avatar_url.clone())))
    else {
        return;
    };
    let on_the_way =
        arriving.and_then(|server| travel::on_the_way(ui.ctx(), own_seat(server), rect));
    let shown = on_the_way.unwrap_or(rect);
    let url = avatar.as_deref();
    let font = rect.width() * 0.36;
    common::avatar(ui, app.images, shown, Some(id), &name, url, font, 1.0, c.bg);
    let width = rect.width() + space::S4;
    let line = common::line(ui, &name, text::META, c.muted, width);
    let x = shown.center().x - line.width() / 2.0;
    line.paint(ui.painter(), pos2(x, shown.bottom() + space::S1));
}

/// The own seat between the page that names a server and its overview.
pub fn own_seat(server: Uuid) -> Id {
    Id::unique(("own-seat", server))
}

fn set_hidden(ctx: &egui::Context, client: &Client, server: Uuid, hidden: bool) {
    let me = client.with_state(|s| s.me().map(|m| m.id));
    state::remember(ctx, me, |m| {
        m.first_steps.insert(server, Kept { hidden });
    });
}

/// "Rückgängig" after they were hidden.
pub fn show_again(ctx: &egui::Context, client: &Client, server: Uuid) {
    set_hidden(ctx, client, server, false);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::app::testkit::{HOME, workspace};

    #[test]
    fn they_are_for_the_owner_alone_on_a_server_younger_than_30_days() {
        let body = workspace("GET", &format!("/servers/{HOME}")).unwrap().body;
        let mut detail: ServerDetail = serde_json::from_value(body).unwrap();
        detail.members.truncate(1);
        let created = detail.server.created_at;
        let last = created + TimeDelta::days(30) - TimeDelta::seconds(1);
        assert!(offered(&detail, last));
        assert!(!offered(&detail, created + TimeDelta::days(30)));
        let mut joined = detail.clone();
        joined.members.push(detail.members[0].clone());
        assert!(!offered(&joined, created));
        detail.server.role = serde_json::from_value(json!("member")).unwrap();
        assert!(!offered(&detail, created));
    }
}
