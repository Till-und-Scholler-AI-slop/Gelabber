//! What a role reaches (GEL-110): the channels it unlocks and those whose
//! "Schreiben" or "Sprechen" list admits it, built with the preview's lens
//! ([`gelabber_client::preview_detail`]) and listed in the role editor
//! with the button that previews the server as the role.

use egui::{Id, Sense, Ui};
use gelabber_client::{Channel, ChannelKind, Permission, ServerDetail, preview_detail};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::panel::group_label;
use crate::app::AppCtx;
use crate::screens::settings::controls;
use crate::screens::shell::channel_sidebar::channel_order;
use crate::screens::shell::common::channel_tag;
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, ButtonVariant};

/// The role editor's three lists, in the channel sidebar's order.
#[derive(Debug, PartialEq)]
pub(crate) struct Reach {
    /// A custom role's: the channels it shows that "Alle Mitglieder" alone
    /// does not. "Alle Mitglieder"'s: the channels it shows.
    pub sees: Vec<Channel>,
    /// The text channels and forums that let only some roles write and admit this
    /// one: it is named, or it holds `administrator`.
    pub writes: Vec<Channel>,
    /// The voice channels that let only some roles speak and admit it.
    pub speaks: Vec<Channel>,
}

/// What `role` reaches (`None`: "Alle Mitglieder", which no channel's
/// list names, so it writes and speaks nowhere in particular).
pub(crate) fn role_reach(detail: &ServerDetail, role: Option<Uuid>) -> Reach {
    // Nobody's own row: the lists hold for every member with the role.
    let base = preview_detail(detail, &[], Uuid::nil());
    let Some(role) = role else {
        return Reach {
            sees: in_order(&base, |_| true),
            writes: Vec::new(),
            speaks: Vec::new(),
        };
    };
    let view = preview_detail(detail, &[role], Uuid::nil());
    let administrator = view.server.can(Permission::Administrator);
    let admits = |c: &Channel, voice: bool| {
        (c.kind == ChannelKind::Voice) == voice
            && c.send_limited
            && (administrator || c.send_role_ids.contains(&role))
    };
    Reach {
        sees: in_order(&view, |c| !base.channels.iter().any(|b| b.id == c.id)),
        writes: in_order(&view, |c| admits(c, false)),
        speaks: in_order(&view, |c| admits(c, true)),
    }
}

/// `view`'s channels that `keep` takes, in the sidebar's order.
fn in_order(view: &ServerDetail, keep: impl Fn(&Channel) -> bool) -> Vec<Channel> {
    channel_order(view)
        .into_iter()
        .filter_map(|id| view.channels.iter().find(|c| c.id == id))
        .filter(|c| keep(c))
        .cloned()
        .collect()
}

/// "#allgemein, Lounge": a text channel with its `#`.
fn names(channels: &[Channel]) -> String {
    channels
        .iter()
        .map(|c| channel_tag(c.kind, c.name()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The three lists of `role` (`None`: "Alle Mitglieder") and "Als diese
/// Rolle ansehen", which starts the preview.
pub(super) fn reach(ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail, role: Option<Uuid>) {
    let theme = Theme::of(ui.ctx());
    let reach = role_reach(detail, role);
    for (label, list) in [
        (
            if role.is_some() {
                texts::roles_reach_unlocks()
            } else {
                texts::roles_reach_sees()
            },
            &reach.sees,
        ),
        (texts::roles_reach_writes(), &reach.writes),
        (texts::roles_reach_speaks(), &reach.speaks),
    ] {
        group_label(ui, label);
        let line = if list.is_empty() {
            texts::roles_reach_none().to_owned()
        } else {
            names(list)
        };
        let w = ui.available_width();
        let at = controls::paragraph(ui, &line, text::BODY, theme.c.muted, w);
        let read = ui.interact(
            at,
            Id::unique(("gelabber-role-reach", label, role)),
            Sense::hover(),
        );
        crate::widgets::announce(&read, egui::Role::Label, &line);
        ui.add_space(12.0);
    }
    let preview = ui.add(
        Button::new(texts::roles_preview())
            .small()
            .variant(ButtonVariant::Outline),
    );
    // Starting already shows a member's settings, without the forms.
    if preview.clicked() && !app.nav.holds_preview(detail.server.id, role) {
        crate::screens::shell::preview::start(ui.ctx(), app, detail.server.id, role);
    }
    ui.add_space(16.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MODS: u128 = 10;
    const ADMINS: u128 = 11;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// Category 50 "Plaudern" lists, in this order: c3 (open), c2 (for
    /// Mods) and c1 (only Mods write); c4 is a voice room only Mods speak
    /// in, c5 one only Admins speak in, and c6 is for Admins alone.
    fn server() -> ServerDetail {
        let channel = |n: u128, kind: &str, see: &[u128], talk: &[u128]| {
            json!({
                "id": id(n), "server_id": id(100), "category_id": id(50),
                "name": format!("c{n}"), "kind": kind, "created_at": "2026-01-01T00:00:00Z",
                "limited": !see.is_empty(), "role_ids": see.iter().map(|r| id(*r)).collect::<Vec<_>>(),
                "send_limited": !talk.is_empty(),
                "send_role_ids": talk.iter().map(|r| id(*r)).collect::<Vec<_>>()
            })
        };
        serde_json::from_value(json!({
            "id": id(100), "name": "Wohnzimmer", "owner_id": id(1), "icon_url": null,
            "created_at": "2026-01-01T00:00:00Z", "role": "owner",
            "permissions": [], "blocked": false,
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "member_permissions": ["view_channels", "send_messages", "join_voice", "speak"],
            "categories": [{"id": id(50), "server_id": id(100), "name": "Plaudern",
                            "created_at": "2026-01-01T00:00:00Z"}],
            "channels": [
                channel(3, "text", &[], &[]),
                channel(2, "text", &[MODS], &[]),
                channel(1, "text", &[], &[MODS]),
                channel(4, "voice", &[], &[MODS]),
                channel(5, "voice", &[], &[ADMINS]),
                channel(6, "text", &[ADMINS], &[]),
            ],
            "members": [],
            "roles": [
                {"id": id(ADMINS), "server_id": id(100), "name": "Admins", "color": "red",
                 "permissions": ["administrator"], "position": 0, "created_at": "2026-01-01T00:00:00Z"},
                {"id": id(MODS), "server_id": id(100), "name": "Mods", "color": "blue",
                 "permissions": [], "position": 1, "created_at": "2026-01-01T00:00:00Z"}
            ], "emoji": []
        }))
        .expect("server detail")
    }

    fn named(list: &[Channel]) -> Vec<&str> {
        list.iter().map(|c| c.name()).collect()
    }

    /// A custom role unlocks the channel limited to it, and writes and
    /// speaks where its lists name it, in the sidebar's order.
    #[test]
    fn a_custom_role_reaches_its_own_channels() {
        let mods = role_reach(&server(), Some(id(MODS)));
        assert_eq!(named(&mods.sees), ["c2"]);
        assert_eq!(named(&mods.writes), ["c1"]);
        assert_eq!(named(&mods.speaks), ["c4"]);
    }

    /// "Alle Mitglieder" sees the open channels and is named in no list.
    #[test]
    fn alle_mitglieder_sees_the_open_channels() {
        let base = role_reach(&server(), None);
        assert_eq!(named(&base.sees), ["c3", "c1", "c4", "c5"]);
        assert!(base.writes.is_empty() && base.speaks.is_empty());
    }

    /// `administrator` unlocks every limited channel and passes every
    /// "Schreiben" and "Sprechen" list.
    #[test]
    fn an_administrator_role_reaches_everything() {
        let admins = role_reach(&server(), Some(id(ADMINS)));
        assert_eq!(named(&admins.sees), ["c2", "c6"]);
        assert_eq!(named(&admins.writes), ["c1"]);
        assert_eq!(named(&admins.speaks), ["c4", "c5"]);
    }
}
