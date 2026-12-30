//! "Mitglieder anrufen" (voice/RingDialog.tsx, GEL-202): whoever may still join
//! the call, to ring them into it. And "Beitreten" on a ring, from its card
//! (shell/overlays/message_toasts.rs) or its system notification.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Id, Ui};
use gelabber_client::store::conversation_call;
use gelabber_client::{ApiError, OpState, RingCandidate, State, call_answer_op};
use gelabber_i18n::{common, voice as texts};
use parking_lot::Mutex;
use uuid::Uuid;

use super::place::Guest;
use super::session::{self, Join, Way};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::route::Route;
use crate::screens::shell::overlays::picker::{self, PickerState, Row, RowIcon};
use crate::task::{Pending, poll};
use crate::widgets::{Button, Modal};

/// The open dialog.
struct Dialog {
    server: Uuid,
    channel: Uuid,
    picker: PickerState,
    /// Who was in the channel when the list was asked for: whoever comes or
    /// goes changes it.
    inside: Vec<Uuid>,
    loading: Option<Pending<Result<Vec<RingCandidate>, ApiError>>>,
    members: Option<Vec<RingCandidate>>,
    failed: bool,
    /// The first "Angefragt" is over then.
    again: Option<Instant>,
    ringing: Option<Pending<Result<(), ApiError>>>,
}

type Slot = Arc<Mutex<Dialog>>;

fn dialog_id() -> Id {
    Id::unique("gelabber-ring-dialog")
}

fn answer_id() -> Id {
    Id::unique("gelabber-ring-answer")
}

fn accepted_id() -> Id {
    Id::unique("gelabber-call-accepted")
}

fn slot(ctx: &egui::Context) -> Option<Slot> {
    ctx.data(|d| d.get_temp::<Option<Slot>>(dialog_id()))
        .flatten()
}

fn inside(state: &State, server: Uuid, channel: Uuid) -> Vec<Uuid> {
    state
        .voice_occupants(server, channel)
        .into_iter()
        .map(|(user, _)| user)
        .collect()
}

impl Dialog {
    fn read(&mut self, app: &AppCtx) {
        self.inside = app
            .client
            .with_state(|s| inside(s, self.server, self.channel));
        self.again = None;
        let (http, channel) = (app.client.http().clone(), self.channel);
        self.loading = Some(Pending::spawn(app.client, async move {
            http.ring_candidates(channel).await
        }));
    }

    /// Takes in what was answered since the last frame, and asks again for
    /// what is no longer so.
    fn follow(&mut self, ctx: &egui::Context, app: &mut AppCtx) {
        if let Some(rung) = poll(&mut self.ringing) {
            if let Err(error) = rung {
                app.toasts.api_error(&error);
            }
            // Who was rung, and who turned out not to be there any more.
            self.read(app);
        }
        let now = Instant::now();
        match poll(&mut self.loading) {
            Some(Ok(members)) => {
                self.again = members
                    .iter()
                    .filter_map(|m| m.retry_after)
                    .min()
                    .map(|seconds| now + Duration::from_secs(seconds));
                self.members = Some(members);
                self.failed = false;
            }
            Some(Err(_)) => self.failed = true,
            None => {}
        }
        let moved = app
            .client
            .with_state(|s| inside(s, self.server, self.channel) != self.inside);
        if moved || self.again.is_some_and(|at| at <= now) {
            self.read(app);
        }
        if let Some(at) = self.again {
            ctx.request_repaint_after(at - now);
        }
    }

    /// Whoever can be rung and matches the search, by name.
    fn rows(&self, app: &AppCtx) -> Vec<(Uuid, Row)> {
        let wanted = self.picker.query.trim().to_lowercase();
        let matches = |name: &str| name.to_lowercase().contains(&wanted);
        let mut rows = app.client.with_state(|s| {
            let Some(detail) = s.detail(self.server) else {
                return Vec::new();
            };
            let seated = inside(s, self.server, self.channel);
            self.members
                .iter()
                .flatten()
                .filter(|candidate| !seated.contains(&candidate.user_id))
                .filter_map(|candidate| {
                    let member = detail
                        .members
                        .iter()
                        .find(|m| m.user_id == candidate.user_id)?;
                    let found = matches(&member.name) || matches(&member.username);
                    let asked = candidate.retry_after.is_some();
                    found.then(|| {
                        let row = Row {
                            label: member.name.clone(),
                            detail: None,
                            trailing: asked.then(|| texts::ring_asked().to_owned()),
                            icon: RowIcon::Avatar {
                                id: Some(member.user_id),
                                name: member.name.clone(),
                                url: member.server_avatar().map(str::to_owned),
                                presence: None,
                            },
                            badge: gelabber_client::Badge::default(),
                            checked: None,
                            disabled: asked,
                        };
                        (candidate.user_id, row)
                    })
                })
                .collect()
        });
        rows.sort_by_cached_key(|(user, row)| {
            (gelabber_client::store::collation_key(&row.label), *user)
        });
        rows
    }
}

impl Dialog {
    fn new(app: &AppCtx, server: Uuid, channel: Uuid) -> Self {
        let mut dialog = Self {
            server,
            channel,
            picker: PickerState::default(),
            inside: Vec::new(),
            loading: None,
            members: None,
            failed: false,
            again: None,
            ringing: None,
        };
        dialog.read(app);
        dialog
    }

    fn ring(&mut self, app: &AppCtx, user: Uuid) {
        let (http, channel) = (app.client.http().clone(), self.channel);
        self.ringing = Some(Pending::spawn(app.client, async move {
            http.ring_member(channel, user).await
        }));
    }
}

/// Whoever is online and could be fetched, for the stage: by name, and
/// their rings.
#[derive(Clone)]
pub(super) struct Candidates(Slot);

impl Candidates {
    /// Of the call in `channel`, read once per stay and followed from there.
    pub(super) fn of(
        ctx: &egui::Context,
        app: &mut AppCtx,
        server: Uuid,
        channel: Uuid,
    ) -> (Self, Vec<Guest>) {
        let id = Id::unique("gelabber-stage-candidates");
        let frame = ctx.cumulative_frame_nr();
        let kept = ctx
            .data(|d| d.get_temp::<(Slot, u64)>(id))
            .filter(|(slot, last)| last + 1 >= frame && slot.lock().channel == channel)
            .map(|(slot, _)| slot);
        let slot = kept.unwrap_or_else(|| Arc::new(Mutex::new(Dialog::new(app, server, channel))));
        ctx.data_mut(|d| d.insert_temp(id, (slot.clone(), frame)));
        let mut dialog = slot.lock();
        dialog.follow(ctx, app);
        let online = |user| {
            let status = app.client.with_state(|s| s.presence_of(server, user));
            status != gelabber_client::PresenceStatus::Offline
        };
        let people = dialog
            .rows(app)
            .into_iter()
            .filter(|(id, _)| online(*id))
            .map(|(id, row)| Guest {
                id,
                asked: row.disabled,
                avatar: match row.icon {
                    RowIcon::Avatar { url, .. } => url,
                    _ => None,
                },
                name: row.label,
            })
            .collect();
        drop(dialog);
        (Self(slot), people)
    }

    pub(super) fn ring(&self, app: &AppCtx, user: Uuid) {
        self.0.lock().ring(app, user);
    }
}

/// Opens "Mitglieder anrufen" for the call in `channel`.
pub fn open(ctx: &egui::Context, app: &AppCtx, server: Uuid, channel: Uuid) {
    let slot: Slot = Arc::new(Mutex::new(Dialog::new(app, server, channel)));
    ctx.data_mut(|d| d.insert_temp(dialog_id(), Some(slot)));
}

pub fn is_open(ctx: &egui::Context) -> bool {
    slot(ctx).is_some()
}

fn close(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(dialog_id(), None::<Slot>));
}

/// "Beitreten" on a ring: its notices go on every device, and the call is
/// joined with the questions every join asks first. "Annehmen" on a
/// conversation's call (GEL-322) asks them before it answers.
pub fn join(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, channel: Uuid) {
    if conversation_call(server, channel) {
        let way = Way::Answer;
        session::ask(
            ctx,
            app,
            Join {
                way,
                ..Join::new(server, channel)
            },
        );
        app.nav.navigate_route(&Route::Dm(channel));
        return;
    }
    app.client.answer_ring(channel);
    session::join_and_open(ctx, app, server, channel);
}

/// "Ablehnen" on a conversation's call, "Später" on another ring.
pub fn decline(app: &AppCtx, server: Uuid, channel: Uuid) {
    if conversation_call(server, channel) {
        app.client.answer_call(channel, false);
    } else {
        app.client.answer_ring(channel);
    }
}

/// Answers the call that `join` is for; [`follow_accepted`] joins it.
pub(super) fn accept(ctx: &egui::Context, app: &AppCtx, join: Join, move_here: bool) {
    app.client.answer_call(join.channel, true);
    ctx.data_mut(|d| d.insert_temp(accepted_id(), Some((join, move_here))));
}

/// Joins the accepted call once the server says that it still rang here;
/// answered elsewhere or over by then, it says so and joins nothing.
fn follow_accepted(ctx: &egui::Context, app: &mut AppCtx) {
    let accepted = ctx.data(|d| d.get_temp::<Option<(Join, bool)>>(accepted_id()));
    let Some((join, move_here)) = accepted.flatten() else {
        return;
    };
    let op = call_answer_op(join.channel);
    let answered = app.client.with_state(|s| s.op(&op).cloned());
    if answered == Some(OpState::Pending) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(accepted_id(), None::<(Join, bool)>));
    match answered {
        Some(OpState::Done) => {
            let way = Way::Join;
            session::start(ctx, app, Join { way, ..join }, move_here);
        }
        Some(OpState::Failed(error)) if error.code() == "not_found" => {
            app.toasts.error(gelabber_i18n::auth::error_call_over());
        }
        Some(OpState::Failed(error)) => app.toasts.api_error(&error),
        // Signed out meanwhile.
        _ => {}
    }
}

/// [`join`] on the next frame, for a click on the system notification.
pub fn join_soon(ctx: &egui::Context, server: Uuid, channel: Uuid) {
    ctx.data_mut(|d| d.insert_temp(answer_id(), (server, channel)));
}

/// The open dialog, while the call it is for lasts.
pub(super) fn show(ctx: &egui::Context, app: &mut AppCtx) {
    if let Some((server, channel)) = ctx.data_mut(|d| d.remove_temp::<(Uuid, Uuid)>(answer_id())) {
        join(ctx, app, server, channel);
    }
    follow_accepted(ctx, app);
    let Some(slot) = slot(ctx) else { return };
    let mut dialog = slot.lock();
    let (server, channel) = (dialog.server, dialog.channel);
    if app.call.with_state(session::joined) != Some((server, channel)) {
        close(ctx);
        return;
    }
    dialog.follow(ctx, app);
    let rows = dialog.rows(app);
    let (users, rows): (Vec<Uuid>, Vec<Row>) = rows.into_iter().unzip();
    let query = dialog.picker.query.trim();
    let empty = if dialog.members.is_none() {
        common::loading().to_owned()
    } else if query.is_empty() {
        texts::ring_none().to_owned()
    } else {
        texts::ring_empty(query)
    };
    let (name, may_invite) = app.client.with_state(|s| {
        s.server(server)
            .map(|v| (v.name.clone(), v.may_invite()))
            .unwrap_or_default()
    });
    let unread = dialog.failed && dialog.members.is_none();
    let busy = dialog.ringing.is_some();
    let (mut picked, mut retry, mut invite) = (None, false, false);
    let mut footer = |ui: &mut Ui| {
        let button = Button::new(texts::ring_invite()).ghost().icon(Icon::Link);
        invite = ui.add(button).clicked();
    };
    let output = Modal::new("ring", texts::ring_open()).show(
        ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if unread {
                let pending = dialog.loading.is_some();
                retry = crate::widgets::load_error(ui, texts::ring_failed(), pending);
                return;
            }
            picked = picker::show(
                ui,
                app.images,
                "ring-query",
                &mut dialog.picker,
                texts::ring_search(),
                texts::ring_search_placeholder(),
                &rows,
                &empty,
                busy,
            );
        },
        may_invite.then_some(&mut footer as &mut dyn FnMut(&mut Ui)),
    );
    if let Some(i) = picked {
        dialog.ring(app, users[i]);
    }
    if retry {
        dialog.read(app);
    }
    if invite || output.close_requested {
        close(ctx);
    }
    if invite {
        crate::screens::shell::dialogs::open_invite(ctx, server, &name);
    }
}
