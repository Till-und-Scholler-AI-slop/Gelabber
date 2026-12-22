use std::collections::HashSet;

use egui::Ui;
use gelabber_client::rank;
use gelabber_client::{ApiError, OpState, Permission, RolePatch, ServerDetail};
use gelabber_i18n::{common, roles as role_texts, server_settings as texts, servers};
use uuid::Uuid;

use super::super::PERMISSIONS;
use super::super::hierarchy::{
    SightLoss, own_manage_off, sight_loss, switch_lock, target_flags, voice_losses,
};
use super::{
    Ahead, Choice, Flip, Look, Roles, SETTLE_SECS, SWITCH_QUESTION, Toggle, Undo, Write,
    toggle_permission,
};
use crate::app::AppCtx;
use crate::rules::Failure;
use crate::screens::settings::controls::{self, Confirm};

/// A permission's label, as its switch shows it.
fn permission_label(flag: Permission) -> &'static str {
    PERMISSIONS
        .into_iter()
        .find(|(p, _, _)| *p == flag)
        .map_or("", |(_, label, _)| label())
}

/// A switch flipped, or "Rückgängig" flipping one back: switching
/// `administrator` on (GEL-319), switching off `view_channels` where
/// members would then see no channel (GEL-103), a voice right that people
/// in voice would lose, or `manage_server` on a role the actor holds, asks
/// first; anything else writes at once.
pub(super) fn request(
    ctx: &egui::Context,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, shown): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    flip: Flip,
    offer_undo: bool,
) {
    let question = if flip.on {
        match flip.target {
            Choice::Role(id) if flip.flag == Permission::Administrator => Some(Confirm::danger(
                SWITCH_QUESTION,
                texts::roles_administrator_title(shown.role(id).map_or("", |x| x.name.as_str())),
                Some(texts::roles_administrator_message()),
                texts::roles_administrator_confirm(),
            )),
            _ => None,
        }
    } else if let Some(loss) = sight_loss(shown, flip.target, flip.flag) {
        let message = match loss {
            SightLoss::Base => texts::roles_view_off_base_message().to_owned(),
            SightLoss::Members(n) => texts::roles_view_off_message(n as u64),
        };
        Some(Confirm::danger(
            SWITCH_QUESTION,
            texts::roles_view_off_title(),
            Some(&message),
            texts::roles_view_off_confirm(),
        ))
    } else {
        match voice_losses(shown, in_voice, flip.target, flip.flag) {
            0 if own_manage_off(actor, shown, flip.target, flip.flag) => Some(Confirm::danger(
                SWITCH_QUESTION,
                texts::roles_own_manage_title(),
                Some(texts::roles_own_manage_message()),
                texts::roles_own_manage_confirm(),
            )),
            0 => None,
            n => {
                let role = match flip.target {
                    Choice::Role(id) => shown.role(id).map_or("", |x| x.name.as_str()),
                    _ => role_texts::base(),
                };
                Some(Confirm::danger(
                    SWITCH_QUESTION,
                    texts::roles_voice_off_title(permission_label(flip.flag), role),
                    Some(&texts::roles_voice_off_message(n as u64)),
                    texts::roles_voice_off_confirm(),
                ))
            }
        }
    };
    match question {
        Some(question) => {
            r.asked = Some((flip, offer_undo));
            controls::ask(ctx, question);
        }
        None => write_flip(app, r, shown, flip, offer_undo),
    }
}

/// Sends `flip` with the target's other flags as `shown` has them; nothing
/// when the switch is that way already.
fn write_flip(app: &mut AppCtx, r: &mut Roles, shown: &ServerDetail, flip: Flip, offer_undo: bool) {
    let Some(current) = target_flags(flip.target, shown) else {
        return;
    };
    if current.contains(&flip.flag) == flip.on {
        return;
    }
    let next = toggle_permission(current, flip.flag);
    r.reset_line();
    let server = shown.server.id;
    let seq = r.next();
    let write = match flip.target {
        Choice::Owner => return,
        Choice::Base => {
            r.base = Some(Ahead::new(next.clone()));
            Write::Base(seq)
        }
        Choice::Role(id) => {
            r.permissions.insert(id, Ahead::new(next.clone()));
            Write::Permissions(id, seq)
        }
    };
    if offer_undo {
        let back = Flip {
            on: !flip.on,
            ..flip
        };
        r.undo = Some((write.clone(), Undo::Flip(back)));
    }
    r.track(app, server, write);
    match flip.target {
        Choice::Role(id) => app.client.update_role(
            server,
            id,
            RolePatch {
                permissions: Some(next),
                ..RolePatch::default()
            },
            seq,
        ),
        _ => app.client.update_member_permissions(server, next, seq),
    }
}

/// Sends `role`'s new look; `before`, when given, is what "Rückgängig"
/// puts back.
pub(super) fn write_look(
    app: &mut AppCtx,
    r: &mut Roles,
    server: Uuid,
    role: Uuid,
    look: Look,
    before: Option<Look>,
) {
    r.reset_line();
    let patch = look.patch(super::name_styles(app));
    r.looks.insert(role, Ahead::new(look));
    let seq = r.next();
    let write = Write::Look(role, seq);
    if let Some(before) = before {
        r.undo = Some((write.clone(), Undo::Look(role, before)));
    }
    r.track(app, server, write);
    app.client.update_role(server, role, patch, seq);
}

/// Sends `role`'s switch `toggle` set to `on`; `before`, when given, is
/// what "Rückgängig" puts back.
pub(super) fn write_toggle(
    app: &mut AppCtx,
    r: &mut Roles,
    server: Uuid,
    (role, toggle): (Uuid, Toggle),
    on: bool,
    before: Option<bool>,
) {
    r.reset_line();
    r.toggles.insert((role, toggle), Ahead::new(on));
    let seq = r.next();
    let write = Write::Toggle(role, toggle, seq);
    if let Some(before) = before {
        r.undo = Some((write.clone(), Undo::Toggle(role, toggle, before)));
    }
    r.track(app, server, write);
    app.client.update_role(server, role, toggle.patch(on), seq);
}

/// "Rückgängig": the inverse of the write that offered it, against the
/// state now. A switch goes through [`request`], so its questions apply,
/// and its lock: the line then says why instead. The undo offers none.
pub(super) fn undo(
    ui: &Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, shown): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    undo: Undo,
) {
    r.reset_line();
    match undo {
        Undo::Flip(flip) => match switch_lock(actor, flip.target, flip.flag, shown) {
            Some(lock) => r.status.error(ui, lock.note()),
            None => request(ui.ctx(), app, r, (actor, shown), in_voice, flip, false),
        },
        Undo::Look(role, look) => write_look(app, r, shown.server.id, role, look, None),
        Undo::Toggle(role, toggle, on) => {
            write_toggle(app, r, shown.server.id, (role, toggle), on, None);
        }
    }
}

// ------------------------------------------------------------- answers

/// The answers to the editor's questions: a role's delete and a switch
/// going off. Once per frame of the page, before [`poll`]; the profile's
/// picker asks neither.
pub(crate) fn confirm_answers(ui: &Ui, app: &mut AppCtx, r: &mut Roles, detail: &ServerDetail) {
    let server = detail.server.id;
    for role in &detail.roles {
        if let Some(true) = controls::answer(ui.ctx(), &format!("delete-role:{}", role.id)) {
            r.deleted.insert(role.id);
            r.track(app, server, Write::Delete(role.id));
            app.client.delete_role(server, role.id);
        }
    }
    if let Some(yes) = controls::answer(ui.ctx(), SWITCH_QUESTION)
        && let Some((flip, offer_undo)) = r.asked.take()
        && yes
    {
        let shown = r.shown(detail);
        write_flip(app, r, &shown, flip, offer_undo);
    }
}

/// Finished writes and values the server caught up with. Once per frame,
/// before the page or the profile draws.
pub(crate) fn poll(ui: &Ui, app: &mut AppCtx, r: &mut Roles, detail: &ServerDetail) {
    let server = detail.server.id;
    let now = ui.input(|i| i.time);
    let mut keys: Vec<String> = r.writes.iter().map(|w| w.key(server)).collect();
    keys.dedup();
    for key in keys {
        let outcome: Result<(), ApiError> = match app.client.with_state(|s| s.op(&key).cloned()) {
            Some(OpState::Done) => Ok(()),
            Some(OpState::Failed(e)) => Err(e),
            // Not started yet, or on its way.
            _ => continue,
        };
        app.client.clear_op(key.clone());
        let (settled, rest): (Vec<Write>, Vec<Write>) =
            r.writes.drain(..).partition(|w| w.key(server) == key);
        r.writes = rest;
        for write in settled {
            settle(ui, app, r, server, write, &outcome, now);
        }
    }
    // The server agrees, or had its time: show what it says.
    let role = |id: &Uuid| detail.roles.iter().find(|r| r.id == *id);
    let stale = |settled: Option<f64>| settled.is_some_and(|t| now - t > SETTLE_SECS);
    r.permissions
        .retain(|id, a| role(id).is_some_and(|x| x.permissions != a.value) && !stale(a.settled));
    r.looks
        .retain(|id, a| role(id).is_some_and(|x| Look::of(x) != a.value) && !stale(a.settled));
    r.toggles.retain(|(id, toggle), a| {
        role(id).is_some_and(|x| toggle.of(x) != a.value) && !stale(a.settled)
    });
    if r.base
        .as_ref()
        .is_some_and(|a| a.value == detail.server.member_permissions || stale(a.settled))
    {
        r.base = None;
    }
    r.members.retain(|user, a| {
        detail
            .members
            .iter()
            .find(|m| m.user_id == *user)
            .is_some_and(|m| m.role_ids != a.value)
            && !stale(a.settled)
    });
    r.changes
        .retain(|_, a| !a.value.shown_in(detail) && !stale(a.settled));
    r.deleted.retain(|id| role(id).is_some());
    if r.order.as_ref().is_some_and(|a| {
        let server: Vec<Uuid> = rank::role_order(detail)
            .into_iter()
            .filter(|id| !r.deleted.contains(id))
            .collect();
        server == a.value || stale(a.settled)
    }) {
        r.order = None;
    }
    let waiting = r
        .permissions
        .values()
        .map(|a| a.settled)
        .chain(r.looks.values().map(|a| a.settled))
        .chain(r.toggles.values().map(|a| a.settled))
        .chain(r.members.values().map(|a| a.settled))
        .chain(r.changes.values().map(|a| a.settled))
        .chain(r.base.iter().map(|a| a.settled))
        .chain(r.order.iter().map(|a| a.settled))
        .any(|s| s.is_some());
    if waiting {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
}

fn settle(
    ui: &Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    server: Uuid,
    write: Write,
    outcome: &Result<(), ApiError>,
    now: f64,
) {
    // A later write of the same value still on its way carries this one's
    // change too: the value stays ahead until the last one answers.
    let last = !r.writes.iter().any(|w| w.same_value(&write));
    // Answers can come in out of order (GEL-408). Each write sends the whole
    // value, so a newer write carries the changes of the older ones:
    // - a refusal that only older writes are still waiting on is kept, and
    //   their success afterwards does not say "Gespeichert" or keep it; a
    //   newer write's success carries the refused change again;
    // - the refusal of a write older than one the server took is moot: it
    //   settles as that success did;
    // - a write that timed out (or whose outcome is otherwise unknown) may
    //   still be applied after a newer one (GEL-452): it is never moot, and once the last write of its value
    //   answers, the panel shows what the server holds instead of saying
    //   "Gespeichert".
    let same = |w: &&Write| w.same_value(&write);
    let newer = |w: &&Write| w.seq() > write.seq();
    let pending_newer = r.writes.iter().filter(same).any(|w| newer(&w));
    let timed_out = outcome.as_ref().is_err_and(ApiError::outcome_unknown);
    let moot = outcome.is_err() && !timed_out && r.accepted.iter().filter(same).any(|w| newer(&w));
    if timed_out && !last {
        r.timed_out.push(write.clone());
    }
    let unsure =
        write.seq().is_some() && (timed_out || r.timed_out.iter().any(|w| w.same_value(&write)));
    if outcome.is_ok() {
        r.refused
            .retain(|w| !(w.same_value(&write) && w.seq() < write.seq()));
        if !last && !r.accepted.iter().filter(same).any(|w| newer(&w)) {
            r.accepted.retain(|w| !w.same_value(&write));
            r.accepted.push(write.clone());
        }
    } else if !moot && !last && !pending_newer {
        r.refused.push(write.clone());
    }
    // Refusals older than an accepted write went above: what is left of
    // this value is newer than this write.
    let refused = r.refused.iter().any(|w| w.same_value(&write));
    let refused_newer = r.refused.iter().filter(same).any(|w| newer(&w));
    if last {
        r.refused.retain(|w| !w.same_value(&write));
        r.accepted.retain(|w| !w.same_value(&write));
        r.timed_out.retain(|w| !w.same_value(&write));
    }
    if last && unsure {
        // Neither the panel's value nor the answer says what the server
        // holds: its detail, read again.
        match &write {
            Write::Permissions(id, _) => {
                r.permissions.remove(id);
            }
            Write::Look(id, _) => {
                r.looks.remove(id);
            }
            Write::Toggle(id, toggle, _) => {
                r.toggles.remove(&(*id, *toggle));
            }
            Write::Member(user, _) => {
                r.members.remove(user);
            }
            Write::Holders(_, seq) => {
                r.changes.remove(seq);
            }
            Write::Base(_) => r.base = None,
            Write::Order(_) => r.order = None,
            Write::Rename(..) | Write::Describe(..) | Write::Create(_) | Write::Delete(_) => {}
        }
        app.client.refresh_server(server);
    }
    let ok = Ok(());
    let outcome = if moot { &ok } else { outcome };
    let saved = last && !refused && !unsure;
    // The refusals the status line says.
    let said = matches!(
        write,
        Write::Permissions(..)
            | Write::Look(..)
            | Write::Toggle(..)
            | Write::Rename(..)
            | Write::Describe(..)
            | Write::Base(_)
    );
    if outcome.is_err() && said {
        r.unresolved = Some(write.clone());
    }
    // A success speaks for its own value: over another value's refusal the
    // status line keeps the refusal.
    let say_saved = r.unresolved.as_ref().is_none_or(|w| w.same_value(&write));
    if outcome.is_ok() && saved && say_saved {
        r.unresolved = None;
    }
    let written = write.clone();
    match (write, outcome) {
        (Write::Create(name), Ok(())) => {
            // The command put the new role into the detail before it ended.
            let id = app.client.with_state(|s| {
                s.detail(server)
                    .and_then(|d| d.roles.iter().find(|x| x.name == name).map(|x| x.id))
            });
            if let Some(id) = id {
                r.chosen = Some(Choice::Role(id));
                r.focus_name = Some(id);
            }
        }
        (Write::Create(_), Err(e)) => {
            app.toasts
                .failure(servers::error_role_not_created(), None, e)
        }
        (Write::Permissions(id, _), Ok(())) if last && refused => {
            r.permissions.remove(&id);
        }
        (Write::Look(id, _), Ok(())) if last && refused => {
            r.looks.remove(&id);
        }
        (Write::Toggle(id, toggle, _), Ok(())) if last && refused => {
            r.toggles.remove(&(id, toggle));
        }
        (Write::Permissions(id, _), Ok(())) => {
            if saved {
                if say_saved {
                    r.say_saved(ui, &written);
                }
                if let Some(a) = r.permissions.get_mut(&id) {
                    a.settled = Some(now);
                }
            }
        }
        (Write::Look(id, _), Ok(())) => {
            if saved {
                if say_saved {
                    r.say_saved(ui, &written);
                }
                if let Some(a) = r.looks.get_mut(&id) {
                    a.settled = Some(now);
                }
            }
        }
        (Write::Toggle(id, toggle, _), Ok(())) => {
            if saved {
                if say_saved {
                    r.say_saved(ui, &written);
                }
                if let Some(a) = r.toggles.get_mut(&(id, toggle)) {
                    a.settled = Some(now);
                }
            }
        }
        (Write::Rename(..) | Write::Describe(..), Ok(())) => {
            if saved && say_saved {
                r.status.success(ui, common::saved());
            }
        }
        (Write::Permissions(id, _), Err(e)) => {
            if last {
                r.permissions.remove(&id);
            }
            r.status.error(ui, common::not_saved());
            app.toasts.failure(servers::error_role_not_saved(), None, e);
        }
        (Write::Look(id, _), Err(e)) => {
            if last {
                r.looks.remove(&id);
            }
            r.status.error(ui, common::not_saved());
            app.toasts.failure(servers::error_role_not_saved(), None, e);
        }
        (Write::Toggle(id, toggle, _), Err(e)) => {
            if last {
                r.toggles.remove(&(id, toggle));
            }
            r.status.error(ui, common::not_saved());
            app.toasts.failure(servers::error_role_not_saved(), None, e);
        }
        (field @ (Write::Rename(..) | Write::Describe(..)), Err(e)) => {
            // The field holds a newer text, on its way or refused with its
            // own error: this error is not its.
            if !pending_newer && !refused_newer {
                let (errors, name) = match field {
                    Write::Rename(..) => (&mut r.name_errors, "name"),
                    _ => (&mut r.description_errors, "description"),
                };
                errors.from_failure(&Failure::from_api(e), &[name]);
                errors.focus = None;
            }
            r.status.error(ui, common::not_saved());
            app.toasts.failure(servers::error_role_not_saved(), None, e);
        }
        (Write::Delete(_), Ok(())) => {}
        (Write::Delete(id), Err(e)) => {
            r.deleted.remove(&id);
            app.toasts
                .failure(servers::error_role_not_deleted(), None, e);
        }
        (Write::Member(user, _), Ok(())) if last && refused => {
            r.members.remove(&user);
        }
        (Write::Member(user, _), Ok(())) => {
            if saved && let Some(a) = r.members.get_mut(&user) {
                a.settled = Some(now);
            }
        }
        (Write::Member(user, _), Err(e)) => {
            if last {
                r.members.remove(&user);
            }
            app.toasts
                .failure(servers::error_member_roles_not_saved(), None, e);
        }
        (Write::Holders(_, seq), Ok(())) => {
            if saved && let Some(a) = r.changes.get_mut(&seq) {
                a.settled = Some(now);
            }
        }
        (Write::Holders(_, seq), Err(e)) => {
            r.changes.remove(&seq);
            app.toasts
                .failure(servers::error_member_roles_not_saved(), None, e);
        }
        (Write::Base(_), Ok(())) if last && refused => r.base = None,
        (Write::Base(_), Ok(())) => {
            if saved {
                if say_saved {
                    r.say_saved(ui, &written);
                }
                if let Some(a) = r.base.as_mut() {
                    a.settled = Some(now);
                }
            }
        }
        (Write::Order(_), Ok(())) if last && refused => r.order = None,
        (Write::Order(_), Ok(())) => {
            if saved && let Some(a) = r.order.as_mut() {
                a.settled = Some(now);
            }
        }
        (Write::Order(_), Err(e)) => {
            if last {
                r.order = None;
            }
            app.toasts.failure(servers::error_role_not_saved(), None, e);
        }
        // The client toasts a refusal, unless a newer write was taken
        // (`member_permissions_answered`).
        (Write::Base(_), Err(_)) => {
            if last {
                r.base = None;
            }
            r.status.error(ui, common::not_saved());
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::Change;
    use super::super::members::shown_holders;
    use super::*;
    use gelabber_client::{Role, RoleColor};

    /// One frame of the settings page: its questions' answers, then the
    /// panel's poll.
    fn page(ui: &Ui, app: &mut AppCtx, r: &mut Roles, detail: &ServerDetail) {
        confirm_answers(ui, app, r, detail);
        poll(ui, app, r, detail);
    }

    /// The panel's bookkeeping without HTTP: the test settles the client's
    /// ops of the writes in the order it chooses, and the panel's poll
    /// takes them, as it does every frame (GEL-408).
    pub(crate) struct Panel {
        ctx: egui::Context,
        client: gelabber_client::Client,
        call: gelabber_call::Call,
        images: crate::images::Images,
        nav: crate::app::Nav,
        session: crate::app::Session,
        toasts: crate::toasts::Toasts,
        r: Roles,
        pub(crate) detail: ServerDetail,
    }

    impl Panel {
        pub(crate) fn new() -> Self {
            Self::on(gelabber_client::Client::new("http://127.0.0.1:9").unwrap())
        }

        /// A panel whose writes go to a stand-in that takes them and logs
        /// each one; for the tests that send through the panel.
        fn serving() -> (Self, crate::app::testkit::FakeApi, Log) {
            let log = Log::default();
            let api = crate::app::testkit::FakeApi::start(true, taking(log.clone()));
            let client = gelabber_client::Client::new(&api.origin).unwrap();
            (Self::on(client), api, log)
        }

        fn on(client: gelabber_client::Client) -> Self {
            use crate::app::testkit::{HOME, workspace};
            let detail = workspace("GET", &format!("/servers/{HOME}")).unwrap().body;
            Self {
                ctx: egui::Context::default(),
                call: gelabber_call::Call::new(client.clone()),
                images: crate::images::Images::new(client.clone()),
                client,
                nav: crate::app::Nav::new("/"),
                session: crate::app::Session::new(),
                toasts: crate::toasts::Toasts::default(),
                r: Roles::default(),
                detail: serde_json::from_value(detail).unwrap(),
            }
        }

        pub(crate) fn role(&self) -> Uuid {
            crate::app::testkit::MODERATION.parse().unwrap()
        }

        /// A permission write of Moderation with `value`, on its way.
        fn permissions(&mut self, value: Vec<Permission>) -> Write {
            let id = self.role();
            self.r.permissions.insert(id, Ahead::new(value));
            let write = Write::Permissions(id, self.r.next());
            self.r.writes.push(write.clone());
            write
        }

        /// A colour write of Moderation, on its way.
        fn color(&mut self, color: RoleColor) -> Write {
            let id = self.role();
            let look = Look {
                color,
                color2: None,
                icon: None,
            };
            self.r.looks.insert(id, Ahead::new(look));
            let write = Write::Look(id, self.r.next());
            self.r.writes.push(write.clone());
            write
        }

        /// A write of Moderation's switch `toggle`, on its way.
        fn toggle(&mut self, toggle: Toggle, value: bool) -> Write {
            let id = self.role();
            self.r.toggles.insert((id, toggle), Ahead::new(value));
            let write = Write::Toggle(id, toggle, self.r.next());
            self.r.writes.push(write.clone());
            write
        }

        /// A rename of Moderation, on its way.
        fn rename(&mut self) -> Write {
            let write = Write::Rename(self.role(), self.r.next());
            self.r.writes.push(write.clone());
            write
        }

        /// An "Alle Mitglieder" write with `value`, on its way.
        fn base(&mut self, value: Vec<Permission>) -> Write {
            self.r.base = Some(Ahead::new(value));
            let write = Write::Base(self.r.next());
            self.r.writes.push(write.clone());
            write
        }

        /// A new role order with `value`, on its way.
        fn order(&mut self, value: Vec<Uuid>) -> Write {
            self.r.order = Some(Ahead::new(value));
            let write = Write::Order(self.r.next());
            self.r.writes.push(write.clone());
            write
        }

        /// Mitglieder: `role` given to `add` and taken from `remove`, on
        /// its way.
        fn holders(&mut self, role: Uuid, add: &[Uuid], remove: &[Uuid]) -> Write {
            let seq = self.r.next();
            let change = Change {
                role,
                add: add.to_vec(),
                remove: remove.to_vec(),
            };
            self.r.changes.insert(seq, Ahead::new(change));
            let write = Write::Holders(role, seq);
            self.r.writes.push(write.clone());
            write
        }

        /// Kai and Mia join Wohnzimmer; Mia holds `mia`.
        pub(crate) fn with_kai_and_mia(mut self, mia: &[Uuid]) -> Self {
            let mut member = self.detail.members[0].clone();
            member.role = Role::Member;
            for (user, name, roles) in [(KAI, "Kai", &[][..]), (MIA, "Mia", mia)] {
                member.user_id = user;
                member.name = name.into();
                member.role_ids = roles.to_vec();
                self.detail.members.push(member.clone());
            }
            self
        }

        /// Whether `user` holds `role` as the panel shows it.
        fn holds(&self, user: Uuid, role: Uuid) -> bool {
            self.r
                .shown(&self.detail)
                .members
                .iter()
                .any(|m| m.user_id == user && m.role_ids.contains(&role))
        }

        /// The custom roles as the list shows them.
        fn listed(&self) -> Vec<Uuid> {
            self.r
                .ordered(&self.detail.roles)
                .iter()
                .map(|x| x.id)
                .collect()
        }

        /// The server answers `write`; the panel takes it in its next pass.
        fn answer(&mut self, write: &Write, ok: bool) {
            self.settle(
                write,
                if ok {
                    Ok(())
                } else {
                    Err(refused("forbidden"))
                },
            );
        }

        fn settle(&mut self, write: &Write, outcome: Result<(), gelabber_client::ApiError>) {
            let server = self.detail.server.id;
            let key = write.key(server);
            match (write, outcome) {
                // As the client's request ends it.
                (Write::Base(seq), outcome) => self
                    .client
                    .member_permissions_answered(server, *seq, outcome),
                (_, Ok(())) => self.client.finish_op(&key),
                (_, Err(e)) => self.client.fail_op(&key, e),
            }
            self.frame(page);
        }

        /// One frame of the page with `run` in it.
        fn frame(&mut self, mut run: impl FnMut(&Ui, &mut AppCtx, &mut Roles, &ServerDetail)) {
            let Self {
                ctx,
                client,
                call,
                images,
                nav,
                session,
                toasts,
                r,
                detail,
            } = self;
            // The clock stands still: what shows ahead of the server, and
            // the status line, wait for answers, not for time.
            let input = egui::RawInput {
                time: Some(0.0),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let mut app = AppCtx {
                    client,
                    call,
                    images,
                    nav,
                    session,
                    account_mail: None,
                    toasts,
                    public_pages: None,
                };
                run(ui, &mut app, r, detail);
            });
            output.textures_delta.clear();
        }

        /// Kai and Mia join Wohnzimmer, holding `kai` and `mia`.
        fn join(&mut self, kai: &[Uuid], mia: &[Uuid]) {
            let mut member = self.detail.members[0].clone();
            member.role = gelabber_client::Role::Member;
            for (user, roles) in [(KAI, kai), (MIA, mia)] {
                member.user_id = user;
                member.role_ids = roles.to_vec();
                self.detail.members.push(member.clone());
            }
        }

        /// The flags of `target` on the server.
        fn flags_mut(&mut self, target: Choice) -> &mut Vec<Permission> {
            match target {
                Choice::Role(id) => {
                    &mut self
                        .detail
                        .roles
                        .iter_mut()
                        .find(|r| r.id == id)
                        .unwrap()
                        .permissions
                }
                _ => &mut self.detail.server.member_permissions,
            }
        }

        /// `actor` sets the switch `flag` of `target` to `on`, with
        /// `in_voice` in the server's voice channels.
        fn flip(
            &mut self,
            actor: Uuid,
            in_voice: &[Uuid],
            target: Choice,
            flag: Permission,
            on: bool,
        ) {
            let in_voice: HashSet<Uuid> = in_voice.iter().copied().collect();
            let flip = Flip { target, flag, on };
            self.frame(|ui, app, r, detail| {
                let shown = r.shown(detail);
                request(ui.ctx(), app, r, (actor, &shown), &in_voice, flip, true);
            });
        }

        /// The open question's title and message.
        fn question(&self) -> Option<(String, Option<String>)> {
            controls::question_for_test(&self.ctx).map(|q| (q.title, q.message))
        }

        /// Answers the open question; the next frame takes the answer.
        fn reply(&mut self, yes: bool) {
            controls::answer_for_test(&self.ctx, SWITCH_QUESTION, yes);
            self.frame(page);
        }

        /// Whether the switch `flag` of `target` shows on.
        fn shows(&self, target: Choice, flag: Permission) -> bool {
            let shown = self.r.shown(&self.detail);
            target_flags(target, &shown).is_some_and(|f| f.contains(&flag))
        }

        /// Frames until every write the panel sent is answered.
        fn settled(&mut self) {
            crate::app::testkit::eventually("the writes answered", || {
                self.frame(page);
                self.r.writes.is_empty()
            });
        }

        fn status(&self) -> Option<&str> {
            self.r.status.line.as_ref().map(|line| line.text.as_str())
        }

        /// Whether the permissions still show the panel's value, not the
        /// server's.
        fn permissions_ahead(&self) -> bool {
            self.r.permissions.contains_key(&self.role())
        }

        fn refusal_toasts(&self) -> usize {
            self.toasts_of(servers::error_role_not_saved())
        }

        /// The panel's toasts and the client's notices that say `failed`.
        fn toasts_of(&self, failed: &str) -> usize {
            let notices = self
                .client
                .take_notices()
                .into_iter()
                .filter(|n| matches!(n, gelabber_client::Notice::Failed { failed: f, .. } if *f == failed))
                .count();
            notices
                + self
                    .toasts
                    .texts()
                    .iter()
                    .filter(|t| t.contains(failed))
                    .count()
        }

        fn name_error(&self) -> Option<&str> {
            self.r.name_errors.field("name")
        }
    }

    /// "Mitglieder hinzufügen" with Kai and Mia shows them holding the
    /// role at once, through the answer, until the detail has them; the
    /// row's chips and the role's count follow (GEL-88).
    #[test]
    fn added_members_show_ahead_until_the_detail_has_them() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut p = Panel::new().with_kai_and_mia(&[]);
        let role = p.role();
        let write = p.holders(role, &[KAI, MIA], &[]);
        assert!(p.holds(KAI, role) && p.holds(MIA, role));
        assert_eq!(shown_holders(&p.r.shown(&p.detail), role).len(), 2);
        p.answer(&write, true);
        assert!(
            p.holds(KAI, role) && p.holds(MIA, role),
            "until the detail has it"
        );
        for m in &mut p.detail.members[1..] {
            m.role_ids.push(role);
        }
        p.frame(page);
        assert!(p.r.changes.is_empty(), "the detail agrees");
        assert!(p.holds(MIA, role));
    }

    /// A refused change goes back to what the server holds and says so;
    /// another change of the same role on its way stays, since each sends
    /// only its own members (GEL-88).
    #[test]
    fn a_refused_change_leaves_the_others_ahead() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for refused_first in [true, false] {
            let mut p = Panel::new().with_kai_and_mia(&[]);
            let role = p.role();
            let kai = p.holders(role, &[KAI], &[]);
            let mia = p.holders(role, &[MIA], &[]);
            if refused_first {
                p.answer(&kai, false);
                p.answer(&mia, true);
            } else {
                p.answer(&mia, true);
                p.answer(&kai, false);
            }
            let case = format!("refused first {refused_first}");
            assert!(!p.holds(KAI, role), "{case}");
            assert!(p.holds(MIA, role), "{case}");
            assert_eq!(
                p.toasts_of(servers::error_member_roles_not_saved()),
                1,
                "{case}"
            );
        }
    }

    /// A removal shows at once; with its outcome unknown the panel shows
    /// what the server holds and reads it again (GEL-88).
    #[test]
    fn a_removal_of_unknown_outcome_leaves_the_server_to_say() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut p = Panel::new();
        let role = p.role();
        p = p.with_kai_and_mia(&[role]);
        let write = p.holders(role, &[], &[MIA]);
        assert!(!p.holds(MIA, role));
        p.settle(&write, Err(gelabber_client::ApiError::timeout("10 s")));
        assert!(p.holds(MIA, role));
        assert!(p.r.changes.is_empty());
        let reload = format!("server:{}", p.detail.server.id);
        crate::app::testkit::eventually("the detail read again", || {
            p.client.with_state(|s| s.op(&reload).is_some())
        });
    }

    /// A refusal from the server with `code`.
    fn refused(code: &str) -> gelabber_client::ApiError {
        gelabber_client::ApiError::Api {
            status: 403,
            code: code.into(),
            message: "refused".into(),
            fields: serde_json::Value::Null,
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        }
    }

    fn with(extra: &[Permission]) -> Vec<Permission> {
        let mut value = vec![
            Permission::ModerateMembers,
            Permission::ManageMessages,
            Permission::MentionEveryone,
        ];
        value.extend_from_slice(extra);
        value
    }

    /// Two permission writes of one role, A then B, which sends A's change
    /// again: whatever the answers and the order they come in, the panel
    /// ends with what the server holds. B taken means both are saved.
    #[test]
    fn two_permission_writes_settle_in_any_order() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for (a_ok, b_ok, b_first) in [
            (true, true, false),
            (true, true, true),
            (false, true, false),
            (false, true, true),
            (true, false, false),
            (true, false, true),
            (false, false, false),
            (false, false, true),
        ] {
            let case = format!("A ok {a_ok}, B ok {b_ok}, B answered first {b_first}");
            let mut p = Panel::new();
            let a = p.permissions(with(&[Permission::ManageServer]));
            let b = p.permissions(with(&[
                Permission::ManageServer,
                Permission::ManageChannels,
            ]));
            if b_first {
                p.answer(&b, b_ok);
                p.answer(&a, a_ok);
            } else {
                p.answer(&a, a_ok);
                p.answer(&b, b_ok);
            }
            let want = if b_ok {
                common::saved()
            } else {
                common::not_saved()
            };
            assert_eq!(p.status(), Some(want), "{case}");
            assert_eq!(p.permissions_ahead(), b_ok, "{case}");
            if b_ok && b_first {
                // A's refusal came after B was taken: nothing to say.
                assert_eq!(p.refusal_toasts(), 0, "{case}");
            }
        }
    }

    /// W1 and W2 on their way, W2 refused, then W3, which carries W2's
    /// change again; W1 answered, then W3: saved.
    #[test]
    fn a_later_write_saves_over_an_older_refusal() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut p = Panel::new();
        let w1 = p.permissions(with(&[Permission::ManageServer]));
        let w2 = p.permissions(with(&[
            Permission::ManageServer,
            Permission::ManageChannels,
        ]));
        p.answer(&w2, false);
        assert_eq!(p.status(), Some(common::not_saved()));
        let w3 = p.permissions(with(&[
            Permission::ManageServer,
            Permission::ManageChannels,
            Permission::SendFiles,
        ]));
        p.answer(&w1, true);
        p.answer(&w3, true);
        assert_eq!(p.status(), Some(common::saved()));
        assert!(p.permissions_ahead());
    }

    /// A colour is sent alone and carries no permission: a refused
    /// permission goes back to the server's value, and the status line
    /// keeps the refusal, whichever answer comes first.
    #[test]
    fn a_colour_answer_does_not_save_a_refused_permission() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for colour_first in [false, true] {
            let mut p = Panel::new();
            let permissions = p.permissions(with(&[Permission::ManageServer]));
            let colour = p.color(RoleColor::Green);
            if colour_first {
                p.answer(&colour, true);
                p.answer(&permissions, false);
            } else {
                p.answer(&permissions, false);
                p.answer(&colour, true);
            }
            assert_eq!(
                p.status(),
                Some(common::not_saved()),
                "colour first {colour_first}"
            );
            assert!(!p.permissions_ahead(), "colour first {colour_first}");
            assert!(
                p.r.looks.contains_key(&p.role()),
                "the colour stays: colour first {colour_first}"
            );
        }
    }

    /// "In der Mitgliederliste getrennt anzeigen" (GEL-321) and "Jeder
    /// darf diese Rolle erwähnen" (GEL-107) show their new state at once,
    /// say "Gespeichert" once the server takes it, and go back to the
    /// server's state when refused.
    #[test]
    fn a_role_switch_shows_at_once_and_goes_back_when_refused() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for toggle in [Toggle::Hoist, Toggle::Mentionable] {
            let mut p = Panel::new();
            let role = p.detail.role(p.role()).unwrap().clone();
            assert!(!toggle.of(&role));
            let taken = p.toggle(toggle, true);
            assert!(p.r.toggle(&role, toggle), "{toggle:?} ahead of the server");
            p.answer(&taken, true);
            assert_eq!(p.status(), Some(common::saved()));

            let mut p = Panel::new();
            let refused = p.toggle(toggle, true);
            p.answer(&refused, false);
            assert_eq!(p.status(), Some(common::not_saved()));
            assert!(
                !p.r.toggle(&role, toggle),
                "{toggle:?} back to the server's state"
            );
            assert_eq!(p.refusal_toasts(), 1);
        }
    }

    /// The two switches are apart: one's refusal leaves the other ahead.
    #[test]
    fn one_role_switch_leaves_the_other() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut p = Panel::new();
        let role = p.detail.role(p.role()).unwrap().clone();
        let _hoist = p.toggle(Toggle::Hoist, true);
        let mention = p.toggle(Toggle::Mentionable, true);
        p.answer(&mention, false);
        assert!(p.r.toggle(&role, Toggle::Hoist), "the other stays ahead");
        assert!(!p.r.toggle(&role, Toggle::Mentionable));
    }

    /// Two renames, R1 then R2, which sends the whole name: R2 taken means
    /// the server holds R2's name, so R1's refusal says nothing about it,
    /// whichever comes first (GEL-452).
    #[test]
    fn an_older_renames_refusal_does_not_speak_for_a_newer_one() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for r2_first in [true, false] {
            let mut p = Panel::new();
            let r1 = p.rename();
            let r2 = p.rename();
            if r2_first {
                p.answer(&r2, true);
                p.answer(&r1, false);
            } else {
                p.answer(&r1, false);
                p.answer(&r2, true);
            }
            let case = format!("R2 answered first {r2_first}");
            assert_eq!(p.status(), Some(common::saved()), "{case}");
            assert_eq!(p.name_error(), None, "{case}");
            if r2_first {
                assert_eq!(p.refusal_toasts(), 0, "{case}");
            }
        }
    }

    /// "Alle Mitglieder", B1 then B2: B2 taken, then B1's refusal says
    /// "Gespeichert." and raises no toast; a refusal alone raises one.
    #[test]
    fn a_moot_member_permissions_refusal_raises_no_toast() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut p = Panel::new();
        let b1 = p.base(vec![Permission::SendFiles]);
        let b2 = p.base(vec![Permission::SendFiles, Permission::MentionEveryone]);
        p.answer(&b2, true);
        p.answer(&b1, false);
        assert_eq!(p.status(), Some(common::saved()));
        assert_eq!(p.toasts_of(servers::error_server_not_saved()), 0);

        let mut p = Panel::new();
        let b = p.base(vec![Permission::SendFiles]);
        p.answer(&b, false);
        assert_eq!(p.status(), Some(common::not_saved()));
        assert_eq!(p.toasts_of(servers::error_server_not_saved()), 1);
    }

    /// W1's outcome is unknown and W2 is taken, in either order: the
    /// server may apply W1 after W2, so the panel says "Nicht gespeichert"
    /// rather than "Gespeichert.", shows the server's value, not its own,
    /// and reads the server's detail again (GEL-452). For switches and for
    /// renames, after a timeout, a broken connection and a gateway's 504.
    #[test]
    fn a_write_of_unknown_outcome_leaves_the_server_to_say() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let unknown = || {
            [
                gelabber_client::ApiError::timeout("10 s"),
                gelabber_client::ApiError::network(
                    gelabber_client::NetworkFault::Interrupted,
                    "connection reset",
                ),
                gelabber_client::ApiError::Api {
                    status: 504,
                    code: "internal".into(),
                    message: "gateway".into(),
                    fields: serde_json::Value::Null,
                    retry_after: None,
                    request_id: None,
                    scope: None,
                    limit: None,
                    measure: None,
                },
            ]
        };
        for rename in [false, true] {
            for (kind, error) in unknown().into_iter().enumerate() {
                for w2_first in [true, false] {
                    let error = error.clone();
                    let mut p = Panel::new();
                    let (w1, w2) = if rename {
                        (p.rename(), p.rename())
                    } else {
                        let w1 = p.permissions(with(&[Permission::ManageServer]));
                        let w2 = p.permissions(with(&[
                            Permission::ManageServer,
                            Permission::ManageChannels,
                        ]));
                        (w1, w2)
                    };
                    if w2_first {
                        p.answer(&w2, true);
                        p.settle(&w1, Err(error));
                    } else {
                        p.settle(&w1, Err(error));
                        p.answer(&w2, true);
                    }
                    let case =
                        format!("rename {rename}, error {kind}, W2 answered first {w2_first}");
                    assert_eq!(p.status(), Some(common::not_saved()), "{case}");
                    assert!(!p.permissions_ahead(), "{case}");
                    let reload = format!("server:{}", p.detail.server.id);
                    crate::app::testkit::eventually("the detail read again", || {
                        p.client.with_state(|s| s.op(&reload).is_some())
                    });
                }
            }
        }
    }

    /// R1 then R2; R2 is refused with its own error, then R1 is refused:
    /// the field, which holds R2's name, keeps R2's error.
    #[test]
    fn an_older_renames_refusal_leaves_the_newer_ones_error() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut p = Panel::new();
        let r1 = p.rename();
        let r2 = p.rename();
        let mut taken = refused("validation_failed");
        if let gelabber_client::ApiError::Api { fields, status, .. } = &mut taken {
            *status = 400;
            *fields = serde_json::json!({ "name": "taken" });
        }
        p.settle(&r2, Err(taken));
        let error = p.name_error().map(str::to_owned);
        assert!(error.is_some(), "R2's refusal names the field");
        p.answer(&r1, false);
        assert_eq!(p.name_error().map(str::to_owned), error);
    }

    /// A move shows at once and stays until the server's detail has the
    /// order; a refusal puts the server's order back and says so
    /// (GEL-317).
    #[test]
    fn a_new_order_shows_ahead_until_the_server_answers() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let moderation: Uuid = crate::app::testkit::MODERATION.parse().unwrap();
        let regulars: Uuid = crate::app::testkit::STAMMGAESTE.parse().unwrap();
        let mut p = Panel::new();
        assert_eq!(p.listed(), [moderation, regulars]);
        let write = p.order(vec![regulars, moderation]);
        assert_eq!(p.listed(), [regulars, moderation]);
        let shown = p.r.shown(&p.detail);
        assert_eq!(shown.role(regulars).unwrap().position, 0, "ranks as listed");
        p.answer(&write, true);
        assert_eq!(
            p.listed(),
            [regulars, moderation],
            "until the detail has it"
        );
        for r in &mut p.detail.roles {
            r.position = if r.id == regulars { 0 } else { 1 };
        }
        let again = p.order(vec![regulars, moderation]);
        p.answer(&again, true);
        assert!(p.r.order.is_none(), "the detail agrees");

        let mut p = Panel::new();
        let write = p.order(vec![regulars, moderation]);
        p.settle(&write, Err(refused("role_hierarchy")));
        assert_eq!(p.listed(), [moderation, regulars]);
        assert_eq!(p.refusal_toasts(), 1);
        assert!(
            p.toasts
                .texts()
                .iter()
                .any(|t| t.contains(gelabber_i18n::auth::error_role_hierarchy())),
            "{:?}",
            p.toasts.texts()
        );
    }

    const KAI: Uuid = Uuid::from_u128(0x4a);
    const MIA: Uuid = Uuid::from_u128(0x4b);

    type Log = std::sync::Arc<parking_lot::Mutex<Vec<(String, String, serde_json::Value)>>>;

    /// The stand-in's answers: a role write gives back the role with the
    /// change, an "Alle Mitglieder" write the server with it.
    fn taking(
        log: Log,
    ) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static
    {
        use crate::app::testkit::{HOME, Reply, roles, workspace};
        move |method, path, body| {
            let sent: serde_json::Value = serde_json::from_str(body).ok()?;
            let mut answer = if let Some(id) = path.strip_prefix("/roles/") {
                roles().as_array()?.iter().find(|r| r["id"] == id)?.clone()
            } else if path == format!("/servers/{HOME}") && method == "PATCH" {
                workspace("GET", "/servers")?.body[0].clone()
            } else {
                return None;
            };
            log.lock().push((method.into(), path.into(), sent.clone()));
            answer.as_object_mut()?.extend(sent.as_object()?.clone());
            Some(Reply::json(answer))
        }
    }

    /// What the stand-in was sent to `path`, in order.
    fn sent(log: &Log, path: &str) -> Vec<serde_json::Value> {
        log.lock()
            .iter()
            .filter(|(_, p, _)| p == path)
            .map(|(_, _, body)| body.clone())
            .collect()
    }

    /// Switching off "Sprachkanälen beitreten" on Moderation asks first
    /// while people in voice would lose it, and counts them: Kai and Mia
    /// hold it through Moderation alone, Lena owns the server. Cancelling
    /// keeps the switch and sends nothing; once Mia keeps it through
    /// Stammgäste, the question counts only Kai, and "Abschalten" sends.
    #[test]
    fn switching_off_a_voice_right_asks_when_it_disconnects_people() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let lena: Uuid = crate::app::testkit::LENA.parse().unwrap();
        let (mut p, _api, log) = Panel::serving();
        let moderation = Choice::Role(p.role());
        let regulars: Uuid = crate::app::testkit::STAMMGAESTE.parse().unwrap();
        p.join(&[p.role()], &[p.role(), regulars]);
        p.flags_mut(moderation).push(Permission::JoinVoice);
        let everyone = [KAI, MIA, lena];
        p.flip(lena, &everyone, moderation, Permission::JoinVoice, false);
        assert_eq!(
            p.question(),
            Some((
                "„Sprachkanälen beitreten“ für „Moderation“ abschalten?".to_owned(),
                Some(
                    "2 Personen im Sprachkanal verlieren das Recht und werden sofort getrennt."
                        .to_owned()
                )
            ))
        );
        p.reply(false);
        assert!(
            p.shows(moderation, Permission::JoinVoice),
            "cancel keeps it"
        );
        assert!(p.r.writes.is_empty(), "cancel sends nothing");

        p.flags_mut(Choice::Role(regulars))
            .push(Permission::JoinVoice);
        p.flip(lena, &everyone, moderation, Permission::JoinVoice, false);
        let (_, message) = p.question().expect("asked");
        assert_eq!(
            message.as_deref(),
            Some("1 Person im Sprachkanal verliert das Recht und wird sofort getrennt.")
        );
        p.reply(true);
        assert!(!p.shows(moderation, Permission::JoinVoice));
        p.settled();
        let path = format!("/roles/{}", p.role());
        assert_eq!(
            sent(&log, &path),
            [serde_json::json!({"permissions": [
                "moderate_members", "manage_messages", "mention_everyone"
            ]})]
        );
    }

    /// No question when nobody in voice would lose the right: those there
    /// keep it through another role or "Alle Mitglieder", or own the
    /// server, or those who lose it are not in voice. Switching a right on
    /// never asks. "Alle Mitglieder" asks by its own name.
    #[test]
    fn switching_off_a_voice_right_that_nobody_there_loses_asks_nothing() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let lena: Uuid = crate::app::testkit::LENA.parse().unwrap();
        let regulars: Uuid = crate::app::testkit::STAMMGAESTE.parse().unwrap();
        let mut p = Panel::new();
        let moderation = Choice::Role(p.role());
        p.join(&[p.role()], &[p.role(), regulars]);
        for target in [moderation, Choice::Role(regulars)] {
            p.flags_mut(target).push(Permission::GoLive);
        }
        let flip_back = |p: &mut Panel, in_voice: &[Uuid]| {
            p.r = Roles::default();
            p.flip(lena, in_voice, moderation, Permission::GoLive, false);
            p.question()
        };
        // Mia keeps it through Stammgäste, Lena owns the server.
        assert_eq!(flip_back(&mut p, &[MIA, lena]), None);
        // Kai loses it, but is not in voice.
        assert_eq!(flip_back(&mut p, &[]), None);
        assert!(!p.shows(moderation, Permission::GoLive), "sent at once");
        // "Alle Mitglieder" gives it too: Kai keeps it.
        p.flags_mut(Choice::Base).push(Permission::GoLive);
        assert_eq!(flip_back(&mut p, &[KAI]), None);
        // Switching it off on "Alle Mitglieder" leaves Kai only Moderation's.
        p.r = Roles::default();
        p.flip(lena, &[KAI], Choice::Base, Permission::GoLive, false);
        assert_eq!(p.question(), None, "Moderation still gives it");
        p.flags_mut(moderation).retain(|f| *f != Permission::GoLive);
        p.r = Roles::default();
        p.flip(lena, &[KAI], Choice::Base, Permission::GoLive, false);
        let (title, _) = p.question().expect("Kai loses it");
        assert_eq!(title, "„Live gehen“ für „Alle Mitglieder“ abschalten?");
        p.reply(false);
        // On never asks.
        p.r = Roles::default();
        p.flip(lena, &[KAI, MIA], moderation, Permission::JoinVoice, true);
        assert_eq!(p.question(), None);
        assert!(p.shows(moderation, Permission::JoinVoice));
    }

    /// GEL-103: switching "Kanäle sehen" off on "Alle Mitglieder" always
    /// asks, cancelling keeps it. On Moderation it asks only while members
    /// would then see no channel, counting them: Kai and Mia hold it
    /// through Moderation alone, Lena owns the server. "Ausschalten" sends.
    #[test]
    fn switching_off_view_channels_asks_who_then_sees_nothing() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let lena: Uuid = crate::app::testkit::LENA.parse().unwrap();
        let view = Permission::ViewChannels;
        let title = "„Kanäle sehen“ ausschalten?".to_owned();
        let (mut p, _api, log) = Panel::serving();
        let moderation = Choice::Role(p.role());
        p.join(&[p.role()], &[p.role()]);
        assert!(p.shows(Choice::Base, view), "on since the update");
        p.flags_mut(moderation).push(view);
        p.flip(lena, &[], Choice::Base, view, false);
        assert_eq!(
            p.question(),
            Some((
                title.clone(),
                Some(
                    "Mitglieder ohne eine Rolle mit „Kanäle sehen“ sehen dann keinen Kanal mehr, auch neue Mitglieder."
                        .to_owned()
                )
            ))
        );
        p.reply(false);
        assert!(p.shows(Choice::Base, view), "cancel keeps it");
        assert!(p.r.writes.is_empty(), "cancel sends nothing");
        // "Alle Mitglieder" still gives it: nobody loses sight.
        p.flip(lena, &[], moderation, view, false);
        assert_eq!(p.question(), None);
        p.settled();

        p.r = Roles::default();
        p.flags_mut(Choice::Base).retain(|f| *f != view);
        p.flip(lena, &[], moderation, view, false);
        assert_eq!(
            p.question(),
            Some((
                title,
                Some("2 Mitglieder sehen dann keinen Kanal mehr.".to_owned())
            ))
        );
        p.reply(true);
        assert!(!p.shows(moderation, view));
        p.settled();
        let path = format!("/roles/{}", p.role());
        assert_eq!(
            sent(&log, &path).last(),
            Some(&serde_json::json!({"permissions": [
                "moderate_members", "manage_messages", "mention_everyone"
            ]}))
        );
    }

    /// Kai manages the server through Stammgäste and Moderation: switching
    /// it off on Moderation, which he holds, is allowed (he keeps it
    /// through Stammgäste) and asks first; the owner is never asked.
    #[test]
    fn switching_off_manage_server_on_ones_own_role_asks_first() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let lena: Uuid = crate::app::testkit::LENA.parse().unwrap();
        let regulars: Uuid = crate::app::testkit::STAMMGAESTE.parse().unwrap();
        let mut p = Panel::new();
        let moderation = Choice::Role(p.role());
        p.join(&[regulars, p.role()], &[]);
        for role in &mut p.detail.roles {
            let top = role.id == regulars;
            role.position = if top { 0 } else { 1 };
            role.permissions = vec![Permission::ManageServer];
        }
        let flag = Permission::ManageServer;
        assert_eq!(
            switch_lock(KAI, moderation, flag, &p.detail),
            None,
            "allowed"
        );
        p.flip(KAI, &[], moderation, flag, false);
        assert_eq!(
            p.question(),
            Some((
                "„Server verwalten“ an deiner eigenen Rolle abschalten?".to_owned(),
                Some(
                    "Du hast diese Rolle selbst. „Server verwalten“ behältst du danach nur über deine anderen Rollen."
                        .to_owned()
                )
            ))
        );
        p.reply(false);
        assert!(p.shows(moderation, flag));
        p.flip(lena, &[], moderation, flag, false);
        assert_eq!(p.question(), None, "the owner");
        assert!(!p.shows(moderation, flag));
    }

    /// "Gespeichert." after a switch and after a colour offers
    /// "Rückgängig"; it sends the value before, and the undo's own
    /// "Gespeichert." offers none.
    #[test]
    fn undo_sends_the_switch_the_colour_and_the_role_switches_back() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let lena: Uuid = crate::app::testkit::LENA.parse().unwrap();
        let (mut p, _api, log) = Panel::serving();
        let id = p.role();
        let moderation = Choice::Role(id);
        let path = format!("/roles/{id}");
        let action = |p: &Panel| p.r.status.line.as_ref().and_then(|l| l.action.clone());
        let press_undo = |p: &mut Panel| {
            p.frame(|ui, app, r, detail| {
                let (_, back) = r.undo.take().expect("an undo");
                let shown = r.shown(detail);
                undo(ui, app, r, (lena, &shown), &HashSet::new(), back);
            });
        };

        p.flip(lena, &[], moderation, Permission::ManageChannels, true);
        p.settled();
        assert_eq!(p.status(), Some(common::saved()));
        assert_eq!(action(&p).as_deref(), Some(texts::roles_undo()));
        press_undo(&mut p);
        assert!(!p.shows(moderation, Permission::ManageChannels));
        assert_eq!(action(&p), None, "the button goes");
        p.settled();
        assert_eq!(p.status(), Some(common::saved()));
        assert_eq!(action(&p), None, "the undo offers none");
        let base = ["moderate_members", "manage_messages", "mention_everyone"];
        assert_eq!(
            sent(&log, &path),
            [
                serde_json::json!({"permissions": [
                    "moderate_members", "manage_channels", "manage_messages", "mention_everyone"
                ]}),
                serde_json::json!({"permissions": base}),
            ]
        );

        p.frame(|_, app, r, detail| {
            let look = |color| Look {
                color,
                color2: None,
                icon: None,
            };
            let (green, blue) = (look(RoleColor::Green), look(RoleColor::Blue));
            write_look(app, r, detail.server.id, id, green, Some(blue));
        });
        p.settled();
        assert_eq!(action(&p).as_deref(), Some(texts::roles_undo()));
        press_undo(&mut p);
        p.settled();
        assert_eq!(action(&p), None);
        let colours: Vec<serde_json::Value> = sent(&log, &path).into_iter().skip(2).collect();
        assert_eq!(
            colours,
            [
                serde_json::json!({"color": "green", "color2": "", "icon": ""}),
                serde_json::json!({"color": "blue", "color2": "", "icon": ""})
            ]
        );

        for (toggle, field, skip) in [
            (Toggle::Hoist, "hoist", 4),
            (Toggle::Mentionable, "mentionable", 6),
            (Toggle::SelfAssignable, "self_assignable", 8),
        ] {
            p.frame(|_, app, r, detail| {
                write_toggle(app, r, detail.server.id, (id, toggle), true, Some(false));
            });
            p.settled();
            assert_eq!(action(&p).as_deref(), Some(texts::roles_undo()));
            press_undo(&mut p);
            p.settled();
            assert_eq!(action(&p), None);
            let written: Vec<serde_json::Value> =
                sent(&log, &path).into_iter().skip(skip).collect();
            assert_eq!(
                written,
                [
                    serde_json::json!({ field: true }),
                    serde_json::json!({ field: false })
                ]
            );
        }
    }
}
