//! Server settings, v0.10 roles (#516; web pages/ServerRoles.tsx,
//! serverRoles.css, servers/roles.ts): the "Rollen" editor (the list and
//! the chosen role's panel), and the role chips and picker on a member
//! row. Every change saves at once and shows ahead of the server's answer,
//! as the web's optimistic writes do. A role's Mitglieder tab gives it to
//! several members, or takes it from one, in one write (GEL-88).

use std::collections::{BTreeMap, HashMap, HashSet};

use egui::{Color32, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use gelabber_client::rank::{self, Direction};
use gelabber_client::{
    ApiError, Member, NewRole, OpState, Permission, Role, RoleColor, RolePatch, ServerDetail,
    ServerRole,
};
use gelabber_i18n::{common, roles as role_texts, server_settings as texts, servers};
use uuid::Uuid;

use super::PERMISSIONS;
use super::hierarchy::{
    Lock, PickerRow, add_lock, delete_lock, own_manage_off, picker_rows, remove_lock, role_lock,
    switch_lock, target_flags, voice_losses,
};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::rules::{Failure, FormErrors, ROLE_NAME_MAX, field_message, validate_role_name};
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, role_color};
use crate::widgets::{
    Avatar, Button, ButtonVariant, Checkbox, IconButton, Popover, Switch, TextField, eased,
};

/// A row of the roles list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Owner,
    Role(Uuid),
    /// "Alle Mitglieder": `member_permissions`.
    Base,
}

/// A value shown ahead of the server's answer; `settled` once the write
/// is in, so a detail that never comes back the same cannot keep it.
struct Ahead<T> {
    value: T,
    settled: Option<f64>,
}

impl<T> Ahead<T> {
    fn new(value: T) -> Self {
        Self {
            value,
            settled: None,
        }
    }
}

/// How long a settled value may wait for the detail to agree.
const SETTLE_SECS: f64 = 3.0;

/// A write on its way, by what it does. The quick ones carry their own
/// number: each settles from its own request's answer.
#[derive(Clone, Debug, PartialEq)]
enum Write {
    /// "Neue Rolle", with the name it sent.
    Create(String),
    /// A role's permissions; each write sends the whole list.
    Permissions(Uuid, u64),
    /// A role's colour, sent alone.
    Color(Uuid, u64),
    /// Whether a role is shown apart in the member list, sent alone.
    Hoist(Uuid, u64),
    Rename(Uuid, u64),
    Delete(Uuid),
    /// A member's roles, by user.
    Member(Uuid, u64),
    /// A role given to or taken from several members (`POST
    /// /api/roles/{id}/members`), by role. It sends a change, not the
    /// whole value, so a newer one does not carry an older one's.
    Holders(Uuid, u64),
    /// "Alle Mitglieder".
    Base(u64),
    /// The custom roles' order; each write sends all of them.
    Order(u64),
}

impl Write {
    /// The client's op key (commands.rs).
    fn key(&self, server: Uuid) -> String {
        match self {
            Self::Create(_) => format!("create_role:{server}"),
            Self::Permissions(id, seq)
            | Self::Color(id, seq)
            | Self::Hoist(id, seq)
            | Self::Rename(id, seq) => format!("role:{id}:{seq}"),
            Self::Delete(id) => format!("delete_role:{id}"),
            Self::Member(user, seq) => format!("member_roles:{user}:{seq}"),
            Self::Holders(role, seq) => format!("role_members:{role}:{seq}"),
            Self::Base(seq) => format!("member_permissions:{server}:{seq}"),
            Self::Order(seq) => format!("role_order:{server}:{seq}"),
        }
    }

    /// The number of a quick write.
    fn seq(&self) -> Option<u64> {
        match self {
            Self::Permissions(_, seq)
            | Self::Color(_, seq)
            | Self::Hoist(_, seq)
            | Self::Rename(_, seq)
            | Self::Member(_, seq)
            | Self::Holders(_, seq)
            | Self::Base(seq)
            | Self::Order(seq) => Some(*seq),
            Self::Create(_) | Self::Delete(_) => None,
        }
    }

    /// Whether `other` writes the same value ahead of the server. A rename
    /// sends the whole name, so a newer one carries an older one.
    fn same_value(&self, other: &Write) -> bool {
        match (self, other) {
            (Self::Permissions(a, _), Self::Permissions(b, _))
            | (Self::Color(a, _), Self::Color(b, _))
            | (Self::Hoist(a, _), Self::Hoist(b, _))
            | (Self::Rename(a, _), Self::Rename(b, _))
            | (Self::Member(a, _), Self::Member(b, _)) => a == b,
            (Self::Base(_), Self::Base(_)) | (Self::Order(_), Self::Order(_)) => true,
            _ => false,
        }
    }
}

/// One switch of a panel set to `on`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Flip {
    target: Choice,
    flag: Permission,
    on: bool,
}

/// What "Rückgängig" puts back: a switch, or a role's colour before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Undo {
    Flip(Flip),
    Color(Uuid, RoleColor),
    Hoist(Uuid, bool),
}

/// The key of the question a switch asks before it goes off.
const SWITCH_QUESTION: &str = "role-switch";

/// How long "Gespeichert." offers "Rückgängig".
const UNDO_SECS: f64 = 10.0;

/// What a [`Write::Holders`] changes.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    role: Uuid,
    add: Vec<Uuid>,
    remove: Vec<Uuid>,
}

impl Change {
    /// `ids`, a member's roles, with this change.
    fn apply(&self, user: Uuid, ids: &mut Vec<Uuid>) {
        if self.remove.contains(&user) {
            ids.retain(|id| *id != self.role);
        } else if self.add.contains(&user) && !ids.contains(&self.role) {
            ids.push(self.role);
        }
    }

    /// Whether `detail` shows it already.
    fn shown_in(&self, detail: &ServerDetail) -> bool {
        detail.members.iter().all(|m| {
            let holds = m.role_ids.contains(&self.role);
            (!self.add.contains(&m.user_id) || holds)
                && (!self.remove.contains(&m.user_id) || !holds)
        })
    }
}

/// How many members "Mitglieder hinzufügen" takes at once (the API's
/// limit).
const ADD_MAX: usize = 50;

/// The custom role panel's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Settings,
    Members,
}

/// "Mitglieder hinzufügen" while open: its search and the members chosen.
#[derive(Default)]
struct Adding {
    role: Uuid,
    query: String,
    chosen: Vec<Uuid>,
}

/// The name field of the chosen role: its text and the name it last took
/// over from the server (web `RoleNameField`).
struct NameField {
    role: Uuid,
    text: String,
    synced: String,
}

#[derive(Default)]
pub(crate) struct Roles {
    chosen: Option<Choice>,
    name: Option<NameField>,
    name_errors: FormErrors,
    /// The panel's `InlineStatus`.
    pub(super) status: Status,
    /// The new role whose name field takes the focus.
    focus_name: Option<Uuid>,
    writes: Vec<Write>,
    permissions: HashMap<Uuid, Ahead<Vec<Permission>>>,
    colors: HashMap<Uuid, Ahead<RoleColor>>,
    hoists: HashMap<Uuid, Ahead<bool>>,
    deleted: HashSet<Uuid>,
    /// Members' role ids, by user.
    members: HashMap<Uuid, Ahead<Vec<Uuid>>>,
    /// Roles given and taken in the Mitglieder tab, by write number: put
    /// over `members` in that order.
    changes: BTreeMap<u64, Ahead<Change>>,
    /// "Alle Mitglieder" ahead of the server's answer.
    base: Option<Ahead<Vec<Permission>>>,
    /// The custom role ids, highest first, ahead of the server's answer.
    order: Option<Ahead<Vec<Uuid>>>,
    /// Refused writes that only older writes of the same value were still
    /// waiting on: an older one's success afterwards is not theirs.
    refused: Vec<Write>,
    /// The newest accepted write of a value while older ones of it are
    /// still on their way: the server holds its value, with their changes.
    accepted: Vec<Write>,
    /// Writes whose outcome is unknown (a timeout, a broken connection, a
    /// gateway's 502 or 504) while newer ones of the same value were on
    /// their way: the server may still apply them after those.
    timed_out: Vec<Write>,
    /// The refused write the status line speaks of until a click or a
    /// success of the same value: another value's success does not say
    /// "Gespeichert" over it.
    unresolved: Option<Write>,
    /// The member whose picker is open.
    picker: Option<Uuid>,
    /// The picker's search, from [`SEARCH_FROM`] roles on.
    picker_query: String,
    tab: Tab,
    adding: Option<Adding>,
    /// The switch waiting for its question's answer, and whether its
    /// success offers "Rückgängig".
    asked: Option<(Flip, bool)>,
    /// The write whose success offers "Rückgängig", and what that puts
    /// back; the status line's button reaches it while it shows.
    undo: Option<(Write, Undo)>,
}

// ------------------------------------------------------------- helpers

/// Custom roles by position (`rolesInOrder`), without `hidden` ones.
fn in_order(roles: &[ServerRole], hidden: &HashSet<Uuid>) -> Vec<ServerRole> {
    let mut list: Vec<ServerRole> = roles
        .iter()
        .filter(|r| !hidden.contains(&r.id))
        .cloned()
        .collect();
    list.sort_by(|a, b| a.position.cmp(&b.position).then(a.id.cmp(&b.id)));
    list
}

/// How many members hold each custom role (`roleCounts`).
fn counts(detail: &ServerDetail) -> HashMap<Uuid, usize> {
    let mut counts: HashMap<Uuid, usize> = detail.roles.iter().map(|r| (r.id, 0)).collect();
    for member in &detail.members {
        let held: HashSet<&Uuid> = member.role_ids.iter().collect();
        for id in held {
            if let Some(n) = counts.get_mut(id) {
                *n += 1;
            }
        }
    }
    counts
}

/// The colour for a new role: the first one no role uses, else amber.
fn next_color(roles: &[ServerRole]) -> RoleColor {
    RoleColor::ALL
        .into_iter()
        .find(|c| !roles.iter().any(|r| r.color == *c))
        .unwrap_or(RoleColor::Amber)
}

/// `name`, or `name 2`, `name 3` … when a role has it (ignoring case).
fn next_name(roles: &[ServerRole], name: &str) -> String {
    let taken: HashSet<String> = roles.iter().map(|r| r.name.to_lowercase()).collect();
    if !taken.contains(&name.to_lowercase()) {
        return name.to_owned();
    }
    (2..)
        .map(|n| format!("{name} {n}"))
        .find(|candidate| !taken.contains(&candidate.to_lowercase()))
        .unwrap_or_default()
}

/// One switch flipped, in canonical order (`togglePermission`).
fn toggle_permission(current: &[Permission], flag: Permission) -> Vec<Permission> {
    let on = !current.contains(&flag);
    Permission::ALL
        .into_iter()
        .filter(|p| if *p == flag { on } else { current.contains(p) })
        .collect()
}

/// One checkbox of a member's picker (`toggleMemberRole`).
fn toggle_role(ids: &[Uuid], id: Uuid) -> Vec<Uuid> {
    if ids.contains(&id) {
        ids.iter().copied().filter(|r| *r != id).collect()
    } else {
        ids.iter().copied().chain([id]).collect()
    }
}

/// The panel the editor opens on: the first custom role, else "Alle
/// Mitglieder" (`defaultRoleSelection`).
fn default_choice(roles: &[ServerRole]) -> Choice {
    roles.first().map_or(Choice::Base, |r| Choice::Role(r.id))
}

/// A colour's name, the swatch's label.
fn color_name(color: RoleColor) -> &'static str {
    match color {
        RoleColor::Amber => texts::roles_color_name_amber(),
        RoleColor::Blue => texts::roles_color_name_blue(),
        RoleColor::Green => texts::roles_color_name_green(),
        RoleColor::Pink => texts::roles_color_name_pink(),
        RoleColor::Violet => texts::roles_color_name_violet(),
        RoleColor::Coral => texts::roles_color_name_coral(),
    }
}

/// `RoleDot`: 10px, with a 1px inset ring in `border` so it shows on
/// light themes.
pub(crate) fn dot(painter: &Painter, center: Pos2, fill: Color32, theme: &Theme) {
    painter.circle_filled(center, 5.0, fill);
    painter.circle_stroke(center, 4.5, Stroke::new(1.0, theme.c.border));
}

impl Roles {
    /// Custom roles as the list shows them: without those being deleted,
    /// in the order ahead of the server where one was sent.
    fn ordered(&self, roles: &[ServerRole]) -> Vec<ServerRole> {
        let mut list = in_order(roles, &self.deleted);
        if let Some(order) = &self.order {
            // A role the order does not name (made since) goes last.
            let at = |id: &Uuid| {
                order
                    .value
                    .iter()
                    .position(|x| x == id)
                    .unwrap_or(usize::MAX)
            };
            list.sort_by_key(|r| at(&r.id));
        }
        list
    }

    /// The server as the editor shows it, every value ahead of the server
    /// put in, for the hierarchy's questions: what the actor would hold
    /// after a change follows from what they already sent.
    fn shown(&self, detail: &ServerDetail) -> ServerDetail {
        let mut shown = detail.clone();
        shown.roles = self
            .ordered(&detail.roles)
            .into_iter()
            .enumerate()
            .map(|(i, mut role)| {
                if self.order.is_some() {
                    role.position = i as i32;
                }
                role.permissions = self.flags(&role).to_vec();
                role
            })
            .collect();
        if let Some(base) = &self.base {
            shown.server.member_permissions = base.value.clone();
        }
        for member in &mut shown.members {
            member.role_ids = self.member_ids(member);
        }
        shown
    }

    /// The role's colour, ahead of the server.
    fn color(&self, role: &ServerRole) -> RoleColor {
        self.colors.get(&role.id).map_or(role.color, |a| a.value)
    }

    /// Whether the role is shown apart in the member list, ahead of the
    /// server.
    fn hoist(&self, role: &ServerRole) -> bool {
        self.hoists.get(&role.id).map_or(role.hoist, |a| a.value)
    }

    fn flags<'a>(&'a self, role: &'a ServerRole) -> &'a [Permission] {
        self.permissions
            .get(&role.id)
            .map_or(&role.permissions, |a| &a.value)
    }

    /// A member's role ids, ahead of the server: their own write's, then
    /// the Mitglieder tab's changes in the order they were sent.
    fn member_ids(&self, member: &Member) -> Vec<Uuid> {
        let mut ids = self
            .members
            .get(&member.user_id)
            .map_or_else(|| member.role_ids.clone(), |a| a.value.clone());
        for change in self.changes.values() {
            change.value.apply(member.user_id, &mut ids);
        }
        ids
    }

    /// The number of the next quick write: unique for the process, so no
    /// earlier op of the client has its key. (Clearing a reused key raced
    /// with the write's own op on the client's runtime and could take its
    /// answer away, GEL-408.)
    fn next(&mut self) -> u64 {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
    }

    /// Opens `user`'s role picker, or closes it, with an empty search.
    pub(crate) fn toggle_picker(&mut self, user: Uuid) {
        self.picker = (self.picker != Some(user)).then_some(user);
        self.picker_query.clear();
    }

    fn track(&mut self, _app: &AppCtx, _server: Uuid, write: Write) {
        self.writes.push(write);
    }

    /// Gives `role` to `add` and takes it from `remove` in one write,
    /// shown at once.
    fn change_holders(
        &mut self,
        app: &AppCtx,
        server: Uuid,
        role: Uuid,
        add: Vec<Uuid>,
        remove: Vec<Uuid>,
    ) {
        let seq = self.next();
        self.changes.insert(
            seq,
            Ahead::new(Change {
                role,
                add: add.clone(),
                remove: remove.clone(),
            }),
        );
        self.track(app, server, Write::Holders(role, seq));
        app.client.set_role_members(server, role, add, remove, seq);
    }

    /// A new write, or another role chosen: the status line starts over.
    fn reset_line(&mut self) {
        self.status.clear();
        self.unresolved = None;
        self.undo = None;
    }

    /// "Gespeichert.", with "Rückgängig" after `write` when it offers it.
    fn say_saved(&mut self, ui: &Ui, write: &Write) {
        if self.undo.as_ref().is_some_and(|(w, _)| w == write) {
            self.status
                .success_with_action(ui, common::saved(), texts::roles_undo(), UNDO_SECS);
        } else {
            self.status.success(ui, common::saved());
        }
    }
}

/// A permission's label, as its switch shows it.
fn permission_label(flag: Permission) -> &'static str {
    PERMISSIONS
        .into_iter()
        .find(|(p, _, _)| *p == flag)
        .map_or("", |(_, label, _)| label())
}

/// A switch flipped, or "Rückgängig" flipping one back: switching off a
/// voice right that people in voice would lose, or `manage_server` on a
/// role the actor holds, asks first; anything else writes at once.
fn request(
    ctx: &egui::Context,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, shown): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    flip: Flip,
    offer_undo: bool,
) {
    let question = if flip.on {
        None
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

/// Sends `role`'s new colour; `before`, when given, is what "Rückgängig"
/// puts back.
fn write_color(
    app: &mut AppCtx,
    r: &mut Roles,
    server: Uuid,
    role: Uuid,
    color: RoleColor,
    before: Option<RoleColor>,
) {
    r.reset_line();
    r.colors.insert(role, Ahead::new(color));
    let seq = r.next();
    let write = Write::Color(role, seq);
    if let Some(before) = before {
        r.undo = Some((write.clone(), Undo::Color(role, before)));
    }
    r.track(app, server, write);
    app.client.update_role(
        server,
        role,
        RolePatch {
            color: Some(color),
            ..RolePatch::default()
        },
        seq,
    );
}

/// Sends whether `role` is listed apart; `before`, when given, is what
/// "Rückgängig" puts back.
fn write_hoist(
    app: &mut AppCtx,
    r: &mut Roles,
    server: Uuid,
    role: Uuid,
    hoist: bool,
    before: Option<bool>,
) {
    r.reset_line();
    r.hoists.insert(role, Ahead::new(hoist));
    let seq = r.next();
    let write = Write::Hoist(role, seq);
    if let Some(before) = before {
        r.undo = Some((write.clone(), Undo::Hoist(role, before)));
    }
    r.track(app, server, write);
    app.client.update_role(
        server,
        role,
        RolePatch {
            hoist: Some(hoist),
            ..RolePatch::default()
        },
        seq,
    );
}

/// "Rückgängig": the inverse of the write that offered it, against the
/// state now. A switch goes through [`request`], so its questions apply,
/// and its lock: the line then says why instead. The undo offers none.
fn undo(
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
        Undo::Color(role, color) => write_color(app, r, shown.server.id, role, color, None),
        Undo::Hoist(role, hoist) => write_hoist(app, r, shown.server.id, role, hoist, None),
    }
}

/// A member's custom roles in position order, as their row shows them.
pub(crate) fn held(r: &Roles, detail: &ServerDetail, member: &Member) -> Vec<(String, RoleColor)> {
    let ids = r.member_ids(member);
    r.ordered(&detail.roles)
        .into_iter()
        .filter(|role| ids.contains(&role.id))
        .map(|role| (role.name.clone(), r.color(&role)))
        .collect()
}

// ------------------------------------------------------------- answers

/// The answers to the editor's questions: a role's delete and a switch
/// going off. Once per frame of the page, before [`poll`]; the profile's
/// picker asks neither.
pub(super) fn confirm_answers(ui: &Ui, app: &mut AppCtx, r: &mut Roles, detail: &ServerDetail) {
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
    r.colors
        .retain(|id, a| role(id).is_some_and(|x| x.color != a.value) && !stale(a.settled));
    r.hoists
        .retain(|id, a| role(id).is_some_and(|x| x.hoist != a.value) && !stale(a.settled));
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
        .chain(r.colors.values().map(|a| a.settled))
        .chain(r.hoists.values().map(|a| a.settled))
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
            Write::Color(id, _) => {
                r.colors.remove(id);
            }
            Write::Hoist(id, _) => {
                r.hoists.remove(id);
            }
            Write::Member(user, _) => {
                r.members.remove(user);
            }
            Write::Holders(_, seq) => {
                r.changes.remove(seq);
            }
            Write::Base(_) => r.base = None,
            Write::Order(_) => r.order = None,
            Write::Rename(..) | Write::Create(_) | Write::Delete(_) => {}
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
            | Write::Color(..)
            | Write::Hoist(..)
            | Write::Rename(..)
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
        (Write::Color(id, _), Ok(())) if last && refused => {
            r.colors.remove(&id);
        }
        (Write::Hoist(id, _), Ok(())) if last && refused => {
            r.hoists.remove(&id);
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
        (Write::Color(id, _), Ok(())) => {
            if saved {
                if say_saved {
                    r.say_saved(ui, &written);
                }
                if let Some(a) = r.colors.get_mut(&id) {
                    a.settled = Some(now);
                }
            }
        }
        (Write::Hoist(id, _), Ok(())) => {
            if saved {
                if say_saved {
                    r.say_saved(ui, &written);
                }
                if let Some(a) = r.hoists.get_mut(&id) {
                    a.settled = Some(now);
                }
            }
        }
        (Write::Rename(..), Ok(())) => {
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
        (Write::Color(id, _), Err(e)) => {
            if last {
                r.colors.remove(&id);
            }
            r.status.error(ui, common::not_saved());
            app.toasts.failure(servers::error_role_not_saved(), None, e);
        }
        (Write::Hoist(id, _), Err(e)) => {
            if last {
                r.hoists.remove(&id);
            }
            r.status.error(ui, common::not_saved());
            app.toasts.failure(servers::error_role_not_saved(), None, e);
        }
        (Write::Rename(..), Err(e)) => {
            // The field holds a newer name, on its way or refused with its
            // own error: this error is not its.
            if !pending_newer && !refused_newer {
                r.name_errors.from_failure(&Failure::from_api(e), &["name"]);
                r.name_errors.focus = None;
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

// -------------------------------------------------------------- editor

/// `.roles-editor`: the list (232 wide), a 40px gap and the panel; at
/// 640px or less the list stacks over the panel, 24px apart. `width` is
/// the section's, wider than the reading measure.
pub(super) fn editor(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    detail: &ServerDetail,
    width: f32,
) {
    let top = ui.cursor().min;
    let stacked = width <= 640.0;
    let list_w = if stacked { width } else { 232.0 };
    let actor = crate::screens::settings::me(app).map_or(Uuid::nil(), |u| u.id);
    let shown = r.shown(detail);
    let roles = shown.roles.clone();
    // Who sits in the server's voice channels, by the roster.
    let in_voice: HashSet<Uuid> = app.client.with_state(|s| {
        s.voice
            .get(&detail.server.id)
            .map(|seats| seats.keys().copied().collect())
            .unwrap_or_default()
    });
    let chosen = r
        .chosen
        .filter(|c| match c {
            Choice::Role(id) => roles.iter().any(|x| x.id == *id),
            _ => true,
        })
        .unwrap_or_else(|| default_choice(&roles));

    let side = Rect::from_min_size(top, vec2(list_w, f32::INFINITY));
    let side_used = controls::place(
        ui,
        UiBuilder::new()
            .max_rect(side)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            side_list(ui, app, r, (actor, &shown), &roles, chosen);
            ui.min_rect()
        },
    );
    let panel = if stacked {
        Rect::from_min_size(
            pos2(top.x, side_used.bottom() + 24.0),
            vec2(width, f32::INFINITY),
        )
    } else {
        Rect::from_min_size(
            pos2(top.x + list_w + 40.0, top.y),
            vec2(width - list_w - 40.0, f32::INFINITY),
        )
    };
    let panel_used = controls::place(
        ui,
        UiBuilder::new()
            .max_rect(panel)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            match chosen {
                Choice::Role(id) => {
                    if let Some(role) = roles.iter().find(|x| x.id == id) {
                        custom_panel(ui, app, r, (actor, &shown), &in_voice, role);
                    }
                }
                Choice::Owner => owner_panel(ui),
                Choice::Base => base_panel(ui, app, r, (actor, &shown), &in_voice),
            }
            // The status is always there (empty, no height), after the
            // panel's 16px gap.
            ui.add_space(16.0);
            let width = ui.available_width();
            if r.status.ui(ui, width)
                && let Some((_, back)) = r.undo.take()
            {
                let now = r.shown(detail);
                undo(ui, app, r, (actor, &now), &in_voice, back);
            }
            ui.min_rect()
        },
    );
    let bottom = side_used.bottom().max(panel_used.bottom());
    // Only the height: the sections after it keep the reading measure.
    let measure = ui.available_width().min(width);
    ui.advance_cursor_after_rect(Rect::from_min_max(top, pos2(top.x + measure, bottom)));
}

/// The two move buttons of a role row, 24 square, 2 apart.
const MOVES_W: f32 = 24.0 + 2.0 + 24.0;

fn side_list(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    roles: &[ServerRole],
    chosen: Choice,
) {
    let theme = Theme::of(ui.ctx());
    let counts = counts(detail);
    let mut pick = None;
    let mut order = None;
    if list_row(
        ui,
        row(
            "owner".into(),
            theme.c.accent,
            role_texts::owner(),
            1,
            true,
            chosen == Choice::Owner,
        ),
    )
    .0
    {
        pick = Some(Choice::Owner);
    }
    for role in roles {
        ui.add_space(2.0);
        let count = counts.get(&role.id).copied().unwrap_or(0);
        let locked = role_lock(actor, role, detail).is_some();
        let moves =
            [Direction::Up, Direction::Down].map(|d| rank::moved(actor, role.id, d, detail));
        let movable = moves.iter().any(Option::is_some);
        let (clicked, actions) = list_row(
            ui,
            Row {
                actions: if movable { MOVES_W } else { 0.0 },
                ..row(
                    role.id.to_string(),
                    role_color(r.color(role)),
                    &role.name,
                    count,
                    locked,
                    chosen == Choice::Role(role.id),
                )
            },
        );
        if clicked {
            pick = Some(Choice::Role(role.id));
        }
        if movable {
            let [up, down] = moves;
            let labels = [
                texts::roles_move_up(&role.name),
                texts::roles_move_down(&role.name),
            ];
            for (i, (next, label)) in [up, down].into_iter().zip(&labels).enumerate() {
                let at = Rect::from_min_size(
                    pos2(actions.left() + i as f32 * 26.0, actions.center().y - 12.0),
                    vec2(24.0, 24.0),
                );
                // The chevron points down; turned twice it points up.
                let button = IconButton::new(Icon::Chevron, label)
                    .size(24.0)
                    .icon_size(14.0)
                    .turned(if i == 0 { 2 } else { 0 })
                    .disabled(next.is_none())
                    .at(at);
                if ui.add(button).clicked() && next.is_some() {
                    order = next;
                }
            }
        }
    }
    ui.add_space(2.0);
    if list_row(
        ui,
        row(
            "base".into(),
            theme.c.muted,
            role_texts::base(),
            detail.members.len(),
            false,
            chosen == Choice::Base,
        ),
    )
    .0
    {
        pick = Some(Choice::Base);
    }
    let server = detail.server.id;
    if let Some(next) = order {
        r.order = Some(Ahead::new(next.clone()));
        let seq = r.next();
        r.track(app, server, Write::Order(seq));
        app.client.reorder_roles(server, next, seq);
    }
    if let Some(choice) = pick {
        r.reset_line();
        r.chosen = Some(choice);
        r.adding = None;
    }
    ui.add_space(16.0);
    let creating = r.writes.iter().any(|w| matches!(w, Write::Create(_)));
    if ui
        .add(
            Button::new(texts::roles_new())
                .variant(ButtonVariant::Outline)
                .icon(Icon::Plus)
                .fill()
                .disabled(creating),
        )
        .clicked()
        && !creating
    {
        r.reset_line();
        let name = next_name(&detail.roles, texts::roles_new());
        let color = next_color(&detail.roles);
        r.track(app, server, Write::Create(name.clone()));
        app.client.create_role(
            server,
            NewRole {
                name,
                color,
                permissions: Some(Vec::new()),
            },
        );
    }
    ui.add_space(12.0);
    let w = ui.available_width();
    controls::paragraph(ui, texts::roles_order_hint(), text::META, theme.c.muted, w);
}

/// A row of the roles list.
struct Row<'a> {
    id: String,
    color: Color32,
    name: &'a str,
    count: usize,
    /// The lock: the owner, a role the actor does not outrank.
    locked: bool,
    selected: bool,
    /// The width kept free left of the count for buttons.
    actions: f32,
}

fn row(
    id: String,
    color: Color32,
    name: &str,
    count: usize,
    locked: bool,
    selected: bool,
) -> Row<'_> {
    Row {
        id,
        color,
        name,
        count,
        locked,
        selected,
        actions: 0.0,
    }
}

/// `.roles-editor__row`: 40 high, dot, name (15px; 600 when chosen), the
/// lock or the move buttons, and the count, right-aligned. Returns whether
/// it was clicked and where the buttons go.
fn list_row(ui: &mut Ui, row: Row) -> (bool, Rect) {
    let Row {
        id,
        color,
        name,
        count,
        locked,
        selected,
        actions,
    } = row;
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let response = ui.interact(rect, Id::unique(("gelabber-role-row", id)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    let hover = eased(
        ui.ctx(),
        response.id,
        response.hovered(),
        Color32::TRANSPARENT,
        c.hover,
    );
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        corner(theme.radius.md),
        if selected { c.selected } else { hover },
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, rect, theme.radius.md, &theme);
    }
    let mid = rect.center().y;
    dot(painter, pos2(rect.left() + 17.0, mid), color, &theme);
    // `min-width: 1.5em` of the 12px count, right-aligned.
    let count_text = gelabber_i18n::intl::count(count as u64);
    let cb = Block::single(ui, &count_text, text::META, c.muted);
    let count_w = cb.width().max(18.0);
    cb.paint(
        painter,
        pos2(rect.right() - 12.0 - cb.width(), mid - cb.height() / 2.0),
    );
    let mut end = rect.right() - 12.0 - count_w - 12.0;
    let buttons = Rect::from_min_max(pos2(end - actions, rect.top()), pos2(end, rect.bottom()));
    if actions > 0.0 {
        end -= actions + 8.0;
    }
    if locked {
        icons::paint(
            painter,
            Icon::Lock,
            pos2(end - 14.0, mid - 7.0),
            14.0,
            c.muted,
        );
        end -= 14.0 + 12.0;
    }
    let style = TextStyle::new(15.0, if selected { 600.0 } else { 400.0 }, 1.35);
    let nb = Block::single(ui, name, style, c.text);
    let left = rect.left() + 34.0;
    let clip = Rect::from_min_max(pos2(left, rect.top()), pos2(end.max(left), rect.bottom()));
    nb.paint(
        &painter.with_clip_rect(clip.intersect(painter.clip_rect())),
        pos2(left, mid - nb.height() / 2.0),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (response.clicked(), buttons)
}

/// `.roles-editor__header`: the title, and an action at the right.
fn panel_header(ui: &mut Ui, title: &str) -> Rect {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let b = Block::wrapped(ui, title, text::TITLE_SM, theme.c.text, width - 140.0);
    b.paint(
        ui.painter(),
        pos2(rect.left(), rect.center().y - b.height() / 2.0),
    );
    rect
}

fn group_label(ui: &mut Ui, label: &str) {
    let theme = Theme::of(ui.ctx());
    let w = ui.available_width();
    controls::paragraph(ui, label, text::UI.weight(600.0), theme.c.text, w);
    ui.add_space(8.0);
}

fn owner_panel(ui: &mut Ui) {
    let theme = Theme::of(ui.ctx());
    panel_header(ui, role_texts::owner());
    ui.add_space(16.0);
    let w = ui.available_width();
    controls::paragraph(ui, texts::roles_owner_text(), text::BODY, theme.c.muted, w);
    ui.add_space(16.0);
    switches(ui, "owner", |_| true, |_| false, |_| None, true);
}

fn base_panel(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
) {
    panel_header(ui, role_texts::base());
    ui.add_space(16.0);
    // `detail` holds the value ahead of the server already.
    let current = detail.server.member_permissions.clone();
    if let Some(flag) = switches(
        ui,
        "base",
        |p| current.contains(&p),
        |_| false,
        |p| switch_lock(actor, Choice::Base, p, detail),
        false,
    ) {
        let flip = Flip {
            target: Choice::Base,
            flag,
            on: !current.contains(&flag),
        };
        request(ui.ctx(), app, r, (actor, detail), in_voice, flip, true);
    }
}

fn custom_panel(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    role: &ServerRole,
) {
    let locked = role_lock(actor, role, detail).is_some();
    let delete_locked = delete_lock(actor, role, detail);
    let header = panel_header(ui, &role.name);
    let label = texts::roles_delete();
    let bw = Block::single(ui, label, text::UI, Color32::WHITE).width() + 26.0;
    let br = Rect::from_min_size(pos2(header.right() - bw, header.top()), vec2(bw, 32.0));
    let delete = controls::place(ui, UiBuilder::new().max_rect(br), |ui| {
        ui.add(
            Button::new(label)
                .small()
                .variant(ButtonVariant::DangerOutline)
                .disabled(delete_locked.is_some()),
        )
        .clicked()
    });
    // Why the role or its deletion is off: a role ranked too high, or one
    // whose deletion would take the actor's own `manage_server`.
    if let Some(lock) = delete_locked {
        ui.add_space(16.0);
        let theme = Theme::of(ui.ctx());
        let w = ui.available_width();
        let at = controls::paragraph(ui, lock.note(), text::META, theme.c.muted, w);
        ui.interact(
            at,
            Id::unique(("gelabber-role-lock", role.id)),
            Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, lock.note()));
    }
    if delete && delete_locked.is_none() {
        controls::ask(
            ui.ctx(),
            Confirm::danger(
                &format!("delete-role:{}", role.id),
                texts::roles_delete_title(&role.name),
                Some(texts::roles_delete_message()),
                common::delete(),
            ),
        );
    }
    ui.add_space(16.0);

    // "Einstellungen" and "Mitglieder (n)". The tab changes after the
    // frame's content, so a name field left by the click still saves.
    let count = shown_holders(detail, role.id).len();
    let members = texts::roles_tab_members(count);
    let tab = controls::chips(
        ui,
        "role-tabs",
        &[texts::roles_tab_settings(), members.as_str()],
        usize::from(r.tab == Tab::Members),
        32.0,
        None,
    );
    ui.add_space(16.0);
    match r.tab {
        Tab::Settings => settings_tab(ui, app, r, (actor, detail), in_voice, role, locked),
        Tab::Members => members_tab(ui, app, r, (actor, detail), role),
    }
    if let Some(i) = tab {
        r.tab = if i == 0 { Tab::Settings } else { Tab::Members };
        r.adding = None;
    }
}

/// The custom role's "Einstellungen": name, colour and switches.
fn settings_tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    role: &ServerRole,
    locked: bool,
) {
    let server = detail.server.id;
    // The name: saved on Enter or when the field is left, if changed.
    if r.name.as_ref().is_none_or(|f| f.role != role.id) {
        r.name = Some(NameField {
            role: role.id,
            text: role.name.clone(),
            synced: role.name.clone(),
        });
        r.name_errors = FormErrors::default();
    }
    let refused = r.name_errors.field("name").is_some();
    let field = r.name.as_mut().expect("set above");
    // A rename elsewhere (or our own coming back) reaches an untouched
    // field; a refused name stays for its error (`syncRoleName`).
    if field.synced != role.name && !refused {
        if field.text == field.synced || field.text.trim() == role.name {
            field.text = role.name.clone();
        }
        field.synced = role.name.clone();
    }
    let mut text = field.text.clone();
    let focus = r.focus_name == Some(role.id);
    let id = ("role-name", role.id);
    let out = controls::column(ui, ui.available_width().min(320.0), |ui| {
        TextField::new(id, &mut text)
            .label(texts::roles_name_label())
            .hint(Some(texts::roles_name_hint()))
            .char_limit(ROLE_NAME_MAX)
            .error(r.name_errors.field("name"))
            .autofocus(focus)
            .disabled(locked)
            .show(ui)
    });
    if out.response.changed() {
        r.name_errors.clear_field("name");
    }
    if let Some(f) = r.name.as_mut() {
        f.text = text.clone();
    }
    if focus && out.response.has_focus() {
        // The new role's name is selected, ready to be typed over.
        let fid = crate::widgets::field::field_id(id);
        if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), fid) {
            let end = egui::text::CCursor::new(text.chars().count());
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    end,
                )));
            state.store(ui.ctx(), fid);
        }
        r.focus_name = None;
    }
    if !locked && (out.submitted || out.response.lost_focus()) {
        let name = text.trim();
        if name != role.name {
            let others: Vec<&str> = detail
                .roles
                .iter()
                .filter(|x| x.id != role.id)
                .map(|x| x.name.as_str())
                .collect();
            match validate_role_name(name, &others) {
                Some(code) => r
                    .name_errors
                    .set_fields(vec![("name", field_message("name", code))]),
                None => {
                    r.reset_line();
                    let seq = r.next();
                    r.track(app, server, Write::Rename(role.id, seq));
                    app.client.update_role(
                        server,
                        role.id,
                        RolePatch {
                            name: Some(name.to_owned()),
                            ..RolePatch::default()
                        },
                        seq,
                    );
                }
            }
        }
    }
    r.name_errors.focus = None;
    ui.add_space(16.0);

    // "Farbe": six swatches as a radio group.
    group_label(ui, texts::roles_color_label());
    let current = r.color(role);
    if let Some(color) = swatches(ui, role.id, current, locked)
        && color != current
    {
        write_color(app, r, server, role.id, color, Some(current));
    }
    ui.add_space(16.0);

    // "In der Mitgliederliste getrennt anzeigen" (GEL-321): `.roles-hoist`,
    // one switch row between two hairlines.
    let top = ui.cursor().min;
    crate::widgets::rule_h(
        ui.painter(),
        Theme::of(ui.ctx()).c.border,
        top.x..=top.x + ui.available_width(),
        top.y,
    );
    ui.add_space(1.0);
    let hoist = r.hoist(role);
    if permission_row(
        ui,
        (role.id, "hoist"),
        texts::roles_hoist_label(),
        texts::roles_hoist_hint(),
        hoist,
        locked,
        None,
    ) {
        write_hoist(app, r, server, role.id, !hoist, Some(hoist));
    }
    ui.add_space(16.0);

    // `role` holds the flags ahead of the server already.
    let flags = role.permissions.clone();
    let base = &detail.server.member_permissions;
    // A locked role's panel says why once, above; its switches are off.
    let lock = |p| {
        if locked {
            None
        } else {
            switch_lock(actor, Choice::Role(role.id), p, detail)
        }
    };
    if let Some(flag) = switches(
        ui,
        role.id,
        |p| flags.contains(&p),
        |p| base.contains(&p),
        lock,
        locked,
    ) {
        let flip = Flip {
            target: Choice::Role(role.id),
            flag,
            on: !flags.contains(&flag),
        };
        request(ui.ctx(), app, r, (actor, detail), in_voice, flip, true);
    }
}

/// The members of `detail` who hold `role`, in the detail's order.
fn shown_holders(detail: &ServerDetail, role: Uuid) -> Vec<&Member> {
    detail
        .members
        .iter()
        .filter(|m| m.role_ids.contains(&role))
        .collect()
}

/// Whom "Mitglieder hinzufügen" offers for `role`: members who do not
/// hold it, never the owner, whose name holds `query`.
fn candidates<'a>(detail: &'a ServerDetail, role: Uuid, query: &str) -> Vec<&'a Member> {
    detail
        .members
        .iter()
        .filter(|m| m.role != Role::Owner && !m.role_ids.contains(&role) && matches(&m.name, query))
        .collect()
}

/// One member chosen or let go in "Mitglieder hinzufügen": at most
/// [`ADD_MAX`] at once.
fn toggle_chosen(chosen: &[Uuid], id: Uuid) -> Vec<Uuid> {
    if chosen.contains(&id) {
        chosen.iter().copied().filter(|x| *x != id).collect()
    } else if chosen.len() < ADD_MAX {
        chosen.iter().copied().chain([id]).collect()
    } else {
        chosen.to_vec()
    }
}

/// A muted note, read out as well.
fn note(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, note: &str) {
    let theme = Theme::of(ui.ctx());
    let w = ui.available_width();
    let at = controls::paragraph(ui, note, text::META, theme.c.muted, w);
    ui.interact(at, Id::unique(("gelabber-role-note", id)), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, note));
}

/// The custom role's "Mitglieder" (GEL-88): who holds it, each with a
/// remove button, and "Mitglieder hinzufügen". A role ranked too high is
/// off whole (the panel's note above says why); one carrying a flag the
/// actor lacks cannot be given; a remove that would take the actor's own
/// `manage_server` is off.
fn members_tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    role: &ServerRole,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let server = detail.server.id;
    let add_locked = add_lock(actor, role, detail);
    let open = r.adding.as_ref().is_some_and(|a| a.role == role.id);
    let button = ui.add(
        Button::new(texts::roles_members_add())
            .small()
            .variant(ButtonVariant::Outline)
            .icon(Icon::Plus)
            .disabled(add_locked.is_some()),
    );
    if button.clicked() && add_locked.is_none() {
        r.adding = (!open).then(|| Adding {
            role: role.id,
            ..Adding::default()
        });
    }
    if add_locked == Some(Lock::NotHeld) {
        ui.add_space(8.0);
        note(ui, ("add", role.id), Lock::NotHeld.note());
    }
    ui.add_space(16.0);
    let holders = shown_holders(detail, role.id);
    if holders.is_empty() {
        note(ui, ("empty", role.id), texts::roles_members_empty());
    } else {
        let top = ui.cursor().min;
        let width = ui.available_width();
        crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
        ui.add_space(1.0);
        let mut removed = None;
        for m in holders {
            let lock = remove_lock(actor, role, m.user_id, detail);
            if holder_row(ui, app, m, lock) {
                removed = Some(m.user_id);
            }
        }
        if let Some(user) = removed {
            r.change_holders(app, server, role.id, Vec::new(), vec![user]);
        }
    }
    if add_locked.is_some() || !r.adding.as_ref().is_some_and(|a| a.role == role.id) {
        return;
    }
    let mut adding = r.adding.take().expect("open");
    let shown = Popover::new(("role-add-members", role.id), button.rect)
        .min_width(280.0)
        .padding(12.0)
        .show(ui.ctx(), |ui| add_list(ui, app, detail, &mut adding));
    match shown {
        // Esc or a press outside.
        None => {}
        Some(true) => r.change_holders(app, server, role.id, adding.chosen, Vec::new()),
        Some(false) => r.adding = Some(adding),
    }
}

/// A holder in the role's Mitglieder: 48 high, avatar, name and the
/// remove button, a hairline under it. True when the button was clicked.
fn holder_row(ui: &mut Ui, app: &AppCtx, member: &Member, lock: Option<Lock>) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
    let mid = rect.center().y;
    let av = Rect::from_min_size(pos2(rect.left(), mid - 16.0), vec2(32.0, 32.0));
    Avatar::new(&member.name)
        .image(member.avatar_url.as_deref(), app.images)
        .paint(ui, av);
    let label = texts::roles_members_remove(&member.name);
    let br = Rect::from_min_size(pos2(rect.right() - 32.0, mid - 16.0), vec2(32.0, 32.0));
    let mut button = IconButton::new(Icon::Close, &label)
        .size(32.0)
        .icon_size(16.0)
        .disabled(lock.is_some())
        .at(br);
    if let Some(lock) = lock {
        button = button.title(lock.note());
    }
    let clicked = ui.add(button).clicked() && lock.is_none();
    let nb = Block::single(ui, &member.name, text::UI, c.text);
    let left = av.right() + 12.0;
    let clip = Rect::from_min_max(
        pos2(left, rect.top()),
        pos2((br.left() - 12.0).max(left), rect.bottom()),
    );
    nb.paint(
        &ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())),
        pos2(left, mid - nb.height() / 2.0),
    );
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), rect.bottom() - 1.0);
    clicked
}

/// "Mitglieder hinzufügen": the search, a checkbox row per member it
/// offers (at most [`ADD_MAX`] chosen), and "Hinzufügen" with the count.
/// True when that was pressed with someone chosen.
fn add_list(ui: &mut Ui, app: &AppCtx, detail: &ServerDetail, adding: &mut Adding) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let width = ui.available_width();
    let name = texts::roles_members_search();
    let out = TextField::new(("role-add-search", adding.role), &mut adding.query)
        .name(name)
        .placeholder(name)
        .show(ui);
    crate::widgets::popover::autofocus(&out.response);
    ui.add_space(6.0);
    let offered = candidates(detail, adding.role, &adding.query);
    if offered.is_empty() {
        let b = Block::wrapped(
            ui,
            texts::roles_members_none_found(),
            text::META,
            c.muted,
            width - 8.0,
        );
        let (er, _) = ui.allocate_exact_size(vec2(width, b.height() + 8.0), Sense::hover());
        b.paint(ui.painter(), pos2(er.left() + 4.0, er.top() + 4.0));
    }
    let full = adding.chosen.len() >= ADD_MAX;
    let mut toggled = None;
    egui::ScrollArea::vertical()
        .id_salt(("role-add-list", adding.role))
        .max_height(8.0 * 36.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for m in offered {
                let mut on = adding.chosen.contains(&m.user_id);
                let off = full && !on;
                let (row, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
                let response = ui.interact(
                    row,
                    Id::unique(("gelabber-role-add-row", m.user_id)),
                    if off { Sense::hover() } else { Sense::click() },
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, !off, on, &m.name)
                });
                let mid = row.center().y;
                let check =
                    Rect::from_min_size(pos2(row.left() + 4.0, mid - 8.0), vec2(16.0, 16.0));
                controls::place(ui, UiBuilder::new().max_rect(check), |ui| {
                    ui.add(Checkbox::new(&mut on).size(16.0).decorative().disabled(off))
                });
                let av =
                    Rect::from_min_size(pos2(check.right() + 12.0, mid - 12.0), vec2(24.0, 24.0));
                Avatar::new(&m.name)
                    .image(m.avatar_url.as_deref(), app.images)
                    .size(crate::widgets::AvatarSize::Px(24))
                    .paint(ui, av);
                let nb = Block::single(ui, &m.name, text::BODY, c.text);
                let x = av.right() + 10.0;
                let clip =
                    Rect::from_min_max(pos2(x, row.top()), pos2(row.right() - 4.0, row.bottom()));
                nb.paint(
                    &ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())),
                    pos2(x, mid - nb.height() / 2.0),
                );
                if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                    crate::widgets::focus_ring(ui.painter(), row, theme.radius.sm, &theme);
                }
                if response.hovered() && !off {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() && !off {
                    toggled = Some(m.user_id);
                }
            }
        });
    if let Some(id) = toggled {
        adding.chosen = toggle_chosen(&adding.chosen, id);
    }
    if full {
        ui.add_space(6.0);
        note(ui, ("limit", adding.role), texts::roles_members_limit());
    }
    // `.role-picker__divider`: margin 8 0 8.
    ui.add_space(8.0);
    let y = ui.cursor().min.y;
    crate::widgets::rule_h(ui.painter(), c.border, row_x(ui, width), y);
    ui.add_space(1.0 + 8.0);
    let count = adding.chosen.len();
    let label = if count == 0 {
        texts::roles_members_confirm().to_owned()
    } else {
        texts::roles_members_confirm_count(count)
    };
    ui.add(
        Button::new(&label)
            .small()
            .primary()
            .fill()
            .disabled(count == 0),
    )
    .clicked()
        && count > 0
}

/// The six swatches (`.role-swatch`): 26px, 10 apart; the chosen one gets
/// a ring, `disabled` ones are faded. Returns the one clicked.
fn swatches(ui: &mut Ui, role: Uuid, current: RoleColor, disabled: bool) -> Option<RoleColor> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let mut picked = None;
    for (i, color) in RoleColor::ALL.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(row.left() + i as f32 * 36.0, row.top()),
            vec2(26.0, 26.0),
        );
        let name = color_name(color);
        let checked = color == current;
        let response = ui
            .interact(
                rect,
                Id::unique(("gelabber-role-swatch", role, i)),
                if disabled {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            )
            .on_hover_text(name);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, !disabled, checked, name)
        });
        let painter = ui.painter();
        let center = rect.center();
        let fill = role_color(color);
        painter.circle_filled(
            center,
            13.0,
            if disabled {
                fill.gamma_multiply(0.5)
            } else {
                fill
            },
        );
        painter.circle_stroke(center, 12.5, Stroke::new(1.0, c.border));
        if checked {
            // `0 0 0 2px bg, 0 0 0 4px text`.
            painter.circle_stroke(center, 14.0, Stroke::new(2.0, c.bg));
            painter.circle_stroke(center, 16.0, Stroke::new(2.0, c.text));
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            painter.circle_stroke(center, 19.0, Stroke::new(2.0, c.focus));
        }
        if response.hovered() && !disabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() && !disabled {
            picked = Some(color);
        }
    }
    picked
}

/// "Rechte": the nine switches in canonical order. A flag `inherited`
/// shows on and fixed with "über „Alle Mitglieder“"; a `lock`ed one is
/// fixed with its reason. Returns the flag flipped.
fn switches(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    checked: impl Fn(Permission) -> bool,
    inherited: impl Fn(Permission) -> bool,
    lock: impl Fn(Permission) -> Option<Lock>,
    disabled: bool,
) -> Option<Permission> {
    let theme = Theme::of(ui.ctx());
    group_label(ui, texts::roles_permissions_label());
    let top = ui.cursor().min;
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        top.x..=top.x + ui.available_width(),
        top.y,
    );
    ui.add_space(1.0);
    let note = texts::roles_inherited(role_texts::base());
    let mut flipped = None;
    for (i, (flag, label, hint)) in PERMISSIONS.into_iter().enumerate() {
        let fixed = inherited(flag);
        let on = fixed || checked(flag);
        let lock = if fixed { None } else { lock(flag) };
        let note = if fixed {
            Some(note.as_str())
        } else {
            lock.map(Lock::note)
        };
        if permission_row(
            ui,
            (id, i),
            label(),
            hint(),
            on,
            disabled || fixed || lock.is_some(),
            note,
        ) {
            flipped = Some(flag);
        }
    }
    flipped
}

/// `.roles-permission`: label and hint, the note, the switch; 42 high at
/// least, 4px above and below, a hairline under it. The row toggles.
fn permission_row(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    hint: &str,
    on: bool,
    disabled: bool,
    note: Option<&str>,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let note_block = note.map(|n| Block::single(ui, n, text::META, c.muted));
    let note_w = note_block.as_ref().map_or(0.0, |b| b.width() + 12.0);
    let text_w = (width - 38.0 - 12.0 - note_w).max(40.0);
    let lb = Block::wrapped(ui, label, text::UI, c.text, text_w);
    let hb = Block::wrapped(ui, hint, text::META, c.muted, text_w);
    let content_h = lb.height() + 2.0 + hb.height();
    let height = (content_h + 8.0).max(42.0) + 1.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let row_id = Id::unique(("gelabber-role-permission", id));
    let response = ui.interact(
        rect,
        row_id,
        if disabled {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, !disabled, on, label));
    let painter = ui.painter();
    let inner_mid = rect.top() + (height - 1.0) / 2.0;
    let text_top = inner_mid - content_h / 2.0;
    lb.paint(painter, pos2(rect.left(), text_top));
    hb.paint(painter, pos2(rect.left(), text_top + lb.height() + 2.0));
    if let (Some(b), Some(note)) = (&note_block, note) {
        let at = pos2(
            rect.right() - 38.0 - 12.0 - b.width(),
            inner_mid - b.height() / 2.0,
        );
        b.paint(painter, at);
        // Read out as well: why the switch is fixed.
        ui.interact(
            Rect::from_min_size(at, vec2(b.width(), b.height())),
            row_id.with("note"),
            Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, note));
    }
    crate::widgets::rule_h(painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    let sw = Rect::from_min_size(
        pos2(rect.right() - 38.0, inner_mid - 11.0),
        vec2(38.0, 22.0),
    );
    let mut value = on;
    let switch = controls::place(ui, UiBuilder::new().max_rect(sw).id_salt(row_id), |ui| {
        ui.add(Switch::new(&mut value).disabled(disabled))
    });
    switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, !disabled, on, label));
    if response.hovered() && !disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    !disabled && (response.clicked() || switch.changed())
}

// --------------------------------------------------------- member rows

/// `.role-chip`'s width: 8, the dot, 6, the name, 10.
pub(crate) fn chip_width(ui: &Ui, name: &str) -> f32 {
    8.0 + 10.0 + 6.0 + Block::single(ui, name, text::META, Color32::WHITE).width() + 10.0
}

/// `.role-chip`: 24 high, round, the surface fill; dot and name.
pub(crate) fn chip(ui: &Ui, rect: Rect, name: &str, color: RoleColor) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    painter.rect_filled(rect, corner(12.0), theme.c.surface);
    dot(
        painter,
        pos2(rect.left() + 13.0, rect.center().y),
        role_color(color),
        &theme,
    );
    let b = Block::single(ui, name, text::META, theme.c.text);
    b.paint(
        painter,
        pos2(rect.left() + 24.0, rect.center().y - b.height() / 2.0),
    );
}

/// What the picker asks the page to do.
pub(crate) enum Picked {
    Nothing,
    /// "Rollen verwalten": jump to the Rollen section.
    Manage,
}

/// The dashed "+" of a member row at `rect` (24px) and, while open, its
/// checklist of the custom roles. A checkbox saves at once and the list
/// stays open.
pub(super) fn picker(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    detail: &ServerDetail,
    member: &Member,
    rect: Rect,
) -> Picked {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let label = texts::members_roles_for(&member.name);
    let open = r.picker == Some(member.user_id);
    let response = ui
        .interact(
            rect,
            Id::unique(("gelabber-role-picker", member.user_id)),
            Sense::click(),
        )
        .on_hover_text(&label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let hovered = response.hovered();
    let painter = ui.painter();
    let center = rect.center();
    if hovered {
        painter.circle_filled(center, 12.0, c.hover);
    }
    if open {
        painter.circle_stroke(center, 11.5, Stroke::new(1.0, c.accent));
    } else {
        // `1px dashed var(--lr-border-strong)`.
        let points: Vec<Pos2> = (0..=48)
            .map(|i| {
                let a = i as f32 / 48.0 * std::f32::consts::TAU;
                center + vec2(a.cos(), a.sin()) * 11.5
            })
            .collect();
        painter.extend(egui::Shape::dashed_line(
            &points,
            Stroke::new(1.0, c.border_strong),
            3.0,
            3.0,
        ));
    }
    icons::paint(
        painter,
        Icon::Plus,
        center - vec2(7.0, 7.0),
        14.0,
        if open || hovered { c.text } else { c.muted },
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, rect, 12.0, &theme);
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        r.toggle_picker(member.user_id);
    }
    picker_popover(ui, app, r, detail, member, rect)
}

/// The checklist of `member`'s roles while their picker is open, anchored
/// at `anchor`: under the member row's "+", or under the profile's "Rollen
/// bearbeiten" (GEL-88).
pub(crate) fn picker_popover(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    detail: &ServerDetail,
    member: &Member,
    anchor: Rect,
) -> Picked {
    if r.picker != Some(member.user_id) {
        return Picked::Nothing;
    }
    let label = texts::members_roles_for(&member.name);
    let actor = crate::screens::settings::me(app).map_or(Uuid::nil(), |u| u.id);
    let rows = picker_rows(actor, member.user_id, &r.shown(detail));
    let held = r.member_ids(member);
    let colors: Vec<RoleColor> = rows.iter().map(|x| r.color(&x.role)).collect();
    let mut query = std::mem::take(&mut r.picker_query);
    let shown = Popover::new(("role-picker", member.user_id), anchor)
        .align_end()
        .min_width(232.0)
        .padding(12.0)
        .show(ui.ctx(), |ui| {
            picker_list(ui, &label, &rows, &colors, &mut query)
        });
    r.picker_query = query;
    let server = detail.server.id;
    match shown {
        None => {
            r.toggle_picker(member.user_id);
            Picked::Nothing
        }
        Some(Choose::Role(id)) => {
            let next = toggle_role(&held, id);
            r.members.insert(member.user_id, Ahead::new(next.clone()));
            let seq = r.next();
            r.track(app, server, Write::Member(member.user_id, seq));
            app.client
                .set_member_roles(server, member.user_id, next, seq);
            Picked::Nothing
        }
        Some(Choose::Manage) => {
            r.toggle_picker(member.user_id);
            Picked::Manage
        }
        Some(Choose::Nothing) => Picked::Nothing,
    }
}

enum Choose {
    Nothing,
    Role(Uuid),
    Manage,
}

/// From how many roles on the picker has a search (GEL-88).
const SEARCH_FROM: usize = 8;

/// Whether `name` holds the search `query`, ignoring case; an empty one
/// holds everything.
fn matches(name: &str, query: &str) -> bool {
    name.to_lowercase().contains(&query.trim().to_lowercase())
}

/// `.role-picker`: the title, from [`SEARCH_FROM`] roles on a search, a
/// checkbox row per role the actor may give or the member holds (or "Noch
/// keine Rollen.", or "Keine Rolle gefunden." for a search), a divider and
/// "Rollen verwalten". A held role the actor may not take away stays
/// checked and off.
fn picker_list(
    ui: &mut Ui,
    title: &str,
    rows: &[PickerRow],
    colors: &[RoleColor],
    query: &mut String,
) -> Choose {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let width = ui.available_width();
    let mut chosen = Choose::Nothing;
    // `.role-picker__title`: padding 4 4 6, meta 600.
    let tb = Block::single(ui, title, text::META.weight(600.0), c.text);
    let (tr, _) = ui.allocate_exact_size(vec2(width, 4.0 + tb.height() + 6.0), Sense::hover());
    tb.paint(ui.painter(), pos2(tr.left() + 4.0, tr.top() + 4.0));
    if rows.len() >= SEARCH_FROM {
        let name = texts::members_search_roles();
        let out = TextField::new("role-picker-search", query)
            .name(name)
            .placeholder(name)
            .show(ui);
        crate::widgets::popover::autofocus(&out.response);
        ui.add_space(6.0);
    } else {
        query.clear();
    }
    let listed: Vec<(&PickerRow, &RoleColor)> = rows
        .iter()
        .zip(colors)
        .filter(|(row, _)| matches(&row.role.name, query))
        .collect();
    if listed.is_empty() {
        let empty = if rows.is_empty() {
            texts::members_no_roles()
        } else {
            texts::members_no_role_found()
        };
        let b = Block::wrapped(ui, empty, text::META, c.muted, width - 8.0);
        let (er, _) = ui.allocate_exact_size(vec2(width, b.height() + 8.0), Sense::hover());
        b.paint(ui.painter(), pos2(er.left() + 4.0, er.top() + 4.0));
        // Read out, as the web's `<p>`.
        ui.interact(er, Id::unique("gelabber-role-picker-empty"), Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, empty));
    }
    for (entry, color) in listed {
        let PickerRow { role, held, locked } = entry;
        let (row, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let response = ui.interact(
            row,
            Id::unique(("gelabber-role-picker-row", role.id)),
            if *locked {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let mut on = *held;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, !locked, on, &role.name)
        });
        let mid = row.center().y;
        let check = Rect::from_min_size(pos2(row.left() + 4.0, mid - 8.0), vec2(16.0, 16.0));
        controls::place(ui, UiBuilder::new().max_rect(check), |ui| {
            ui.add(
                Checkbox::new(&mut on)
                    .size(16.0)
                    .decorative()
                    .disabled(*locked),
            )
        });
        let painter = ui.painter();
        dot(
            painter,
            pos2(check.right() + 12.0 + 5.0, mid),
            role_color(*color),
            &theme,
        );
        let nb = Block::single(ui, &role.name, text::BODY, c.text);
        let x = check.right() + 12.0 + 10.0 + 10.0;
        let clip = Rect::from_min_max(pos2(x, row.top()), pos2(row.right() - 4.0, row.bottom()));
        nb.paint(
            &painter.with_clip_rect(clip.intersect(painter.clip_rect())),
            pos2(x, mid - nb.height() / 2.0),
        );
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(painter, row, theme.radius.sm, &theme);
        }
        if response.hovered() && !locked {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() && !locked {
            chosen = Choose::Role(role.id);
        }
    }
    // `.role-picker__divider`: margin 8 0 4.
    ui.add_space(8.0);
    let y = ui.cursor().min.y;
    crate::widgets::rule_h(ui.painter(), c.border, row_x(ui, width), y);
    ui.add_space(1.0 + 4.0);
    let (mr, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let manage = ui.interact(
        mr,
        Id::unique("gelabber-role-picker-manage"),
        Sense::click(),
    );
    let label = texts::members_manage_roles();
    manage.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let mb = Block::single(
        ui,
        label,
        text::META,
        if manage.hovered() { c.text } else { c.muted },
    );
    mb.paint(
        ui.painter(),
        pos2(mr.left() + 4.0, mr.center().y - mb.height() / 2.0),
    );
    if manage.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), mr, theme.radius.sm, &theme);
    }
    if manage.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if manage.clicked() {
        chosen = Choose::Manage;
    }
    chosen
}

fn row_x(ui: &Ui, width: f32) -> std::ops::RangeInclusive<f32> {
    let x = ui.cursor().min.x;
    x..=x + width
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One frame of the settings page: its questions' answers, then the
    /// panel's poll.
    fn page(ui: &Ui, app: &mut AppCtx, r: &mut Roles, detail: &ServerDetail) {
        confirm_answers(ui, app, r, detail);
        poll(ui, app, r, detail);
    }

    /// The panel's bookkeeping without HTTP: the test settles the client's
    /// ops of the writes in the order it chooses, and the panel's poll
    /// takes them, as it does every frame (GEL-408).
    struct Panel {
        ctx: egui::Context,
        client: gelabber_client::Client,
        call: gelabber_call::Call,
        images: crate::images::Images,
        nav: crate::app::Nav,
        session: crate::app::Session,
        toasts: crate::toasts::Toasts,
        r: Roles,
        detail: ServerDetail,
    }

    impl Panel {
        fn new() -> Self {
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

        fn role(&self) -> Uuid {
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
            self.r.colors.insert(id, Ahead::new(color));
            let write = Write::Color(id, self.r.next());
            self.r.writes.push(write.clone());
            write
        }

        /// A hoist write of Moderation, on its way (GEL-321).
        fn hoist(&mut self, value: bool) -> Write {
            let id = self.role();
            self.r.hoists.insert(id, Ahead::new(value));
            let write = Write::Hoist(id, self.r.next());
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
        fn with_kai_and_mia(mut self, mia: &[Uuid]) -> Self {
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

    /// Whom "Mitglieder hinzufügen" offers, its search, its limit of 50,
    /// and the picker's search (GEL-88).
    #[test]
    fn adding_offers_members_without_the_role_and_never_the_owner() {
        let p = Panel::new();
        let role = p.role();
        let p = p.with_kai_and_mia(&[role]);
        let names = |query: &str| -> Vec<String> {
            candidates(&p.detail, role, query)
                .into_iter()
                .map(|m| m.name.clone())
                .collect()
        };
        // Lena owns the server; Mia holds the role.
        assert_eq!(names(""), ["Kai"]);
        assert_eq!(names(" KA "), ["Kai"]);
        assert!(names("x").is_empty());
        let other: Uuid = crate::app::testkit::STAMMGAESTE.parse().unwrap();
        assert_eq!(candidates(&p.detail, other, "").len(), 2, "Kai and Mia");

        let many: Vec<Uuid> = (0..ADD_MAX as u128).map(Uuid::from_u128).collect();
        let more = Uuid::from_u128(1000);
        assert_eq!(toggle_chosen(&many, more), many, "no 51st");
        assert_eq!(toggle_chosen(&many, many[0]).len(), ADD_MAX - 1);
        assert_eq!(toggle_chosen(&many[1..], more).len(), ADD_MAX);

        assert!(matches("Stammgäste", "STAMM"));
        assert!(matches("Stammgäste", "gäs"));
        assert!(matches("Stammgäste", ""));
        assert!(!matches("Stammgäste", "mod"));
    }

    /// A write's op key was never used before, also by a panel opened
    /// again: no earlier answer can be read as its own, and nothing needs
    /// clearing first (which raced with the write, GEL-408).
    #[test]
    fn write_numbers_are_unique_for_the_process() {
        let (mut first, mut again) = (Roles::default(), Roles::default());
        let numbers = [first.next(), first.next(), again.next(), again.next()];
        let mut unique = numbers.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), numbers.len(), "{numbers:?}");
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
                p.r.colors.contains_key(&p.role()),
                "the colour stays: colour first {colour_first}"
            );
        }
    }

    /// "In der Mitgliederliste getrennt anzeigen" (GEL-321) shows its new
    /// state at once, says "Gespeichert" once the server takes it, and goes
    /// back to the server's state when refused.
    #[test]
    fn a_hoist_shows_at_once_and_goes_back_when_refused() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut p = Panel::new();
        let role = p.detail.role(p.role()).unwrap().clone();
        assert!(!role.hoist);
        let taken = p.hoist(true);
        assert!(p.r.hoist(&role), "ahead of the server");
        p.answer(&taken, true);
        assert_eq!(p.status(), Some(common::saved()));

        let mut p = Panel::new();
        let refused = p.hoist(true);
        p.answer(&refused, false);
        assert_eq!(p.status(), Some(common::not_saved()));
        assert!(!p.r.hoist(&role), "back to the server's state");
        assert_eq!(p.refusal_toasts(), 1);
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

    fn role(id: u128, name: &str, color: RoleColor, position: i32) -> ServerRole {
        ServerRole {
            id: Uuid::from_u128(id),
            server_id: Uuid::nil(),
            name: name.into(),
            color,
            permissions: Vec::new(),
            position,
            hoist: false,
            created_at: chrono::DateTime::from_timestamp(0, 0).unwrap(),
        }
    }

    /// The cases of servers/roles.test.ts for the editor's helpers.
    #[test]
    fn role_helpers_follow_the_web() {
        let roles = vec![
            role(2, "Stammgäste", RoleColor::Green, 1),
            role(1, "Moderation", RoleColor::Blue, 0),
        ];
        let ordered: Vec<String> = in_order(&roles, &HashSet::new())
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(ordered, ["Moderation", "Stammgäste"]);
        assert_eq!(
            in_order(&roles, &HashSet::from([Uuid::from_u128(1)])).len(),
            1
        );
        assert_eq!(next_color(&roles), RoleColor::Amber);
        assert_eq!(next_color(&[]), RoleColor::Amber);
        let all: Vec<ServerRole> = RoleColor::ALL
            .into_iter()
            .enumerate()
            .map(|(i, c)| role(i as u128 + 10, c.name(), c, i as i32))
            .collect();
        assert_eq!(next_color(&all), RoleColor::Amber);
        assert_eq!(next_color(&all[..2]), RoleColor::Green);
        assert_eq!(next_name(&roles, "Neue Rolle"), "Neue Rolle");
        let taken = vec![
            role(3, "neue rolle", RoleColor::Amber, 2),
            role(4, "Neue Rolle 2", RoleColor::Amber, 3),
        ];
        assert_eq!(next_name(&taken, "Neue Rolle"), "Neue Rolle 3");
        assert_eq!(
            default_choice(&in_order(&roles, &HashSet::new())),
            Choice::Role(Uuid::from_u128(1))
        );
        assert_eq!(default_choice(&[]), Choice::Base);
        assert_eq!(
            toggle_permission(&[Permission::GoLive], Permission::ManageServer),
            [Permission::ManageServer, Permission::GoLive]
        );
        assert_eq!(
            toggle_permission(
                &[Permission::ManageServer, Permission::GoLive],
                Permission::GoLive
            ),
            [Permission::ManageServer]
        );
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert_eq!(toggle_role(&[a], b), [a, b]);
        assert_eq!(toggle_role(&[a, b], a), [b]);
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
    fn undo_sends_the_switch_the_colour_and_the_hoist_back() {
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
            write_color(
                app,
                r,
                detail.server.id,
                id,
                RoleColor::Green,
                Some(RoleColor::Blue),
            );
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
                serde_json::json!({"color": "green"}),
                serde_json::json!({"color": "blue"})
            ]
        );

        p.frame(|_, app, r, detail| {
            write_hoist(app, r, detail.server.id, id, true, Some(false));
        });
        p.settled();
        assert_eq!(action(&p).as_deref(), Some(texts::roles_undo()));
        press_undo(&mut p);
        p.settled();
        assert_eq!(action(&p), None);
        let hoists: Vec<serde_json::Value> = sent(&log, &path).into_iter().skip(4).collect();
        assert_eq!(
            hoists,
            [
                serde_json::json!({"hoist": true}),
                serde_json::json!({"hoist": false})
            ]
        );
    }
}
