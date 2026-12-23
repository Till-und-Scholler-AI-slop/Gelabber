//! Who sees a channel and who talks in it (v0.10 roles, #516; GEL-92;
//! GEL-99; web servers/roles.ts, servers/channelRequest.ts,
//! components/ChannelAccessField.tsx, channelAccess.css): the "Zugriff"
//! field of the channel dialog with its single members and who sees the
//! channel, its "Schreiben" or "Sprechen", the same lists of a category
//! (GEL-95) without single members, the lock on a limited channel, and who
//! may see one.

use egui::{Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    Category, CategoryPatch, Channel, ChannelLists, Member, Permission, Role, ServerDetail,
    ServerRole,
};
use gelabber_i18n::{roles as role_texts, server_settings as settings_texts, servers};
use uuid::Uuid;

use super::common::{line, paint_mid};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::server_settings::roles::{dot, matches, removable_row};
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner};
use crate::widgets::{Avatar, Button, Checkbox, Link, Popover, TextField};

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

/// A row of the checklist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    /// "Alle Mitglieder", "Alle, die den Kanal sehen".
    Everyone,
    /// "Nur Inhaber", "Nur Administratoren" (GEL-99).
    NoneLeft,
    Role(Uuid),
}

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

    fn label(self) -> &'static str {
        match self {
            Self::See => servers::channel_access_label(),
            Self::Write => servers::channel_write_label(),
            Self::Speak => servers::channel_speak_label(),
            Self::Talk => servers::category_talk_label(),
        }
    }

    /// The hint under the field; a category's "Zugriff" has its own.
    pub fn hint(self) -> &'static str {
        match self {
            Self::See => servers::channel_access_hint(),
            Self::Write => servers::channel_write_hint(),
            Self::Speak => servers::channel_speak_hint(),
            Self::Talk => servers::category_talk_hint(),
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

/// One click in the checklist (`toggleAccess`). "Alle Mitglieder" clears
/// the roles and members; the "Nur Inhaber" row limits the list to nobody;
/// a role is added or taken away. Unchecking the last role leaves the list
/// limited (to its members, or to nobody).
pub fn toggle(selection: &Selection, row: Row) -> Selection {
    match (row, selection) {
        (Row::Everyone, _) => None,
        (Row::NoneLeft, _) => Some(Access::default()),
        (Row::Role(id), None) => Some(Access {
            roles: vec![id],
            members: Vec::new(),
        }),
        (Row::Role(id), Some(held)) => {
            let mut next = held.clone();
            if next.roles.contains(&id) {
                next.roles.retain(|r| *r != id);
            } else {
                next.roles.push(id);
            }
            Some(next)
        }
    }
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

/// How a row of "Sehen den Kanal" is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Owner,
    Administrator,
    Member,
}

/// "Sehen den Kanal": who sees the channel with this access, the owner
/// first, then the administrators, then the rest, each by name.
pub fn seen_by<'a>(detail: &'a ServerDetail, selection: &Selection) -> Vec<(&'a Member, Mark)> {
    let mut list: Vec<(&Member, Mark)> = who_sees(detail, selection)
        .into_iter()
        .map(|m| {
            let mark = if owner(detail, m) {
                Mark::Owner
            } else if administrator(detail, m) {
                Mark::Administrator
            } else {
                Mark::Member
            };
            (m, mark)
        })
        .collect();
    list.sort_by_cached_key(|(m, mark)| (*mark, gelabber_client::store::collation_key(&m.name)));
    list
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

/// "Zugriff", "Schreiben" or "Sprechen": a `FormField` with a trigger
/// drawn like the "Kategorie" select, which opens a checklist of everyone,
/// who is left and the roles, and the hint under it.
/// `roles_href` is Server settings > Rollen for whom it shows. True when
/// that link was pressed.
#[allow(clippy::too_many_arguments)]
pub fn field(
    ui: &mut Ui,
    id: Id,
    list: List,
    hint: &str,
    detail: &ServerDetail,
    roles_href: Option<&str>,
    value: &mut Selection,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut to_roles = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let label = list.label();
        text::label(ui, label, text::UI, c.text);
        let mut open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 37.0), Sense::click());
        let rect = crate::widgets::snap(ui.ctx(), rect);
        let shown = summary(list, value, &detail.roles, &detail.members);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        // `aria-describedby`: the summary, then the hint.
        let described = format!("{shown} {hint}");
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(described));
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            open = !open;
        }
        let painter = ui.painter();
        // The open list holds the focus, so the trigger shows no ring then.
        let focused = response.has_focus() && crate::widgets::keyboard_focus(ui.ctx());
        if focused {
            crate::widgets::focus_ring(painter, rect, theme.radius.sm, &theme);
        }
        painter.rect(
            rect,
            corner(theme.radius.sm),
            c.bg,
            Stroke::new(1.0, if focused { c.focus } else { c.border_strong }),
            StrokeKind::Inside,
        );
        // `.channel-access-trigger`: 12 in, 34 kept for the chevron.
        let block = line(ui, &shown, text::BODY, c.text, rect.width() - 12.0 - 34.0);
        paint_mid(painter, &block, rect.left() + 12.0, rect.center().y);
        icons::paint(
            painter,
            Icon::Chevron,
            pos2(rect.right() - 11.0 - 14.0, rect.center().y - 7.0),
            14.0,
            c.muted,
        );
        let hint = Block::wrapped(ui, hint, text::META, c.muted, ui.available_width());
        text::show(ui, &hint);
        if open {
            let picked = Popover::new(id, rect)
                .match_anchor_width()
                .show(ui.ctx(), |ui| {
                    checklist(ui, list, &detail.roles, roles_href, value)
                });
            match picked {
                None => open = false,
                Some(Some(Pressed::Row(row))) => *value = toggle(value, row),
                Some(Some(Pressed::Roles)) => {
                    open = false;
                    to_roles = true;
                }
                Some(None) => {}
            }
        }
        ui.data_mut(|d| d.insert_temp(id, open));
    });
    to_roles
}

/// What was pressed in the checklist.
enum Pressed {
    Row(Row),
    /// "Rollen legst du in den Servereinstellungen an."
    Roles,
}

/// `.channel-access__list`: a 36px checkbox row for everyone (muted dot),
/// one for who is left ("Nur Inhaber", GEL-99, accent dot), and one per role
/// with its dot; under them where roles are made, a link to Server
/// settings > Rollen for whom it shows (`roles_href`).
fn checklist(
    ui: &mut Ui,
    list: List,
    roles: &[ServerRole],
    roles_href: Option<&str>,
    value: &Selection,
) -> Option<Pressed> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let width = ui.available_width();
    let mut pressed = None;
    let none_left = value
        .as_ref()
        .is_some_and(|v| v.roles.is_empty() && v.members.is_empty());
    let rows = std::iter::once((
        Row::Everyone,
        list.everyone(),
        Some(c.muted),
        value.is_none(),
        false,
    ))
    .chain([(
        Row::NoneLeft,
        list.none_left(),
        Some(c.accent),
        none_left,
        false,
    )])
    .chain(in_order(roles).into_iter().map(|r| {
        (
            Row::Role(r.id),
            r.name.as_str(),
            theme.role_color(r.color),
            value.as_ref().is_some_and(|v| v.roles.contains(&r.id)),
            r.self_assignable,
        )
    }));
    for (row_id, name, fill, on, picked_by_members) in rows {
        // GEL-163: limiting the channel to such a role keeps nobody out.
        let said = servers::channel_access_self_assignable();
        let note_w = width - 4.0 - 20.0 - 12.0 - 20.0 - 4.0;
        let note = picked_by_members.then(|| Block::wrapped(ui, said, text::META, c.muted, note_w));
        let note_h = note.as_ref().map_or(0.0, |n| n.height());
        let (row, _) = ui.allocate_exact_size(vec2(width, 36.0 + note_h), Sense::hover());
        let response = ui.interact(
            row,
            Id::unique(("gelabber-channel-access-row", list, row_id)),
            Sense::click(),
        );
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
        if note.is_some() {
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_description(said));
        }
        let mid = row.top() + 18.0;
        // `padding-inline: 4px`, the 20px box, then a 12 gap.
        let check = Rect::from_min_size(pos2(row.left() + 4.0, mid - 10.0), vec2(20.0, 20.0));
        let mut shown = on;
        controls::place(ui, UiBuilder::new().max_rect(check), |ui| {
            ui.add(Checkbox::new(&mut shown).decorative())
        });
        let painter = ui.painter();
        dot(painter, pos2(check.right() + 12.0 + 5.0, mid), fill, &theme);
        let x = check.right() + 12.0 + 10.0 + 10.0;
        let block = line(ui, name, text::UI, c.text, row.right() - 4.0 - x);
        paint_mid(painter, &block, x, mid);
        if let Some(note) = &note {
            note.paint(painter, pos2(x, row.bottom() - 6.0 - note.height()));
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(painter, row, theme.radius.sm, &theme);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            pressed = Some(Pressed::Row(row_id));
        }
    }
    // `.channel-access__empty`: 4 above, padding 4, meta.
    ui.add_space(4.0 + 4.0);
    let text = servers::channel_access_make_roles();
    match roles_href {
        Some(_) => {
            // As high as its line, not as a control's row.
            ui.spacing_mut().interact_size.y = 0.0;
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                if ui.add(Link::new(text).style(text::META)).clicked() {
                    pressed = Some(Pressed::Roles);
                }
            });
        }
        None => {
            let b = Block::wrapped(ui, text, text::META, c.muted, width - 8.0);
            let (er, _) = ui.allocate_exact_size(vec2(width, b.height()), Sense::hover());
            b.paint(ui.painter(), pos2(er.left() + 4.0, er.top()));
        }
    }
    ui.add_space(4.0);
    pressed
}

/// "Einzelne Mitglieder" (GEL-99), while the channel is limited: the
/// members added apart from the roles, each with its remove button, and
/// "Mitglied hinzufügen", which opens a search over the server's members;
/// it offers only [`addable`] members. Enter adds the first match. At
/// [`MEMBERS_MAX`] nobody more is added, and a note says so.
pub fn single_members(
    ui: &mut Ui,
    app: &AppCtx,
    id: Id,
    detail: &ServerDetail,
    value: &mut Selection,
    query: &mut String,
) {
    let c = Theme::of(ui.ctx()).c;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        text::label(ui, servers::channel_members_label(), text::UI, c.text);
        let added: Vec<&Member> = value
            .as_ref()
            .map(|a| {
                a.members
                    .iter()
                    .filter_map(|id| detail.members.iter().find(|m| m.user_id == *id))
                    .collect()
            })
            .unwrap_or_default();
        let mut removed = None;
        if !added.is_empty() {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for m in &added {
                    if removable_row(ui, app, m, None) {
                        removed = Some(m.user_id);
                    }
                }
            });
        }
        if let Some(user) = removed {
            *value = remove_member(value, user);
        }
        let full = value
            .as_ref()
            .is_some_and(|a| a.members.len() >= MEMBERS_MAX);
        let mut open: bool = !full && ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let button = controls::row(ui, 8.0, control::SM, |ui| {
            let button = ui.add(
                Button::new(servers::channel_member_choose())
                    .small()
                    .icon(Icon::Plus)
                    .disabled(full),
            );
            if full {
                let max = servers::channel_members_max(MEMBERS_MAX as u64);
                let b = Block::wrapped(ui, &max, text::META, c.muted, ui.available_width());
                crate::widgets::announce(&text::show(ui, &b), egui::Role::Label, &max);
            }
            button
        });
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
    });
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
                if member_row(ui, app, id, width, m, None, Some(&label)).clicked() {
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

/// "Sehen den Kanal" with the count (GEL-99): who sees the channel with
/// the dialog's choice, as it changes, the owner marked with the crown and
/// administrators by name; at most [`SHOWN_ROWS`] rows, then "und {n}
/// weitere". Open, and seen by every member, it says "Alle {n} Mitglieder".
pub fn seen_by_list(ui: &mut Ui, app: &AppCtx, id: Id, detail: &ServerDetail, value: &Selection) {
    let c = Theme::of(ui.ctx()).c;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let seeing = seen_by(detail, value);
        let label = servers::channel_seen_by();
        if value.is_none() && seeing.len() == detail.members.len() {
            text::label(ui, label, text::UI, c.text);
            let all = servers::channel_seen_by_all(detail.members.len() as u64);
            let b = Block::wrapped(ui, &all, text::META, c.muted, ui.available_width());
            crate::widgets::announce(&text::show(ui, &b), egui::Role::Label, &all);
            return;
        }
        let count = gelabber_i18n::intl::count(seeing.len() as u64);
        let label = format!("{label} ({count})");
        crate::widgets::announce(
            &text::label(ui, &label, text::UI, c.text),
            egui::Role::Label,
            &label,
        );
        let width = ui.available_width();
        egui::ScrollArea::vertical()
            .id_salt(id.with("rows"))
            .max_height(200.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (m, mark) in seeing.iter().take(SHOWN_ROWS) {
                    let _ = member_row(ui, app, id.with(m.user_id), width, m, Some(*mark), None);
                }
            });
        more(ui, seeing.len());
    });
}

/// A 40px row: avatar 32, the name, and for "Sehen den Kanal" the owner's
/// crown or "Administrator" after it. With `button` it is a button of
/// that name (the search's results), else a label naming the mark.
fn member_row(
    ui: &mut Ui,
    app: &AppCtx,
    id: Id,
    width: f32,
    member: &Member,
    mark: Option<Mark>,
    button: Option<&str>,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let (row, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let sense = if button.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(row, id, sense);
    let name = member.name.as_str();
    match (button, mark) {
        (Some(label), _) => {
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        }
        (None, Some(Mark::Owner)) => response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Label,
                true,
                format!("{name}, {}", role_texts::owner()),
            )
        }),
        (None, Some(Mark::Administrator)) => response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Label,
                true,
                format!("{name}, {}", role_texts::administrator()),
            )
        }),
        (None, _) => {
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name));
        }
    }
    if !ui.is_rect_visible(row) {
        return response;
    }
    if button.is_some() && response.hovered() {
        crate::screens::shell::common::fill(ui.painter(), row, theme.radius.sm, c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), row, theme.radius.sm, &theme);
    }
    let mid = row.center().y;
    let av = Rect::from_min_size(pos2(row.left() + 4.0, mid - 16.0), vec2(32.0, 32.0));
    Avatar::new(Some(member.user_id), name)
        .image(member.server_avatar(), app.images)
        .paint(ui, av);
    let x = av.right() + 10.0;
    let after = match mark {
        Some(Mark::Owner) => Some(None),
        Some(Mark::Administrator) => Some(Some(Block::single(
            ui,
            role_texts::administrator(),
            text::META,
            c.muted,
        ))),
        _ => None,
    };
    let after_w = match &after {
        Some(None) => 4.0 + 14.0,
        Some(Some(b)) => 8.0 + b.width(),
        None => 0.0,
    };
    let block = line(
        ui,
        name,
        text::BODY,
        c.text,
        row.right() - 4.0 - x - after_w,
    );
    paint_mid(ui.painter(), &block, x, mid);
    let end = x + block.width();
    match after {
        // `.member-owner`: 4px gap, the 14px crown.
        Some(None) => icons::paint(
            ui.painter(),
            Icon::Crown,
            pos2(end + 4.0, mid - 7.0),
            14.0,
            c.warning,
        ),
        Some(Some(b)) => paint_mid(ui.painter(), &b, end + 8.0, mid),
        None => {}
    }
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

    /// The cases of servers/roles.test.ts for `toggleAccess` and
    /// `sameAccess`, with GEL-99's "Nur Inhaber" row and single members.
    #[test]
    fn the_checklist_follows_the_web() {
        assert_eq!(toggle(&None, Row::Everyone), None);
        assert_eq!(toggle(&None, Row::Role(id(1))), only(&[1], &[]));
        assert_eq!(
            toggle(&only(&[1], &[]), Row::Role(id(2))),
            only(&[1, 2], &[])
        );
        assert_eq!(
            toggle(&only(&[1, 2], &[]), Row::Role(id(1))),
            only(&[2], &[])
        );
        assert_eq!(toggle(&only(&[1], &[ADA]), Row::Everyone), None);
        // Unchecking the last role never opens the channel: "Nur Inhaber",
        // or the single members.
        assert_eq!(toggle(&only(&[1], &[]), Row::Role(id(1))), only(&[], &[]));
        assert_eq!(
            toggle(&only(&[1], &[ADA]), Row::Role(id(1))),
            only(&[], &[ADA])
        );
        // The "Nur Inhaber" row limits the list to nobody.
        assert_eq!(toggle(&None, Row::NoneLeft), only(&[], &[]));
        assert_eq!(toggle(&only(&[1], &[ADA]), Row::NoneLeft), only(&[], &[]));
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

    /// "Einzelne Mitglieder" offers only who does not see the channel yet,
    /// by name; "Sehen den Kanal" lists the owner, the administrators, then
    /// the rest, each marked (GEL-99).
    #[test]
    fn the_dialog_offers_and_lists_members() {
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
        let seen = |s: &Selection| {
            seen_by(&d, s)
                .into_iter()
                .map(|(m, mark)| (m.name.clone(), mark))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            seen(&only(&[], &[])),
            [
                ("Lena".to_owned(), Mark::Owner),
                ("Ada".to_owned(), Mark::Administrator)
            ]
        );
        assert_eq!(
            seen(&None),
            [
                ("Lena".to_owned(), Mark::Owner),
                ("Ada".to_owned(), Mark::Administrator),
                ("Jonas".to_owned(), Mark::Member)
            ]
        );
    }
}
