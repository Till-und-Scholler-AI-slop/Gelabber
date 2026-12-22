//! Server settings, v0.10 roles (#516; web pages/ServerRoles.tsx,
//! serverRoles.css, servers/roles.ts): the "Rollen" editor (the list and
//! the chosen role's panel), and the role chips and picker on a member
//! row. Every change saves at once and shows ahead of the server's answer,
//! as the web's optimistic writes do. A role's Mitglieder tab gives it to
//! several members, or takes it from one, in one write (GEL-88).

mod list;
mod members;
mod panel;
mod picker;
mod reach;
mod switches;
mod writes;

use std::collections::{BTreeMap, HashMap, HashSet};

use egui::{Color32, Painter, Pos2, Rect, Stroke, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{Member, Permission, RoleColor, RolePatch, ServerDetail, ServerRole};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::rules::{FormErrors, ROLE_NAME_MAX, ROLES_MAX};
use crate::screens::settings::controls::{self, Status};
use crate::theme::Theme;
use list::side_list;
pub(crate) use members::removable_row;
pub(crate) use panel::swatches;
use panel::{base_panel, custom_panel, owner_panel};
pub(super) use picker::picker;
pub(crate) use picker::{
    Picked, RoleRow, chip, chip_line, chip_lines, chip_lines_height, chip_width, matches,
    picker_popover,
};
pub(super) use writes::confirm_answers;
pub(crate) use writes::poll;
use writes::undo;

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
    /// "Neue Rolle" or "Rolle duplizieren", with the name it sent.
    Create(String),
    /// A role's permissions; each write sends the whole list.
    Permissions(Uuid, u64),
    /// A role's look: its colour, gradient and icon, sent together.
    Look(Uuid, u64),
    /// One of a role's switches, sent alone.
    Toggle(Uuid, Toggle, u64),
    Rename(Uuid, u64),
    /// A role's description (GEL-163).
    Describe(Uuid, u64),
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
            | Self::Look(id, seq)
            | Self::Toggle(id, _, seq)
            | Self::Rename(id, seq)
            | Self::Describe(id, seq) => format!("role:{id}:{seq}"),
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
            | Self::Look(_, seq)
            | Self::Toggle(_, _, seq)
            | Self::Rename(_, seq)
            | Self::Describe(_, seq)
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
            | (Self::Look(a, _), Self::Look(b, _))
            | (Self::Rename(a, _), Self::Rename(b, _))
            | (Self::Describe(a, _), Self::Describe(b, _))
            | (Self::Member(a, _), Self::Member(b, _)) => a == b,
            (Self::Toggle(a, x, _), Self::Toggle(b, y, _)) => a == b && x == y,
            (Self::Base(_), Self::Base(_)) | (Self::Order(_), Self::Order(_)) => true,
            _ => false,
        }
    }
}

/// A role's switches that are no permission, each sent alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Toggle {
    /// "In der Mitgliederliste getrennt anzeigen" (GEL-321).
    Hoist,
    /// "Jeder darf diese Rolle erwähnen" (GEL-107).
    Mentionable,
    /// "Mitglieder können diese Rolle selbst wählen" (GEL-163).
    SelfAssignable,
}

impl Toggle {
    /// The server's value.
    fn of(self, role: &ServerRole) -> bool {
        match self {
            Self::Hoist => role.hoist,
            Self::Mentionable => role.mentionable,
            Self::SelfAssignable => role.self_assignable,
        }
    }

    fn patch(self, on: bool) -> RolePatch {
        match self {
            Self::Hoist => RolePatch {
                hoist: Some(on),
                ..RolePatch::default()
            },
            Self::Mentionable => RolePatch {
                mentionable: Some(on),
                ..RolePatch::default()
            },
            Self::SelfAssignable => RolePatch {
                self_assignable: Some(on),
                ..RolePatch::default()
            },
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

/// What "Rückgängig" puts back: a switch, or a role's look before.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Undo {
    Flip(Flip),
    Look(Uuid, Look),
    Toggle(Uuid, Toggle, bool),
}

/// The server takes a role's gradient and icon (GEL-82; remove in v0.30).
fn name_styles(app: &AppCtx) -> bool {
    gelabber_client::version::name_styles(app.client.http().server_version().as_deref())
}

/// The server has roles that members pick (GEL-163; remove in v0.31).
fn self_assignable_roles(app: &AppCtx) -> bool {
    gelabber_client::version::self_assignable_roles(app.client.http().server_version().as_deref())
}

/// How a role's holders' names look (GEL-82): its colour, the gradient's
/// second colour and its icon.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Look {
    color: RoleColor,
    color2: Option<RoleColor>,
    icon: Option<String>,
}

impl Look {
    fn of(role: &ServerRole) -> Self {
        Self {
            color: role.color,
            color2: role.color2,
            icon: role.icon.clone(),
        }
    }

    /// With `color` as the first colour: a gradient that would end in it,
    /// or any gradient of "Keine Farbe", goes (the server's rule).
    fn with_color(self, color: RoleColor) -> Self {
        let color2 = self
            .color2
            .filter(|c| *c != color && color != RoleColor::NoColor);
        Self {
            color,
            color2,
            ..self
        }
    }

    /// The patch that sends it whole: a server before v0.29 takes the
    /// colour alone (remove in v0.30).
    fn patch(&self, styles: bool) -> RolePatch {
        let clearable = |v: Option<&str>| Some(v.unwrap_or_default().to_owned());
        RolePatch {
            color: Some(self.color),
            color2: styles
                .then(|| clearable(self.color2.map(RoleColor::name)))
                .flatten(),
            icon: styles.then(|| clearable(self.icon.as_deref())).flatten(),
            ..RolePatch::default()
        }
    }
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

/// A text field of the chosen role, its name or its description: what is
/// typed and the value it last took over from the server (web
/// `RoleNameField`).
struct TypedField {
    role: Uuid,
    text: String,
    synced: String,
}

impl TypedField {
    fn new(role: Uuid, value: &str) -> Self {
        Self {
            role,
            text: value.to_owned(),
            synced: value.to_owned(),
        }
    }

    /// A change elsewhere, or our own coming back, reaches an untouched
    /// field; a `refused` text stays for its error (web `syncRoleName`).
    fn sync(&mut self, value: &str, refused: bool) {
        if self.synced != value && !refused {
            if self.text == self.synced || self.text.trim() == value {
                self.text = value.to_owned();
            }
            self.synced = value.to_owned();
        }
    }
}

#[derive(Default)]
pub(crate) struct Roles {
    chosen: Option<Choice>,
    name: Option<TypedField>,
    name_errors: FormErrors,
    description: Option<TypedField>,
    description_errors: FormErrors,
    /// The panel's `InlineStatus`.
    pub(super) status: Status,
    /// The new role whose name field takes the focus.
    focus_name: Option<Uuid>,
    writes: Vec<Write>,
    permissions: HashMap<Uuid, Ahead<Vec<Permission>>>,
    looks: HashMap<Uuid, Ahead<Look>>,
    toggles: HashMap<(Uuid, Toggle), Ahead<bool>>,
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
    /// The role list's filter, from [`FILTER_FROM`] roles on (GEL-323).
    filter: String,
    tab: Tab,
    adding: Option<Adding>,
    /// The switch waiting for its question's answer, and whether its
    /// success offers "Rückgängig".
    asked: Option<(Flip, bool)>,
    /// The write whose success offers "Rückgängig", and what that puts
    /// back; the status line's button reaches it while it shows.
    undo: Option<(Write, Undo)>,
    /// "Symbol wählen" while its picker is open, by role (GEL-82).
    icon_picker: Option<(Uuid, crate::screens::chat::emoji::PickerState)>,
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

/// From how many custom roles on the list has a filter (GEL-323).
const FILTER_FROM: usize = 10;

/// What the role list filters by: nothing below [`FILTER_FROM`] roles or
/// for a blank query.
fn list_filter(count: usize, query: &str) -> Option<&str> {
    let query = query.trim();
    (count >= FILTER_FROM && !query.is_empty()).then_some(query)
}

/// Whether "Neue Rolle" and "Rolle duplizieren" may make a role: none on
/// its way, and fewer than [`ROLES_MAX`] (the API's limit).
fn may_create(r: &Roles, detail: &ServerDetail) -> bool {
    !r.writes.iter().any(|w| matches!(w, Write::Create(_))) && detail.roles.len() < ROLES_MAX
}

/// The colour for a new role: the first of the palette that no role uses,
/// else amber.
fn next_color(roles: &[ServerRole]) -> RoleColor {
    RoleColor::PALETTE
        .into_iter()
        .find(|c| !roles.iter().any(|r| r.color == *c))
        .unwrap_or(RoleColor::Amber)
}

/// The copy's name for "Rolle duplizieren": "{name} (Kopie)", the name cut
/// so the whole fits [`ROLE_NAME_MAX`], then numbered like [`next_name`]
/// while a role has it, again within the limit.
fn duplicate_name(roles: &[ServerRole], name: &str) -> String {
    let taken: HashSet<String> = roles.iter().map(|r| r.name.to_lowercase()).collect();
    (1..)
        .map(|n| {
            let named = |cut: &str| {
                let copy = texts::roles_duplicate_name(cut);
                if n == 1 { copy } else { format!("{copy} {n}") }
            };
            let mut cut: Vec<char> = name.chars().collect();
            loop {
                let candidate = named(cut.iter().collect::<String>().trim_end());
                if candidate.chars().count() <= ROLE_NAME_MAX || cut.is_empty() {
                    return candidate;
                }
                cut.pop();
            }
        })
        .find(|candidate| !taken.contains(&candidate.to_lowercase()))
        .unwrap_or_default()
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
        RoleColor::Red => texts::roles_color_name_red(),
        RoleColor::Yellow => texts::roles_color_name_yellow(),
        RoleColor::Lime => texts::roles_color_name_lime(),
        RoleColor::Teal => texts::roles_color_name_teal(),
        RoleColor::Indigo => texts::roles_color_name_indigo(),
        RoleColor::Fuchsia => texts::roles_color_name_fuchsia(),
        RoleColor::NoColor => texts::roles_color_none(),
    }
}

/// `RoleDot`: 10px, with a 1px inset ring in `border` so it shows on
/// light themes; nothing for a role without a colour.
pub(crate) fn dot(painter: &Painter, center: Pos2, fill: Option<Color32>, theme: &Theme) {
    let Some(fill) = fill else { return };
    painter.circle_filled(center, 5.0, fill);
    painter.circle_stroke(center, 4.5, Stroke::new(1.0, theme.c.border));
}

impl Roles {
    /// Chooses `role` (`None`: "Alle Mitglieder") on its settings, as the
    /// end of a preview of it does (GEL-110).
    pub(crate) fn choose(&mut self, role: Option<Uuid>) {
        self.chosen = Some(role.map_or(Choice::Base, Choice::Role));
        self.tab = Tab::Settings;
        self.adding = None;
    }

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
                role.self_assignable = self.toggle(&role, Toggle::SelfAssignable);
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

    /// The role's look, ahead of the server.
    fn look(&self, role: &ServerRole) -> Look {
        self.looks
            .get(&role.id)
            .map_or_else(|| Look::of(role), |a| a.value.clone())
    }

    /// The role's colour, ahead of the server.
    fn color(&self, role: &ServerRole) -> RoleColor {
        self.looks
            .get(&role.id)
            .map_or(role.color, |a| a.value.color)
    }

    /// The role's switch `toggle`, ahead of the server.
    fn toggle(&self, role: &ServerRole, toggle: Toggle) -> bool {
        self.toggles
            .get(&(role.id, toggle))
            .map_or(toggle.of(role), |a| a.value)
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

/// A member's custom roles in position order, as their row shows them.
pub(crate) fn held(r: &Roles, detail: &ServerDetail, member: &Member) -> Vec<(String, RoleColor)> {
    let ids = r.member_ids(member);
    r.ordered(&detail.roles)
        .into_iter()
        .filter(|role| ids.contains(&role.id))
        .map(|role| (role.name.clone(), r.color(&role)))
        .collect()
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

#[cfg(test)]
mod tests {
    use super::picker::matches;
    use super::*;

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

    fn role(id: u128, name: &str, color: RoleColor, position: i32) -> ServerRole {
        ServerRole {
            id: Uuid::from_u128(id),
            server_id: Uuid::nil(),
            name: name.into(),
            color,
            color2: None,
            icon: None,
            permissions: Vec::new(),
            position,
            hoist: false,
            mentionable: false,
            self_assignable: false,
            description: None,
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
        let all: Vec<ServerRole> = RoleColor::PALETTE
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

    /// GEL-323: "Neue Rolle" hands out the twelve colours in order and
    /// never "Keine Farbe".
    #[test]
    fn new_roles_take_the_twelve_colours_in_order() {
        let used = |colors: &[RoleColor]| -> Vec<ServerRole> {
            colors
                .iter()
                .enumerate()
                .map(|(i, c)| role(i as u128 + 10, c.name(), *c, i as i32))
                .collect()
        };
        assert_eq!(next_color(&used(&RoleColor::PALETTE[..6])), RoleColor::Red);
        let eleven = used(&RoleColor::ALL[..11]);
        assert_eq!(next_color(&eleven), RoleColor::Fuchsia);
        let without_fuchsia: Vec<RoleColor> = RoleColor::ALL
            .into_iter()
            .filter(|c| *c != RoleColor::Fuchsia)
            .collect();
        assert_eq!(next_color(&used(&without_fuchsia)), RoleColor::Fuchsia);
        assert_eq!(
            next_color(&used(&RoleColor::ALL)),
            RoleColor::Amber,
            "all twelve used, and never none"
        );
    }

    /// GEL-323: the copy is "{name} (Kopie)" in at most 32 characters, the
    /// original name cut and its trailing space dropped, then numbered
    /// while a role has it.
    #[test]
    fn a_copy_is_named_after_its_role() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let roles = vec![role(1, "Moderation", RoleColor::Blue, 0)];
        assert_eq!(duplicate_name(&roles, "Moderation"), "Moderation (Kopie)");
        let taken = vec![
            role(1, "Moderation", RoleColor::Blue, 0),
            role(2, "moderation (kopie)", RoleColor::Blue, 1),
            role(3, "Moderation (Kopie) 2", RoleColor::Blue, 2),
        ];
        assert_eq!(duplicate_name(&taken, "Moderation"), "Moderation (Kopie) 3");

        let long = "Spieleabend am Freitag und Samstag";
        let copy = duplicate_name(&roles, long);
        assert_eq!(copy, "Spieleabend am Freitag u (Kopie)");
        assert_eq!(copy.chars().count(), ROLE_NAME_MAX);
        let copies = vec![role(4, &copy, RoleColor::Amber, 3)];
        assert_eq!(
            duplicate_name(&copies, long),
            "Spieleabend am Freitag (Kopie) 2"
        );
        assert_eq!(
            duplicate_name(&roles, "Spieleabend am Freitag, Samstag"),
            "Spieleabend am Freitag, (Kopie)",
            "the cut's trailing space goes"
        );

        let full = "Ääääääääääääääääääääääääääääääää";
        assert_eq!(full.chars().count(), ROLE_NAME_MAX);
        let copy = duplicate_name(&[], full);
        assert_eq!(copy.chars().count(), ROLE_NAME_MAX);
        assert!(copy.ends_with("ä (Kopie)"));

        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(duplicate_name(&roles, "Moderation"), "Moderation (copy)");
    }

    /// GEL-323: the role list filters from ten custom roles on, by name,
    /// ignoring case and accents; a blank query filters nothing.
    #[test]
    fn the_role_list_filters_from_ten_roles_on() {
        assert_eq!(list_filter(9, "mod"), None);
        assert_eq!(list_filter(10, " mod "), Some("mod"));
        assert_eq!(list_filter(10, "   "), None);
        assert!(matches("Stammgäste", "GASTE"));
        assert!(matches("Gaeste", "gae"));
        assert!(matches("Café", "cafe"));
        assert!(!matches("Moderation", "gast"));
    }
}
