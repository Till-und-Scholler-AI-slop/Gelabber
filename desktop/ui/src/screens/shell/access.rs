//! Who sees a channel and who talks in it (v0.10 roles, #516; GEL-92;
//! GEL-99; web servers/roles.ts, servers/channelRequest.ts): the table of
//! roles and members on "Zugriff" of the channel and category dialogs, the
//! lock on a limited channel, and who may see one.

use egui::{Color32, Id, Painter, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    Category, CategoryPatch, Channel, ChannelLists, Member, Permission, Role, ServerDetail,
    ServerRole,
};
use gelabber_i18n::{roles as role_texts, server_settings as settings_texts, servers};
use uuid::Uuid;

use super::common::{line, paint_mid};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::server_settings::roles::{dot, matches};
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{Avatar, Button, Checkbox, Link, Popover, TextField, eased};

/// Whom one of a channel's lists is limited to: its roles and, for who
/// sees it, single members (GEL-99). Both empty leaves the owner and the
/// administrators ("Nur Inhaber", "Nur Administratoren").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub roles: Vec<Uuid>,
    pub members: Vec<Uuid>,
}

/// One of a channel's lists as its field edits it (`AccessSelection`):
/// `None` is everyone (the list's first row), `Some` limits it.
pub type Selection = Option<Access>;

/// Which of a channel's lists a field edits: who sees it
/// ("Zugriff"), or of those who writes in a text channel ("Schreiben") or
/// speaks in a voice channel ("Sprechen", GEL-92). A category has
/// "Zugriff" and, for both kinds of channel, "Schreiben und Sprechen"
/// (`Talk`, GEL-95). The lists work alike, the last three are the same
/// list; only a channel's "Zugriff" holds single members.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    See,
    Write,
    Speak,
    Talk,
}

impl List {
    /// Who writes or speaks in a channel of this kind.
    pub fn talk(voice: bool) -> Self {
        if voice { Self::Speak } else { Self::Write }
    }

    /// `accessOf`: the channel's list as the field edits it.
    pub fn of(self, channel: &Channel) -> Selection {
        match self {
            Self::See => channel.limited.then(|| Access {
                roles: channel.role_ids.clone(),
                members: channel.member_ids.clone(),
            }),
            Self::Write | Self::Speak | Self::Talk => channel.send_limited.then(|| Access {
                roles: channel.send_role_ids.clone(),
                members: Vec::new(),
            }),
        }
    }

    /// The category's list as the field edits it, and what a new channel
    /// in it starts with (GEL-95); never with single members.
    pub fn of_category(self, category: &Category) -> Selection {
        let (limited, roles) = match self {
            Self::See => (category.limited, &category.role_ids),
            Self::Write | Self::Speak | Self::Talk => {
                (category.send_limited, &category.send_role_ids)
            }
        };
        limited.then(|| Access {
            roles: roles.clone(),
            members: Vec::new(),
        })
    }

    /// The head of its column in the table.
    fn column(self) -> &'static str {
        match self {
            Self::See => servers::access_sees(),
            Self::Write => servers::access_writes(),
            Self::Speak => servers::access_speaks(),
            Self::Talk => servers::access_talks(),
        }
    }

    /// The first row, `None`: nobody held back.
    fn everyone(self) -> &'static str {
        match self {
            Self::See => role_texts::base(),
            Self::Write | Self::Speak | Self::Talk => servers::channel_send_everyone(),
        }
    }

    /// What a list limited to nobody reads: who is left.
    fn none_left(self) -> &'static str {
        match self {
            Self::See => role_texts::owner_only(),
            Self::Write | Self::Speak | Self::Talk => servers::channel_send_admins_only(),
        }
    }
}

/// The list with `role` added or taken away; an open one stays open.
/// Without its last role it stays limited (to its members, or to nobody).
pub fn toggle(selection: &Selection, role: Uuid) -> Selection {
    selection.clone().map(|mut held| {
        if held.roles.contains(&role) {
            held.roles.retain(|r| *r != role);
        } else {
            held.roles.push(role);
        }
        held
    })
}

/// The list opened to everyone, or limited to nobody yet.
pub fn open_to_all(open: bool) -> Selection {
    (!open).then(Access::default)
}

/// A single member added to a limited list; nothing while it is open.
pub fn add_member(selection: &Selection, user: Uuid) -> Selection {
    selection.clone().map(|mut access| {
        if !access.members.contains(&user) {
            access.members.push(user);
        }
        access
    })
}

/// A single member taken off the list; the list stays limited.
pub fn remove_member(selection: &Selection, user: Uuid) -> Selection {
    selection.clone().map(|mut access| {
        access.members.retain(|m| *m != user);
        access
    })
}

/// Whether two selections allow the same people (`sameAccess`).
pub fn same(a: &Selection, b: &Selection) -> bool {
    let same_set = |a: &[Uuid], b: &[Uuid]| a.len() == b.len() && b.iter().all(|id| a.contains(id));
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same_set(&a.roles, &b.roles) && same_set(&a.members, &b.members),
        _ => false,
    }
}

/// The custom roles by position.
fn in_order(roles: &[ServerRole]) -> Vec<&ServerRole> {
    let mut list: Vec<&ServerRole> = roles.iter().collect();
    list.sort_by(|a, b| a.position.cmp(&b.position).then(a.id.cmp(&b.id)));
    list
}

/// What the field reads (`accessSummary`): everyone ("Alle Mitglieder"),
/// the role names by position and then the single members' names, or who
/// is left ("Nur Inhaber"). Roles deleted and members gone are not named.
pub fn summary(
    list: List,
    selection: &Selection,
    roles: &[ServerRole],
    members: &[Member],
) -> String {
    let Some(held) = selection else {
        return list.everyone().to_owned();
    };
    let names = names(held, roles, members);
    if names.is_empty() {
        list.none_left().to_owned()
    } else {
        names.join(", ")
    }
}

/// Whom a limited list names: its roles by position, then its single
/// members; roles deleted and members gone are left out.
pub fn names<'a>(held: &Access, roles: &'a [ServerRole], members: &'a [Member]) -> Vec<&'a str> {
    in_order(roles)
        .into_iter()
        .filter(|r| held.roles.contains(&r.id))
        .map(|r| r.name.as_str())
        .chain(
            held.members
                .iter()
                .filter_map(|id| members.iter().find(|m| m.user_id == *id))
                .map(|m| m.name.as_str()),
        )
        .collect()
}

/// One of the dialog's lists: what it opened with and what it holds now.
/// A new channel or category has no `initial`: its lists go as shown,
/// which start as its category's (GEL-95).
#[derive(Clone, Copy, Debug)]
pub struct Edit<'a> {
    pub initial: Option<&'a Selection>,
    pub value: &'a Selection,
}

/// The selection without the roles deleted and the members gone since
/// the dialog opened.
fn live(selection: &Selection, detail: &ServerDetail) -> Selection {
    selection.as_ref().map(|access| Access {
        roles: access
            .roles
            .iter()
            .copied()
            .filter(|id| detail.role(*id).is_some())
            .collect(),
        members: access
            .members
            .iter()
            .copied()
            .filter(|id| detail.members.iter().any(|m| m.user_id == *id))
            .collect(),
    })
}

/// The list to send, or `None` while it did not change (compared as sets,
/// without what is gone). Without `initial` it is always sent.
fn changed(edit: Edit, detail: &ServerDetail) -> Option<Selection> {
    let value = live(edit.value, detail);
    match edit.initial {
        Some(initial) if same(&live(initial, detail), &value) => None,
        _ => Some(value),
    }
}

/// What the dialog sends for its lists (`channelRequest`): a list only
/// when it changed (a new channel's always), then all its fields, so an owner-only channel never
/// opens by an unasked `role_ids: []`. Roles deleted and members gone
/// since the dialog opened drop out; the flag stays, so a list whose
/// choices are all gone stays limited.
pub fn request(see: Edit, talk: Edit, detail: &ServerDetail) -> ChannelLists {
    let mut out = ChannelLists::default();
    if let Some(see) = changed(see, detail) {
        out.limited = Some(see.is_some());
        let access = see.unwrap_or_default();
        out.role_ids = Some(access.roles);
        out.member_ids = Some(access.members);
    }
    if let Some(talk) = changed(talk, detail) {
        out.send_limited = Some(talk.is_some());
        out.send_role_ids = Some(talk.unwrap_or_default().roles);
    }
    out
}

/// What the category dialog sends for its lists (`categoryRequest`,
/// GEL-95): as [`request`] for a channel's, without single members.
pub fn category_request(see: Edit, talk: Edit, detail: &ServerDetail) -> CategoryPatch {
    let mut out = CategoryPatch::default();
    if let Some(see) = changed(see, detail) {
        out.limited = Some(see.is_some());
        out.role_ids = Some(see.unwrap_or_default().roles);
    }
    if let Some(talk) = changed(talk, detail) {
        out.send_limited = Some(talk.is_some());
        out.send_role_ids = Some(talk.unwrap_or_default().roles);
    }
    out
}

/// The channels of `category` in `detail` (those the user sees) that the
/// form's `access` and `talk` would change (GEL-95): what "Auch auf {n}
/// Kanäle übertragen" applies to. A channel with single members differs,
/// as applying drops them (GEL-99); roles deleted since do not count.
pub fn differing<'a>(
    detail: &'a ServerDetail,
    category: Uuid,
    access: &Selection,
    talk: &Selection,
) -> Vec<&'a Channel> {
    let (access, talk) = (live(access, detail), live(talk, detail));
    detail
        .channels
        .iter()
        .filter(|c| c.category_id == Some(category))
        .filter(|c| {
            !same(&live(&List::See.of(c), detail), &access)
                || !same(&live(&List::Talk.of(c), detail), &talk)
        })
        .collect()
}

/// Whether the member is the server's owner.
fn owner(detail: &ServerDetail, member: &Member) -> bool {
    member.role == Role::Owner || member.user_id == detail.server.owner_id
}

/// Whether the member holds a role with `administrator` (GEL-319).
fn administrator(detail: &ServerDetail, member: &Member) -> bool {
    member
        .role_ids
        .iter()
        .filter_map(|id| detail.role(*id))
        .any(|r| r.permissions.contains(&Permission::Administrator))
}

/// Whether the member holds `view_channels` (GEL-103) through "Alle
/// Mitglieder" or one of their roles.
fn views_channels(detail: &ServerDetail, member: &Member) -> bool {
    let has = |flags: &[Permission]| flags.contains(&Permission::ViewChannels);
    has(&detail.server.member_permissions)
        || member
            .role_ids
            .iter()
            .filter_map(|id| detail.role(*id))
            .any(|r| has(&r.permissions))
}

/// Whether the member may see a channel with this access (`seesChannel`,
/// the server's `Membership::sees`): the owner
/// and administrators always; everyone else needs `view_channels`
/// (GEL-103), and then sees an open channel, and a limited one through
/// one of its roles or as one of its single members (GEL-99).
pub fn sees(detail: &ServerDetail, member: &Member, selection: &Selection) -> bool {
    if owner(detail, member) || administrator(detail, member) {
        return true;
    }
    views_channels(detail, member)
        && selection.as_ref().is_none_or(|access| {
            access.roles.iter().any(|id| member.role_ids.contains(id))
                || access.members.contains(&member.user_id)
        })
}

/// Who sees a channel with this access, in the detail's order.
pub fn who_sees<'a>(detail: &'a ServerDetail, selection: &Selection) -> Vec<&'a Member> {
    detail
        .members
        .iter()
        .filter(|m| sees(detail, m, selection))
        .collect()
}

/// Who sees the channel: the `@…` suggestions offer them, the member list
/// shows them (`membersWhoSee`).
pub fn members_who_see<'a>(detail: &'a ServerDetail, channel: &Channel) -> Vec<&'a Member> {
    who_sees(detail, &List::See.of(channel))
}

/// Whom the search of "Einzelne Mitglieder" offers: members whose name
/// holds `query` and who do not see the channel yet but would once added
/// (not the owner, administrators, holders of a chosen role or those
/// added; nor who lacks `view_channels`, GEL-103). Nobody while the
/// channel is open.
pub fn addable<'a>(
    detail: &'a ServerDetail,
    selection: &Selection,
    query: &str,
) -> Vec<&'a Member> {
    if selection.is_none() {
        return Vec::new();
    }
    detail
        .members
        .iter()
        .filter(|m| {
            views_channels(detail, m) && !sees(detail, m, selection) && matches(&m.name, query)
        })
        .collect()
}

/// Whether the channel is limited, from the loaded server.
pub fn is_limited(app: &crate::app::AppCtx, server: Uuid, channel: Uuid) -> bool {
    app.client.with_state(|s| {
        s.detail(server)
            .and_then(|d| d.channels.iter().find(|c| c.id == channel))
            .is_some_and(|c| c.limited)
    })
}

/// The muted 14px lock with its left edge at `x`, centred on `mid`
/// (`.channel-row-lock`, `.lr-channel-title-lock`), named "Nur für
/// bestimmte Rollen" as the web's `role="img"`. Returns its rect.
pub fn lock(ui: &Ui, painter: &Painter, id: Id, x: f32, mid: f32) -> Rect {
    let theme = Theme::of(ui.ctx());
    let rect = Rect::from_min_size(pos2(x, mid - 7.0), Vec2::splat(14.0));
    icons::paint(painter, Icon::Lock, rect.min, 14.0, theme.c.muted);
    let mark = ui.interact(rect, id.with("lock"), Sense::hover());
    crate::widgets::announce(&mark, egui::Role::Image, role_texts::limited_label());
    rect
}

/// How the table of an access list is drawn.
#[derive(Clone, Copy)]
pub struct Table<'a> {
    pub id: Id,
    /// The second column; without it only who sees the channel is asked.
    pub talk: Option<List>,
    /// Members can be added apart from the roles (GEL-99).
    pub people: bool,
    /// Server settings › Rollen, for whom it shows.
    pub roles_href: Option<&'a str>,
}

/// A cell: whether it is checked, and whether that is the user's choice.
#[derive(Clone, Copy)]
struct Cell {
    on: bool,
    fixed: bool,
}

const fn free(on: bool) -> Cell {
    Cell { on, fixed: false }
}

const fn fixed(on: bool) -> Cell {
    Cell { on, fixed: true }
}

/// What stands before a row's name.
enum Lead<'a> {
    Crown,
    Dot(Option<Color32>),
    Person(&'a Member),
}

const ROW: f32 = 40.0;
const BOX: f32 = 20.0;

/// A row per role and member with a box for "sieht" and, where `table` has
/// it, one for "schreibt" or "spricht". What follows from another row (all
/// see it, the owner always does) is checked and dimmed. True when the link
/// to the roles was pressed.
pub fn table(
    ui: &mut Ui,
    app: &AppCtx,
    table: Table<'_>,
    detail: &ServerDetail,
    (see, talk): (&mut Selection, &mut Selection),
    query: &mut String,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let mut to_roles = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let columns: Vec<(List, f32)> = std::iter::once(List::See)
            .chain(table.talk)
            .map(|list| {
                let head = Block::single(ui, list.column(), text::META, c.muted).width();
                (list, head.max(BOX) + space::S4)
            })
            .collect();
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let mut right = head.right();
        for (list, width) in columns.iter().rev() {
            let block = Block::single(ui, list.column(), text::META, c.muted);
            let x = right - width / 2.0 - block.width() / 2.0;
            paint_mid(ui.painter(), &block, x, head.center().y);
            right -= width;
        }
        crate::widgets::rule_h(ui.painter(), c.border, head.x_range(), head.bottom() - 1.0);

        let row = |ui: &mut Ui, id: Id, lead: Lead, name: &str, cells: [Cell; 2]| {
            table_row(ui, app, id, &lead, name, None, &columns, cells)
        };
        let id = table.id;
        row(
            ui,
            id.with("owner"),
            Lead::Crown,
            role_texts::owner(),
            [fixed(true), fixed(true)],
        );
        let everyone = row(
            ui,
            id.with("everyone"),
            Lead::Dot(Some(c.muted)),
            role_texts::base(),
            [free(see.is_none()), free(talk.is_none())],
        );
        match everyone {
            Some(List::See) => *see = open_to_all(see.is_some()),
            Some(_) => *talk = open_to_all(talk.is_some()),
            None => {}
        }
        for role in in_order(&detail.roles) {
            let always = role.permissions.contains(&Permission::Administrator);
            let cell = |list: &Selection| match list {
                _ if always => fixed(true),
                None => fixed(true),
                Some(held) => free(held.roles.contains(&role.id)),
            };
            // "Everyone" who writes is everyone who sees the channel.
            let cells = match talk {
                None => [cell(see), fixed(cell(see).on)],
                Some(_) => [cell(see), cell(talk)],
            };
            // GEL-163: limiting the channel to such a role keeps nobody out.
            let loose = role.self_assignable && cells[0].on && !cells[0].fixed;
            let note = loose.then(servers::channel_access_self_assignable);
            let flipped = table_row(
                ui,
                app,
                id.with(role.id),
                &Lead::Dot(theme.role_color(role.color)),
                &role.name,
                note,
                &columns,
                cells,
            );
            match flipped {
                Some(List::See) => *see = toggle(see, role.id),
                Some(_) => *talk = toggle(talk, role.id),
                None => {}
            }
        }
        let added: Vec<Uuid> = see.as_ref().map_or_else(Vec::new, |a| a.members.clone());
        for member in added
            .iter()
            .filter_map(|id| detail.members.iter().find(|m| m.user_id == *id))
        {
            // Who talks is a matter of roles alone.
            let talks = talk.as_ref().is_none_or(|held| {
                administrator(detail, member)
                    || held.roles.iter().any(|id| member.role_ids.contains(id))
            });
            let flipped = row(
                ui,
                id.with(member.user_id),
                Lead::Person(member),
                &member.name,
                [free(true), fixed(talks)],
            );
            if flipped.is_some() {
                *see = remove_member(see, member.user_id);
            }
        }
        ui.add_space(space::S3);
        let people = table.people && see.is_some();
        controls::row(ui, space::S3, control::SM, |ui| {
            if people {
                add_member_button(ui, app, id.with("members"), detail, see, query);
            }
            if table.roles_href.is_some() {
                let link = Link::new(settings_texts::members_manage_roles()).style(text::META);
                to_roles = ui.add(link).clicked();
            }
        });
    });
    to_roles
}

/// One row of the [`table`]; the column whose box was flipped. The row
/// itself flips the first.
#[allow(clippy::too_many_arguments)]
fn table_row(
    ui: &mut Ui,
    app: &AppCtx,
    id: Id,
    lead: &Lead<'_>,
    name: &str,
    note: Option<&str>,
    columns: &[(List, f32)],
    cells: [Cell; 2],
) -> Option<List> {
    const LEAD: f32 = 24.0;
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let boxes: f32 = columns.iter().map(|(_, width)| width).sum();
    let text_w = (width - LEAD - space::S2 - boxes).max(0.0);
    let said = note;
    let note = note.map(|note| Block::wrapped(ui, note, text::META, c.muted, text_w));
    let height = ROW + note.as_ref().map_or(0.0, |n| n.height() + space::S1);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let sense = if cells[0].fixed {
        Sense::hover()
    } else {
        Sense::CLICK
    };
    let row = ui.interact(rect, id, sense);
    let shown = rect.expand2(vec2(space::S2, 0.0));
    let none = Color32::TRANSPARENT;
    let over = row.hovered() && !cells[0].fixed;
    let fill = eased(ui.ctx(), id.with("hover"), over, none, c.hover);
    ui.painter()
        .rect_filled(shown, corner(theme.radius.sm), fill);
    if over {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut flipped = row.clicked().then_some(List::See);

    let mid = rect.top() + ROW / 2.0;
    let at = Rect::from_min_size(pos2(rect.left(), mid - LEAD / 2.0), Vec2::splat(LEAD));
    match lead {
        Lead::Crown => icons::paint_centered(ui.painter(), Icon::Crown, at, 14.0, c.warning),
        Lead::Dot(fill) => dot(ui.painter(), at.center(), *fill, &theme),
        Lead::Person(member) => Avatar::new(Some(member.user_id), name)
            .image(member.server_avatar(), app.images)
            .paint(ui, at),
    }
    let x = at.right() + space::S2;
    let block = line(ui, name, text::UI, c.text, text_w);
    paint_mid(ui.painter(), &block, x, mid);
    if let Some(note) = &note {
        note.paint(ui.painter(), pos2(x, mid + block.height() / 2.0));
    }

    let mut left = rect.right() - boxes;
    for ((list, width), cell) in columns.iter().zip(cells) {
        let at = Rect::from_center_size(pos2(left + width / 2.0, mid), Vec2::splat(BOX));
        let label = servers::access_cell(name, list.column());
        let mut on = cell.on;
        let builder = UiBuilder::new().max_rect(at).id_salt(id.with(*list));
        let changed = controls::place(ui, builder, |ui| {
            let check = Checkbox::new(&mut on).label(&label).disabled(cell.fixed);
            let check = ui.add(check);
            if let Some(said) = said.filter(|_| *list == List::See) {
                ui.ctx()
                    .accesskit_node_builder(check.id, |node| node.set_description(said));
            }
            check.changed()
        });
        if changed {
            flipped = Some(*list);
        }
        left += width;
    }
    flipped
}

/// "Mitglied hinzufügen", which opens a search over the server's members;
/// it offers only [`addable`] members. Enter adds the first match. At
/// [`MEMBERS_MAX`] nobody more is added, and a note says so.
fn add_member_button(
    ui: &mut Ui,
    app: &AppCtx,
    id: Id,
    detail: &ServerDetail,
    value: &mut Selection,
    query: &mut String,
) {
    let full = value
        .as_ref()
        .is_some_and(|a| a.members.len() >= MEMBERS_MAX);
    let mut open: bool = !full && ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let button = ui.add(
        Button::new(servers::channel_member_choose())
            .small()
            .icon(Icon::Plus)
            .disabled(full),
    );
    if full {
        let c = Theme::of(ui.ctx()).c;
        let max = servers::channel_members_max(MEMBERS_MAX as u64);
        let b = Block::wrapped(ui, &max, text::META, c.muted, ui.available_width());
        crate::widgets::announce(&text::show(ui, &b), egui::Role::Label, &max);
    }
    if button.clicked() {
        open = !open;
    }
    if open {
        let chosen = Popover::new(id, button.rect)
            .min_width(280.0)
            .max_width(280.0)
            .padding(12.0)
            .show(ui.ctx(), |ui| {
                member_search(ui, app, id, detail, value, query)
            });
        match chosen {
            None => open = false,
            Some(Some(user)) => {
                *value = add_member(value, user);
                query.clear();
            }
            Some(None) => {}
        }
    }
    if !open {
        query.clear();
    }
    ui.data_mut(|d| d.insert_temp(id, open));
}

/// "4 Personen sehen den Kanal"; who they are is its tooltip.
pub fn seen_count(ui: &mut Ui, detail: &ServerDetail, value: &Selection) {
    const NAMED: usize = 12;
    let c = Theme::of(ui.ctx()).c;
    let seeing = who_sees(detail, value);
    let said = servers::channel_seen_count(seeing.len() as u64);
    let block = Block::wrapped(ui, &said, text::UI, c.text, ui.available_width());
    let (rect, _) = ui.allocate_exact_size(block.size(), Sense::hover());
    block.paint(ui.painter(), rect.min);
    let id = Id::unique("gelabber-channel-seen-count");
    let response = ui.interact(rect, id, Sense::hover());
    let mut names: Vec<&str> = seeing.iter().map(|m| m.name.as_str()).collect();
    names.sort_by_cached_key(|name| gelabber_client::store::collation_key(name));
    let mut list = names[..names.len().min(NAMED)].join(", ");
    if names.len() > NAMED {
        list += ", ";
        list += &servers::channel_seen_by_more((names.len() - NAMED) as u64);
    }
    crate::widgets::announce(&response, egui::Role::Label, &said);
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_description(list.clone()));
    response.on_hover_text(list);
}

/// `.channel-members-add`: the search and whom it finds; whom to add.
fn member_search(
    ui: &mut Ui,
    app: &AppCtx,
    id: Id,
    detail: &ServerDetail,
    value: &Selection,
    query: &mut String,
) -> Option<Uuid> {
    let c = Theme::of(ui.ctx()).c;
    ui.spacing_mut().item_spacing.y = 8.0;
    let search = settings_texts::roles_members_search();
    let out = TextField::new(id.with("search"), query)
        .name(search)
        .placeholder(search)
        .show(ui);
    crate::widgets::popover::autofocus(&out.response);
    let offered = addable(detail, value, query);
    let width = ui.available_width();
    if offered.is_empty() {
        let none = servers::channel_members_none();
        let b = Block::wrapped(ui, none, text::META, c.muted, width - 8.0);
        let (rect, response) =
            ui.allocate_exact_size(vec2(width, b.height() + 8.0), Sense::hover());
        b.paint(ui.painter(), rect.min + Vec2::splat(4.0));
        crate::widgets::announce(&response, egui::Role::Label, none);
        return None;
    }
    // Enter in an empty search names nobody.
    let mut chosen = (out.submitted && !query.trim().is_empty()).then(|| offered[0].user_id);
    egui::ScrollArea::vertical()
        .id_salt(id.with("results"))
        .max_height((ui.ctx().content_rect().height() / 2.0).min(320.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for m in offered.iter().take(SHOWN_ROWS) {
                let label = servers::channel_member_add(&m.name);
                let id = id.with(("add", m.user_id));
                if member_row(ui, app, id, width, m, &label).clicked() {
                    chosen = Some(m.user_id);
                }
            }
            more(ui, offered.len());
        });
    chosen
}

/// "und {n} weitere" under a list of `count` cut at [`SHOWN_ROWS`].
fn more(ui: &mut Ui, count: usize) {
    if count <= SHOWN_ROWS {
        return;
    }
    let c = Theme::of(ui.ctx()).c;
    let more = servers::channel_seen_by_more((count - SHOWN_ROWS) as u64);
    let b = Block::wrapped(ui, &more, text::META, c.muted, ui.available_width());
    crate::widgets::announce(&text::show(ui, &b), egui::Role::Label, &more);
}

/// How many single members the server takes for a channel (web
/// `ACCESS_MEMBERS_MAX`).
const MEMBERS_MAX: usize = 200;

/// At most this many rows of a list of members; the rest is counted.
const SHOWN_ROWS: usize = 50;

/// A 40px row of the search's results: avatar 32 and the name, a button
/// called `label`.
fn member_row(
    ui: &mut Ui,
    app: &AppCtx,
    id: Id,
    width: f32,
    member: &Member,
    label: &str,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let (row, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let response = ui.interact(row, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if !ui.is_rect_visible(row) {
        return response;
    }
    if response.hovered() {
        crate::screens::shell::common::fill(ui.painter(), row, theme.radius.sm, c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), row, theme.radius.sm, &theme);
    }
    let mid = row.center().y;
    let av = Rect::from_min_size(pos2(row.left() + 4.0, mid - 16.0), vec2(32.0, 32.0));
    Avatar::new(Some(member.user_id), &member.name)
        .image(member.server_avatar(), app.images)
        .paint(ui, av);
    let x = av.right() + 10.0;
    let block = line(ui, &member.name, text::BODY, c.text, row.right() - 4.0 - x);
    paint_mid(ui.painter(), &block, x, mid);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(id: u128, name: &str, position: i32) -> ServerRole {
        ServerRole {
            id: Uuid::from_u128(id),
            server_id: Uuid::nil(),
            name: name.into(),
            color: gelabber_client::RoleColor::Blue,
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

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// A limited list of these roles and single members.
    fn only(roles: &[u128], members: &[u128]) -> Selection {
        Some(Access {
            roles: roles.iter().map(|n| id(*n)).collect(),
            members: members.iter().map(|n| id(*n)).collect(),
        })
    }

    const LENA: u128 = 100;
    const JONAS: u128 = 101;
    const ADA: u128 = 102;

    /// Wohnzimmer: Lena owns it, Jonas holds Moderation (1), Ada no role;
    /// Stammgäste (2) is second. The channel is limited to
    /// `channel_roles` and `channel_members` when `limited`.
    fn detail(
        channel_roles: &[Uuid],
        channel_members: &[Uuid],
        limited: bool,
    ) -> (ServerDetail, Channel) {
        let mut detail: ServerDetail = serde_json::from_value(serde_json::json!({
            "id": Uuid::nil(), "name": "Wohnzimmer", "owner_id": id(LENA),
            "icon_url": null, "created_at": "2026-01-01T00:00:00Z", "role": "owner",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "blocked": false, "member_permissions": ["view_channels"], "permissions": [],
            "roles": [], "categories": [], "channels": [],
            "members": [
                {"user_id": id(LENA), "name": "Lena", "username": "lena", "deactivated": false, "bot": false,
                 "avatar_url": null,
                 "role_ids": [], "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                 "accent_color": null, "avatar_decoration": null, "role": "owner"},
                {"user_id": id(JONAS), "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                 "avatar_url": null,
                 "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                 "accent_color": null, "avatar_decoration": null, "role": "member",
                 "role_ids": [id(1)]},
                {"user_id": id(ADA), "name": "Ada", "username": "ada", "deactivated": false, "bot": false,
                 "avatar_url": null,
                 "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                 "accent_color": null, "avatar_decoration": null, "role": "member",
                 "role_ids": []},
            ], "emoji": [],
        }))
        .expect("detail");
        detail.roles = vec![role(2, "Stammgäste", 1), role(1, "Moderation", 0)];
        let channel: Channel = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(50), "server_id": Uuid::nil(), "category_id": null,
            "name": "spiele", "kind": "text", "created_at": "2026-01-01T00:00:00Z",
            "limited": limited, "role_ids": channel_roles, "member_ids": channel_members,
        }))
        .expect("channel");
        (detail, channel)
    }

    /// GEL-95: a category's lists read like a channel's, without single
    /// members, and a new channel sends both lists as the dialog shows
    /// them, so an owner-only one stays limited.
    #[test]
    fn a_new_channel_sends_its_lists_as_shown() {
        let (d, _) = detail(&[], &[], false);
        let category: Category = serde_json::from_value(serde_json::json!({
            "id": id(80), "server_id": Uuid::nil(), "name": "Plaudern",
            "created_at": "2026-01-01T00:00:00Z",
            "limited": true, "role_ids": [id(1)],
            "send_limited": true, "send_role_ids": [id(2)],
        }))
        .expect("category");
        assert_eq!(List::See.of_category(&category), only(&[1], &[]));
        assert_eq!(List::Talk.of_category(&category), only(&[2], &[]));
        assert_eq!(
            summary(List::Talk, &None, &d.roles, &d.members),
            "Alle, die den Kanal sehen"
        );

        let new = |see: &Selection, talk: &Selection| {
            request(
                Edit {
                    initial: None,
                    value: see,
                },
                Edit {
                    initial: None,
                    value: talk,
                },
                &d,
            )
        };
        assert_eq!(
            new(&None, &None),
            ChannelLists {
                limited: Some(false),
                role_ids: Some(Vec::new()),
                member_ids: Some(Vec::new()),
                send_limited: Some(false),
                send_role_ids: Some(Vec::new()),
            }
        );
        let owner_only = new(&only(&[9], &[]), &only(&[], &[]));
        assert_eq!(
            (
                owner_only.limited,
                owner_only.role_ids,
                owner_only.send_limited
            ),
            (Some(true), Some(Vec::new()), Some(true)),
            "a deleted role drops out, the list stays limited"
        );
    }

    /// GEL-95 with GEL-99: the category dialog sends a list's flag and
    /// roles only when it changed, "Nur Inhaber" as `limited: true`.
    #[test]
    fn the_category_dialog_sends_a_changed_list_with_its_flag() {
        let (d, _) = detail(&[], &[], false);
        let edit = |initial: &Selection, value: &Selection| {
            category_request(
                Edit {
                    initial: Some(initial),
                    value,
                },
                Edit {
                    initial: Some(&None),
                    value: &None,
                },
                &d,
            )
        };
        assert_eq!(
            edit(&only(&[1], &[]), &only(&[1], &[])),
            CategoryPatch::default()
        );
        assert_eq!(
            edit(&only(&[1], &[]), &only(&[], &[])),
            CategoryPatch {
                limited: Some(true),
                role_ids: Some(Vec::new()),
                ..CategoryPatch::default()
            }
        );
        assert_eq!(
            edit(&only(&[1], &[]), &None),
            CategoryPatch {
                limited: Some(false),
                role_ids: Some(Vec::new()),
                ..CategoryPatch::default()
            }
        );
    }

    /// GEL-95: "Auch auf {n} Kanäle übertragen" offers exactly the channels
    /// of the category whose lists differ from the form's, in either list;
    /// one with single members differs (GEL-99).
    #[test]
    fn only_differing_channels_are_offered() {
        let (mut d, _) = detail(&[], &[], false);
        let channel =
            |n: u128, category: u128, limited: &[Uuid], members: &[Uuid], talk: &[Uuid]| {
                serde_json::from_value::<Channel>(serde_json::json!({
                    "id": id(n), "server_id": Uuid::nil(), "category_id": id(category),
                    "name": format!("k{n}"), "kind": "text", "created_at": "2026-01-01T00:00:00Z",
                    "limited": !limited.is_empty() || !members.is_empty(), "role_ids": limited,
                    "member_ids": members,
                    "send_limited": !talk.is_empty(), "send_role_ids": talk,
                }))
                .expect("channel")
            };
        d.channels = vec![
            channel(1, 80, &[id(1)], &[], &[]),
            channel(2, 80, &[], &[], &[]),
            channel(3, 80, &[id(1)], &[], &[id(2)]),
            channel(5, 80, &[id(1)], &[id(ADA)], &[]),
            // Another category's channel is never offered.
            channel(4, 81, &[], &[], &[]),
        ];
        let ids = |access: Selection, talk: Selection| {
            differing(&d, id(80), &access, &talk)
                .into_iter()
                .map(|c| c.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(None, None), [id(1), id(3), id(5)]);
        assert_eq!(ids(only(&[1], &[]), None), [id(2), id(3), id(5)]);
        assert_eq!(
            ids(only(&[1, 9], &[]), only(&[2], &[])),
            [id(1), id(2), id(5)],
            "a deleted role does not count"
        );
        assert_eq!(differing(&d, id(81), &None, &None).len(), 0);
    }

    /// Unchecking the last role never opens the channel to everyone; only
    /// "Alle Mitglieder" does (GEL-99).
    #[test]
    fn a_box_changes_its_own_list() {
        assert_eq!(open_to_all(true), None);
        assert_eq!(open_to_all(false), only(&[], &[]));
        assert_eq!(toggle(&only(&[1], &[]), id(2)), only(&[1, 2], &[]));
        assert_eq!(toggle(&only(&[1, 2], &[]), id(1)), only(&[2], &[]));
        assert_eq!(toggle(&only(&[1], &[]), id(1)), only(&[], &[]));
        assert_eq!(toggle(&only(&[1], &[ADA]), id(1)), only(&[], &[ADA]));
        // Single members: only into a limited list, once each; removing the
        // last leaves the roles.
        assert_eq!(add_member(&None, id(ADA)), None);
        assert_eq!(add_member(&only(&[1], &[]), id(ADA)), only(&[1], &[ADA]));
        assert_eq!(add_member(&only(&[1], &[ADA]), id(ADA)), only(&[1], &[ADA]));
        assert_eq!(remove_member(&only(&[1], &[ADA]), id(ADA)), only(&[1], &[]));
        assert_eq!(remove_member(&only(&[], &[ADA]), id(ADA)), only(&[], &[]));

        assert!(same(&None, &None));
        assert!(same(&only(&[1, 2], &[]), &only(&[2, 1], &[])));
        assert!(same(&only(&[], &[ADA, JONAS]), &only(&[], &[JONAS, ADA])));
        assert!(!same(&None, &only(&[], &[])));
        assert!(!same(&only(&[1], &[]), &only(&[1, 2], &[])));
        assert!(!same(&only(&[1], &[]), &only(&[1], &[ADA])));
    }

    /// `accessSummary`: roles by position, then the single members; with
    /// neither (or all gone) who is left.
    #[test]
    fn the_summary_names_roles_then_members() {
        let (d, _) = detail(&[], &[], false);
        let summary = |s: &Selection| summary(List::See, s, &d.roles, &d.members);
        assert_eq!(summary(&None), "Alle Mitglieder");
        assert_eq!(summary(&only(&[2, 1], &[])), "Moderation, Stammgäste");
        assert_eq!(
            summary(&only(&[2, 1], &[ADA, JONAS])),
            "Moderation, Stammgäste, Ada, Jonas"
        );
        assert_eq!(summary(&only(&[], &[ADA])), "Ada");
        assert_eq!(summary(&only(&[], &[])), "Nur Inhaber");
        assert_eq!(summary(&only(&[9], &[999])), "Nur Inhaber");
    }

    /// GEL-92: "Schreiben" and "Sprechen" read like "Zugriff", from the
    /// channel's other list; everyone is all who see the channel, and with
    /// no role left only administrators.
    #[test]
    fn the_talk_list_reads_like_access() {
        let (d, mut channel) = detail(&[id(1)], &[id(ADA)], true);
        assert_eq!(List::talk(false), List::Write);
        assert_eq!(List::talk(true), List::Speak);
        assert_eq!(List::Write.of(&channel), None);
        assert_eq!(List::See.of(&channel), only(&[1], &[ADA]));
        channel.send_limited = true;
        channel.send_role_ids = vec![id(2)];
        assert_eq!(List::Speak.of(&channel), only(&[2], &[]));
        for list in [List::Write, List::Speak] {
            let summary = |s: &Selection| summary(list, s, &d.roles, &d.members);
            assert_eq!(summary(&None), "Alle, die den Kanal sehen");
            assert_eq!(summary(&only(&[2, 1], &[])), "Moderation, Stammgäste");
            assert_eq!(summary(&only(&[], &[])), "Nur Administratoren");
        }
    }

    /// servers/channelRequest.ts: what the dialog sends.
    #[test]
    fn the_dialog_sends_a_list_only_when_it_changed() {
        let (d, _) = detail(&[], &[], false);
        let open = None;
        let send = |initial: &Selection, value: &Selection| {
            request(
                Edit {
                    initial: Some(initial),
                    value,
                },
                Edit {
                    initial: Some(&open),
                    value: &open,
                },
                &d,
            )
        };
        let see = |limited: bool, roles: &[u128], members: &[u128]| ChannelLists {
            limited: Some(limited),
            role_ids: Some(roles.iter().map(|n| id(*n)).collect()),
            member_ids: Some(members.iter().map(|n| id(*n)).collect()),
            ..ChannelLists::default()
        };
        // Unchanged: nothing, also for an owner-only channel.
        assert_eq!(send(&None, &None), ChannelLists::default());
        assert_eq!(
            send(&only(&[], &[]), &only(&[], &[])),
            ChannelLists::default()
        );
        assert_eq!(
            send(&only(&[1, 2], &[ADA]), &only(&[2, 1], &[ADA])),
            ChannelLists::default()
        );
        // Opened, limited to nobody, to roles and members: every field.
        assert_eq!(send(&only(&[1], &[]), &None), see(false, &[], &[]));
        assert_eq!(send(&only(&[1], &[]), &only(&[], &[])), see(true, &[], &[]));
        assert_eq!(send(&None, &only(&[1], &[ADA])), see(true, &[1], &[ADA]));
        assert_eq!(
            send(&only(&[1], &[]), &only(&[1], &[ADA])),
            see(true, &[1], &[ADA])
        );
        // A role deleted and a member gone meanwhile drop out; all gone,
        // the channel stays limited.
        assert_eq!(
            send(&None, &only(&[1, 9], &[ADA, 999])),
            see(true, &[1], &[ADA])
        );
        assert_eq!(send(&None, &only(&[9], &[999])), see(true, &[], &[]));
        // A role deleted before the dialog opened is no change.
        assert_eq!(
            send(&only(&[1, 9], &[]), &only(&[1], &[])),
            ChannelLists::default()
        );
        // Who talks: its flag and roles only.
        let talk = request(
            Edit {
                initial: Some(&open),
                value: &open,
            },
            Edit {
                initial: Some(&only(&[1], &[])),
                value: &None,
            },
            &d,
        );
        assert_eq!(
            talk,
            ChannelLists {
                send_limited: Some(false),
                send_role_ids: Some(Vec::new()),
                ..ChannelLists::default()
            }
        );
    }

    /// `seesChannel` and `membersWhoSee`: the `@…` suggestions and the
    /// member list of a limited channel offer only who can read it.
    #[test]
    fn only_who_sees_a_limited_channel_is_offered() {
        let names = |d: &ServerDetail, c: &Channel| {
            members_who_see(d, c)
                .into_iter()
                .map(|m| m.name.clone())
                .collect::<Vec<_>>()
        };
        let (d, c) = detail(&[], &[], false);
        assert_eq!(names(&d, &c), ["Lena", "Jonas", "Ada"]);
        let (d, c) = detail(&[id(1)], &[], true);
        assert_eq!(names(&d, &c), ["Lena", "Jonas"]);
        // "Nur Inhaber": the owner's alone.
        let (d, c) = detail(&[], &[], true);
        assert_eq!(names(&d, &c), ["Lena"]);
        // A single member sees it without a role (GEL-99).
        let (d, c) = detail(&[], &[id(ADA)], true);
        assert_eq!(names(&d, &c), ["Lena", "Ada"]);
        let (d, c) = detail(&[id(1)], &[id(ADA)], true);
        assert_eq!(names(&d, &c), ["Lena", "Jonas", "Ada"]);
        // A role with `administrator` sees every channel (GEL-319).
        let (mut d, c) = detail(&[id(1)], &[], true);
        let mut admin = role(7, "Admins", 2);
        admin.permissions = vec![Permission::Administrator];
        d.roles.push(admin);
        d.members[2].role_ids = vec![id(7)];
        assert_eq!(names(&d, &c), ["Lena", "Jonas", "Ada"]);
    }

    /// GEL-103: without `view_channels` a member sees no channel, an open
    /// one and their single-member access included, and is not offered as
    /// a single member; a role can give it back. The owner and
    /// administrators always see.
    #[test]
    fn without_view_channels_a_member_sees_no_channel() {
        let names = |d: &ServerDetail, c: &Channel| {
            members_who_see(d, c)
                .into_iter()
                .map(|m| m.name.clone())
                .collect::<Vec<_>>()
        };
        let (mut d, open) = detail(&[], &[], false);
        d.server.member_permissions.clear();
        assert_eq!(names(&d, &open), ["Lena"]);
        let (_, single) = detail(&[id(1)], &[id(ADA)], true);
        assert_eq!(names(&d, &single), ["Lena"]);
        assert!(addable(&d, &List::See.of(&single), "").is_empty());
        // Moderation gives it to Jonas.
        d.roles
            .iter_mut()
            .find(|r| r.id == id(1))
            .unwrap()
            .permissions
            .push(Permission::ViewChannels);
        assert_eq!(names(&d, &open), ["Lena", "Jonas"]);
        assert_eq!(names(&d, &single), ["Lena", "Jonas"]);
        // An administrator needs no `view_channels`.
        let mut admin = role(7, "Admins", 2);
        admin.permissions = vec![Permission::Administrator];
        d.roles.push(admin);
        d.members[2].role_ids = vec![id(7)];
        assert_eq!(names(&d, &open), ["Lena", "Jonas", "Ada"]);
    }

    /// "Mitglied hinzufügen" offers only who does not see the channel yet, by
    /// name; the owner and administrators always see it (GEL-99).
    #[test]
    fn the_dialog_offers_who_does_not_see_the_channel() {
        let (mut d, _) = detail(&[], &[], false);
        let names =
            |list: Vec<&Member>| list.into_iter().map(|m| m.name.clone()).collect::<Vec<_>>();
        assert!(addable(&d, &None, "").is_empty(), "nobody while open");
        assert_eq!(names(addable(&d, &only(&[1], &[]), "")), ["Ada"]);
        assert_eq!(names(addable(&d, &only(&[], &[]), " JO ")), ["Jonas"]);
        assert!(addable(&d, &only(&[1], &[ADA]), "").is_empty());
        assert!(addable(&d, &only(&[], &[]), "x").is_empty());

        let mut admin = role(7, "Admins", 2);
        admin.permissions = vec![Permission::Administrator];
        d.roles.push(admin);
        d.members[2].role_ids = vec![id(7)];
        assert_eq!(names(who_sees(&d, &only(&[], &[]))), ["Lena", "Ada"]);
        assert_eq!(names(who_sees(&d, &None)), ["Lena", "Jonas", "Ada"]);
    }
}
