//! Channels limited to roles (v0.10 roles, #516; web servers/roles.ts,
//! servers/channelRequest.ts, components/ChannelAccessField.tsx,
//! channelAccess.css): the "Zugriff" field of the channel dialog and its
//! "Schreiben" or "Sprechen" (GEL-92), the same lists of a category
//! (GEL-95), the lock on a limited channel, and who may see one.

use egui::{Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{Category, Channel, Member, Permission, Role, ServerDetail, ServerRole};
use gelabber_i18n::{roles as role_texts, servers};
use uuid::Uuid;

use super::common::{line, paint_mid};
use crate::icons::{self, Icon};
use crate::screens::server_settings::roles::dot;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, role_color};
use crate::widgets::{Checkbox, Popover};

/// One of a channel's role lists as its field edits it (`AccessSelection`):
/// `None` is everyone (the list's first row), a list the roles it is
/// limited to. A limited channel whose roles were all deleted is
/// `Some([])` ("Nur Inhaber", "Nur Administratoren").
pub type Selection = Option<Vec<Uuid>>;

/// Which of a channel's role lists a field edits: who sees it
/// ("Zugriff"), or of those who writes in a text channel ("Schreiben") or
/// speaks in a voice channel ("Sprechen", GEL-92). A category has "Zugriff"
/// and, for both kinds of channel, "Schreiben und Sprechen" (`Talk`,
/// GEL-95). The lists work alike; the last three are the same list.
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
            Self::See => channel.limited.then(|| channel.role_ids.clone()),
            Self::Write | Self::Speak | Self::Talk => {
                channel.send_limited.then(|| channel.send_role_ids.clone())
            }
        }
    }

    /// The category's list as the field edits it, and what a new channel
    /// in it starts with.
    pub fn of_category(self, category: &Category) -> Selection {
        match self {
            Self::See => category.limited.then(|| category.role_ids.clone()),
            Self::Write | Self::Speak | Self::Talk => category
                .send_limited
                .then(|| category.send_role_ids.clone()),
        }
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

    /// What `Some([])` reads: who is left when every role was deleted.
    fn none_left(self) -> &'static str {
        match self {
            Self::See => role_texts::owner_only(),
            Self::Write | Self::Speak | Self::Talk => servers::channel_send_admins_only(),
        }
    }
}

/// One click in the checklist (`toggleAccess`): `None` is the "Alle
/// Mitglieder" row. Choosing it clears the roles; choosing a role clears
/// it; unchecking the last role chooses it again.
pub fn toggle(selection: &Selection, id: Option<Uuid>) -> Selection {
    let id = id?;
    match selection {
        None => Some(vec![id]),
        Some(held) if held.contains(&id) => {
            let rest: Vec<Uuid> = held.iter().copied().filter(|r| *r != id).collect();
            (!rest.is_empty()).then_some(rest)
        }
        Some(held) => Some(held.iter().copied().chain([id]).collect()),
    }
}

/// Whether two selections allow the same people (`sameAccess`).
pub fn same(a: &Selection, b: &Selection) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.len() == b.len() && b.iter().all(|id| a.contains(id)),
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
/// the role names by position, or who is left ("Nur Inhaber").
pub fn summary(list: List, selection: &Selection, roles: &[ServerRole]) -> String {
    let Some(held) = selection else {
        return list.everyone().to_owned();
    };
    let names: Vec<&str> = in_order(roles)
        .into_iter()
        .filter(|r| held.contains(&r.id))
        .map(|r| r.name.as_str())
        .collect();
    if names.is_empty() {
        list.none_left().to_owned()
    } else {
        names.join(", ")
    }
}

/// The `role_ids` the dialog sends (`channelRequest`): `None` while the
/// access did not change (an owner-only channel must not open by an
/// unasked `[]`), `[]` for "Alle Mitglieder", else the roles. Roles deleted
/// since the dialog opened drop out; when all chosen roles are gone the
/// ids go along, so the server refuses rather than the channel opening.
pub fn role_ids(
    initial: &Selection,
    selection: &Selection,
    roles: &[ServerRole],
) -> Option<Vec<Uuid>> {
    let live = |s: &Selection| {
        s.as_ref().map(|ids| {
            ids.iter()
                .copied()
                .filter(|id| roles.iter().any(|r| r.id == *id))
                .collect::<Vec<_>>()
        })
    };
    let (initial_live, access) = (live(initial), live(selection));
    let gone = access.as_ref().is_some_and(Vec::is_empty)
        && selection.as_ref().is_some_and(|s| !s.is_empty())
        && !same(&initial_live, &access);
    if gone {
        return selection.clone();
    }
    if same(&initial_live, &access) {
        return None;
    }
    Some(access.unwrap_or_default())
}

/// What a new channel sends for one list (GEL-95). In a category the list
/// goes along even when it is everyone (`[]`), as the server gives an
/// absent one the category's: the channel gets what the dialog showed.
/// A list with no roles left, which only a category limited to roles all
/// since deleted prefills, stays absent: `[]` would open it, absent copies
/// the category's.
pub fn new_channel_ids(
    in_category: bool,
    selection: &Selection,
    roles: &[ServerRole],
) -> Option<Vec<Uuid>> {
    match selection {
        None if in_category => Some(Vec::new()),
        Some(ids) if ids.is_empty() => None,
        _ => role_ids(&None, selection, roles),
    }
}

/// The channels of `category` in `detail` (those the user sees) that the
/// form's `access` and `talk` would change (GEL-95): what "Auch auf {n}
/// Kanäle übertragen" applies to.
pub fn differing<'a>(
    detail: &'a ServerDetail,
    category: Uuid,
    access: &Selection,
    talk: &Selection,
) -> Vec<&'a Channel> {
    detail
        .channels
        .iter()
        .filter(|c| c.category_id == Some(category))
        .filter(|c| !same(&List::See.of(c), access) || !same(&List::Talk.of(c), talk))
        .collect()
}

/// Whether the member may see the channel (`seesChannel`, the server's
/// `Membership::sees`): the owner and holders of a role with
/// `administrator` (GEL-319) always, everyone an open channel, a limited
/// one needs one of its roles.
pub fn sees(detail: &ServerDetail, member: &Member, channel: &Channel) -> bool {
    let administrator = || {
        member
            .role_ids
            .iter()
            .filter_map(|id| detail.role(*id))
            .any(|r| r.permissions.contains(&Permission::Administrator))
    };
    member.role == Role::Owner
        || member.user_id == detail.server.owner_id
        || !channel.limited
        || channel
            .role_ids
            .iter()
            .any(|id| member.role_ids.contains(id))
        || administrator()
}

/// Who the `@…` suggestions offer in the channel (`membersWhoSee`).
pub fn members_who_see<'a>(detail: &'a ServerDetail, channel: &Channel) -> Vec<&'a Member> {
    detail
        .members
        .iter()
        .filter(|m| sees(detail, m, channel))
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

/// "Zugriff", "Schreiben", "Sprechen" or "Schreiben und Sprechen": a
/// `FormField` with a trigger drawn like the "Kategorie" select, which
/// opens a checklist of everyone and the roles, and the `hint` under it.
pub fn field(
    ui: &mut Ui,
    id: Id,
    list: List,
    hint: &str,
    roles: &[ServerRole],
    value: &mut Selection,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let label = list.label();
        text::label(ui, label, text::UI, c.text);
        let mut open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 37.0), Sense::click());
        let rect = crate::widgets::snap(ui.ctx(), rect);
        let shown = summary(list, value, roles);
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
                .show(ui.ctx(), |ui| checklist(ui, list, roles, value));
            match picked {
                None => open = false,
                Some(Some(row)) => *value = toggle(value, row),
                Some(None) => {}
            }
        }
        ui.data_mut(|d| d.insert_temp(id, open));
    });
}

/// `.channel-access__list`: a 36px checkbox row for everyone (muted dot)
/// and one per role with its dot; with no roles, the hint where to make
/// them. Returns the row pressed: `Some(None)` is everyone.
fn checklist(
    ui: &mut Ui,
    list: List,
    roles: &[ServerRole],
    value: &Selection,
) -> Option<Option<Uuid>> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let width = ui.available_width();
    let mut pressed = None;
    let base = list.everyone();
    let rows = std::iter::once((None, base, Some(c.muted), value.is_none())).chain(
        in_order(roles).into_iter().map(|r| {
            (
                Some(r.id),
                r.name.as_str(),
                role_color(r.color),
                value.as_ref().is_some_and(|v| v.contains(&r.id)),
            )
        }),
    );
    for (row_id, name, fill, on) in rows {
        let (row, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let response = ui.interact(
            row,
            Id::unique(("gelabber-channel-access-row", list, row_id)),
            Sense::click(),
        );
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
        let mid = row.center().y;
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
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(painter, row, theme.radius.sm, &theme);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            pressed = Some(row_id);
        }
    }
    if roles.is_empty() {
        // `.channel-access__empty`: 4 above, padding 4, meta muted.
        let b = Block::wrapped(
            ui,
            servers::channel_access_no_roles(),
            text::META,
            c.muted,
            width - 8.0,
        );
        let (er, _) = ui.allocate_exact_size(vec2(width, 4.0 + b.height() + 8.0), Sense::hover());
        b.paint(ui.painter(), pos2(er.left() + 4.0, er.top() + 4.0 + 4.0));
    }
    pressed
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
            permissions: Vec::new(),
            position,
            hoist: false,
            mentionable: false,
            created_at: chrono::DateTime::from_timestamp(0, 0).unwrap(),
        }
    }

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// The cases of servers/roles.test.ts for `toggleAccess`,
    /// `accessSummary` and `sameAccess`.
    #[test]
    fn access_follows_the_web() {
        assert_eq!(toggle(&None, None), None);
        assert_eq!(toggle(&None, Some(id(1))), Some(vec![id(1)]));
        assert_eq!(
            toggle(&Some(vec![id(1)]), Some(id(2))),
            Some(vec![id(1), id(2)])
        );
        assert_eq!(
            toggle(&Some(vec![id(1), id(2)]), Some(id(1))),
            Some(vec![id(2)])
        );
        assert_eq!(toggle(&Some(vec![id(1)]), Some(id(1))), None);
        assert_eq!(toggle(&Some(vec![id(1)]), None), None);

        assert!(same(&None, &None));
        assert!(same(&Some(vec![id(1), id(2)]), &Some(vec![id(2), id(1)])));
        assert!(!same(&None, &Some(vec![])));
        assert!(!same(&Some(vec![id(1)]), &Some(vec![id(1), id(2)])));

        let roles = [role(2, "Stammgäste", 1), role(1, "Moderation", 0)];
        assert_eq!(summary(List::See, &None, &roles), "Alle Mitglieder");
        assert_eq!(
            summary(List::See, &Some(vec![id(2), id(1)]), &roles),
            "Moderation, Stammgäste"
        );
        assert_eq!(summary(List::See, &Some(vec![]), &roles), "Nur Inhaber");
        assert_eq!(
            summary(List::See, &Some(vec![id(9)]), &roles),
            "Nur Inhaber"
        );
    }

    /// GEL-92: "Schreiben" and "Sprechen" read like "Zugriff", from the
    /// channel's other list; everyone is all who see the channel, and with
    /// every role deleted only administrators are left.
    #[test]
    fn the_talk_list_reads_like_access() {
        let roles = [role(2, "Stammgäste", 1), role(1, "Moderation", 0)];
        let (_, mut channel) = detail(&[id(1)], true);
        assert_eq!(List::talk(false), List::Write);
        assert_eq!(List::talk(true), List::Speak);
        assert_eq!(List::Write.of(&channel), None);
        assert_eq!(List::See.of(&channel), Some(vec![id(1)]));
        channel.send_limited = true;
        channel.send_role_ids = vec![id(2)];
        assert_eq!(List::Speak.of(&channel), Some(vec![id(2)]));
        for list in [List::Write, List::Speak] {
            assert_eq!(summary(list, &None, &roles), "Alle, die den Kanal sehen");
            assert_eq!(
                summary(list, &Some(vec![id(2), id(1)]), &roles),
                "Moderation, Stammgäste"
            );
            assert_eq!(summary(list, &Some(vec![]), &roles), "Nur Administratoren");
        }
    }

    /// servers/channelRequest.ts: what the dialog sends.
    #[test]
    fn the_dialog_sends_access_only_when_it_changed() {
        let roles = [role(1, "Moderation", 0), role(2, "Stammgäste", 1)];
        // Unchanged: nothing, also for an owner-only channel.
        assert_eq!(role_ids(&None, &None, &roles), None);
        assert_eq!(role_ids(&Some(vec![]), &Some(vec![]), &roles), None);
        assert_eq!(
            role_ids(&Some(vec![id(1)]), &Some(vec![id(1)]), &roles),
            None
        );
        // Opened to everyone, limited, changed.
        assert_eq!(role_ids(&Some(vec![id(1)]), &None, &roles), Some(vec![]));
        assert_eq!(
            role_ids(&None, &Some(vec![id(1), id(2)]), &roles),
            Some(vec![id(1), id(2)])
        );
        assert_eq!(
            role_ids(&Some(vec![id(1)]), &Some(vec![id(2)]), &roles),
            Some(vec![id(2)])
        );
        // A role deleted meanwhile drops out; all gone: the ids go along.
        assert_eq!(
            role_ids(&None, &Some(vec![id(1), id(9)]), &roles),
            Some(vec![id(1)])
        );
        assert_eq!(
            role_ids(&None, &Some(vec![id(9)]), &roles),
            Some(vec![id(9)])
        );
    }

    /// GEL-95: a category's "Schreiben und Sprechen" reads like a
    /// channel's "Schreiben"; a new channel in a category sends both lists
    /// even when they are everyone, as an absent one takes the category's.
    #[test]
    fn a_new_channel_in_a_category_sends_its_lists() {
        let roles = [role(1, "Moderation", 0), role(2, "Stammgäste", 1)];
        let category: Category = serde_json::from_value(serde_json::json!({
            "id": id(80), "server_id": Uuid::nil(), "name": "Plaudern",
            "created_at": "2026-01-01T00:00:00Z",
            "limited": true, "role_ids": [id(1)],
            "send_limited": true, "send_role_ids": [id(2)],
        }))
        .expect("category");
        assert_eq!(List::See.of_category(&category), Some(vec![id(1)]));
        assert_eq!(List::Talk.of_category(&category), Some(vec![id(2)]));
        assert_eq!(
            summary(List::Talk, &None, &roles),
            "Alle, die den Kanal sehen"
        );
        assert_eq!(
            summary(List::Talk, &Some(vec![]), &roles),
            "Nur Administratoren"
        );

        // In a category: everyone goes along as `[]`.
        assert_eq!(new_channel_ids(true, &None, &roles), Some(vec![]));
        assert_eq!(new_channel_ids(false, &None, &roles), None);
        for in_category in [true, false] {
            assert_eq!(
                new_channel_ids(in_category, &Some(vec![id(2)]), &roles),
                Some(vec![id(2)])
            );
            // No roles left: absent, never `[]`, which would open it.
            assert_eq!(new_channel_ids(in_category, &Some(vec![]), &roles), None);
        }
        // A role deleted meanwhile drops out; all gone: the ids go along.
        assert_eq!(
            new_channel_ids(true, &Some(vec![id(1), id(9)]), &roles),
            Some(vec![id(1)])
        );
        assert_eq!(
            new_channel_ids(true, &Some(vec![id(9)]), &roles),
            Some(vec![id(9)])
        );
    }

    /// GEL-95: "Auch auf {n} Kanäle übertragen" offers exactly the channels
    /// of the category whose lists differ from the form's, in either list.
    #[test]
    fn only_differing_channels_are_offered() {
        let (mut d, _) = detail(&[], false);
        let channel = |n: u128, category: u128, limited: &[Uuid], talk: &[Uuid]| {
            serde_json::from_value::<Channel>(serde_json::json!({
                "id": id(n), "server_id": Uuid::nil(), "category_id": id(category),
                "name": format!("k{n}"), "kind": "text", "created_at": "2026-01-01T00:00:00Z",
                "limited": !limited.is_empty(), "role_ids": limited,
                "send_limited": !talk.is_empty(), "send_role_ids": talk,
            }))
            .expect("channel")
        };
        d.channels = vec![
            channel(1, 80, &[id(1)], &[]),
            channel(2, 80, &[], &[]),
            channel(3, 80, &[id(1)], &[id(2)]),
            // Another category's channel is never offered.
            channel(4, 81, &[], &[]),
        ];
        let ids = |access: Selection, talk: Selection| {
            differing(&d, id(80), &access, &talk)
                .into_iter()
                .map(|c| c.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(None, None), [id(1), id(3)]);
        assert_eq!(ids(Some(vec![id(1)]), None), [id(2), id(3)]);
        assert_eq!(ids(Some(vec![id(1)]), Some(vec![id(2)])), [id(1), id(2)]);
        assert_eq!(differing(&d, id(81), &None, &None).len(), 0);
    }

    fn detail(channel_roles: &[Uuid], limited: bool) -> (ServerDetail, Channel) {
        let owner = Uuid::from_u128(100);
        let detail: ServerDetail = serde_json::from_value(serde_json::json!({
            "id": Uuid::nil(), "name": "Wohnzimmer", "owner_id": owner,
            "icon_url": null, "created_at": "2026-01-01T00:00:00Z", "role": "owner",
            "blocked": false, "member_permissions": [], "permissions": [],
            "roles": [], "categories": [], "channels": [],
            "members": [
                {"user_id": owner, "name": "Lena", "avatar_url": null,
                 "role_ids": [], "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                 "accent_color": null, "avatar_decoration": null, "role": "owner"},
                {"user_id": Uuid::from_u128(101), "name": "Jonas", "avatar_url": null,
                 "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                 "accent_color": null, "avatar_decoration": null, "role": "member",
                 "role_ids": [id(1)]},
                {"user_id": Uuid::from_u128(102), "name": "Ada", "avatar_url": null,
                 "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                 "accent_color": null, "avatar_decoration": null, "role": "member",
                 "role_ids": []},
            ],
        }))
        .expect("detail");
        let channel: Channel = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(50), "server_id": Uuid::nil(), "category_id": null,
            "name": "spiele", "kind": "text", "created_at": "2026-01-01T00:00:00Z",
            "limited": limited, "role_ids": channel_roles,
        }))
        .expect("channel");
        (detail, channel)
    }

    /// `seesChannel` and `membersWhoSee`: the `@…` suggestions of a
    /// limited channel offer only who can read it.
    #[test]
    fn only_who_sees_a_limited_channel_is_offered() {
        let names = |d: &ServerDetail, c: &Channel| {
            members_who_see(d, c)
                .into_iter()
                .map(|m| m.name.clone())
                .collect::<Vec<_>>()
        };
        let (d, c) = detail(&[], false);
        assert_eq!(names(&d, &c), ["Lena", "Jonas", "Ada"]);
        let (d, c) = detail(&[id(1)], true);
        assert_eq!(names(&d, &c), ["Lena", "Jonas"]);
        // The last role deleted: the owner's alone.
        let (d, c) = detail(&[], true);
        assert_eq!(names(&d, &c), ["Lena"]);
        // A role with `administrator` sees every channel (GEL-319).
        let (mut d, c) = detail(&[id(1)], true);
        let mut admin = role(7, "Admins", 0);
        admin.permissions = vec![Permission::Administrator];
        d.roles.push(admin);
        d.members[2].role_ids = vec![id(7)];
        assert_eq!(names(&d, &c), ["Lena", "Jonas", "Ada"]);
    }
}
