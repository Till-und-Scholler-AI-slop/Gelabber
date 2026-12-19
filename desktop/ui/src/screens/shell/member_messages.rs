//! "Nachrichten von {name}" (GEL-144; messages/useMemberMessages.ts), in a
//! member's profile and on their row in the server settings: the search of
//! the whole server for what they wrote.

use gelabber_client::{ChannelKind, Member, Permission, ServerDetail};
use uuid::Uuid;

use super::{overview, state};
use crate::app::AppCtx;
use crate::screens::chat;

/// The channel the search opens in: the one last open on the server, which
/// is the one on screen if there is one, else its first text channel.
/// `None` for who does not moderate, where no channel can show the search,
/// and on a server that cannot search by author. Everyone else can still
/// type the filter.
pub(crate) fn channel(ctx: &egui::Context, app: &AppCtx, detail: &ServerDetail) -> Option<Uuid> {
    let moderates = detail.server.can(Permission::ManageMessages)
        || detail.server.can(Permission::ModerateMembers);
    if !moderates || !app.client.http().search_filters() {
        return None;
    }
    let user = app.client.with_state(|s| s.me().map(|u| u.id));
    let last = state::memory(ctx, user)
        .channels
        .get(&detail.server.id)
        .copied();
    let channels = &detail.channels;
    let found = channels
        .iter()
        .find(|c| Some(c.id) == last)
        .or_else(|| channels.iter().find(|c| c.kind == ChannelKind::Text))
        .or_else(|| channels.first());
    found.map(|c| c.id)
}

/// Opens the search for `member` in `channel` (from [`channel`]).
pub(crate) fn open(
    ctx: &egui::Context,
    app: &mut AppCtx,
    server: Uuid,
    channel: Uuid,
    member: &Member,
) {
    chat::search_from(ctx, channel, &member.username);
    app.nav
        .navigate(&overview::chat_path(app.client, server, channel));
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;

    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, LENA, Reply, SPIELE, click, click_role, focused_label, launcher,
        lena, member_workspace, wait_for, wait_for_label, wait_for_path, wait_until_idle,
        workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::settings::prefs;
    use crate::screens::shell::{Memory, overlays, restore_memory};
    use crate::setup::Launcher;

    const JONAS: &str = "00000000-0000-4000-8000-000000000038";
    const ENTRY: &str = "Nachrichten von Jonas";

    type Base = fn(&str, &str) -> Option<Reply>;

    /// Wohnzimmer with Lena, who holds `right` besides what `base` gives
    /// her, and Jonas, whom she blocks. `searches`: the server is v0.24,
    /// which can search by author.
    fn api(base: Base, right: &'static str, searches: bool) -> FakeApi {
        FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": env!("CARGO_PKG_VERSION"), "attachment_removal": searches
            }))),
            ("GET", "/users/me/blocks") => Some(Reply::json(json!([{
                "id": JONAS, "name": "Jonas", "avatar_url": null,
                "created_at": "2026-01-01T00:00:00Z"
            }]))),
            ("GET", "/servers") => {
                let mut reply = base(method, path)?;
                let held = reply.body[0]["permissions"].as_array_mut()?;
                held.push(json!(right));
                Some(reply)
            }
            ("GET", p) if p == format!("/servers/{HOME}") => {
                let mut reply = base(method, path)?;
                let held = reply.body["permissions"].as_array_mut()?;
                held.push(json!(right));
                reply.body["members"].as_array_mut()?.push(json!({
                    "user_id": JONAS, "name": "Jonas", "username": "jonas",
                    "deactivated": false, "avatar_url": null,
                    "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                    "accent_color": null, "avatar_decoration": null, "role": "member",
                    "role_ids": []
                }));
                Some(reply)
            }
            ("GET", p) if p == format!("/servers/{HOME}/messages/search") => {
                Some(Reply::json(json!({
                    "messages": [{
                        "id": "00000000-0000-4000-8000-000000000101", "channel_id": SPIELE,
                        "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
                        "content": "Snacks", "created_at": "2026-11-05T16:00:00Z",
                        "edited_at": null, "revision": 0, "created_order": 1
                    }],
                    "has_more": false, "total": 1, "matched": []
                })))
            }
            _ => base(method, path),
        })
    }

    /// Jonas's profile over the open channel, with its actions.
    fn profile(api: &FakeApi) -> Harness<'static, Launcher> {
        let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_until_idle(&mut harness);
        overlays::open_member(
            &harness.ctx,
            HOME.parse().expect("id"),
            JONAS.parse().expect("id"),
        );
        wait_for_label(&mut harness, "Nachricht senden");
        harness
    }

    /// The whole server's search by Jonas, whom Lena blocks.
    fn finds_jonas(harness: &mut Harness<'_, Launcher>, api: &FakeApi) {
        wait_for_label(harness, "1 Treffer");
        let field = harness.get_by_role_and_label(Role::TextInput, "Suchen");
        assert_eq!(
            field.accesskit_node().value().as_deref(),
            Some("from:jonas ")
        );
        assert_eq!(focused_label(harness).as_deref(), Some("Suchen"));
        assert!(api.asked(&format!(
            "GET /api/servers/{HOME}/messages/search?author={JONAS}&sort=newest&limit=25"
        )));
        let hit = "Zur Nachricht von Jonas in #spiele: Snacks";
        assert!(harness.query_by_label(hit).is_none());
        click(harness, "Anzeigen");
        wait_for_label(harness, hit);
    }

    #[test]
    fn the_profile_leads_to_the_members_messages_in_the_open_channel() {
        let _config = TempConfig::new("member-messages-profile");
        let api = api(member_workspace, "manage_messages", true);
        let mut harness = profile(&api);
        // The entry covers the server, whatever the device remembers.
        prefs::update(&harness.ctx, |p| p.search_conversation_only = true);
        click_role(&mut harness, Role::Button, ENTRY);
        wait_for(&mut harness, "the dialog closed", |h| {
            h.query_by_label("Nachricht senden").is_none()
        });
        finds_jonas(&mut harness, &api);
        wait_for_path(&mut harness, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        assert!(prefs::get(&harness.ctx).search_conversation_only);
    }

    #[test]
    fn the_row_menu_leads_to_them_in_the_channel_last_open() {
        let _config = TempConfig::new("member-messages-menu");
        let api = api(workspace, "moderate_members", true);
        let mut harness = launcher(
            &api,
            &format!("/s/{HOME}/settings#server-settings-mitglieder"),
        );
        let id = |id: &str| id.parse().expect("id");
        let memory = Memory {
            channels: HashMap::from([(id(HOME), id(SPIELE))]),
            ..Memory::default()
        };
        restore_memory(&harness.ctx, id(LENA), memory);
        wait_for_label(&mut harness, "Aktionen für Jonas");
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::Button, "Aktionen für Jonas");
        wait_for_label(&mut harness, ENTRY);
        click_role(&mut harness, Role::Button, ENTRY);
        wait_for_path(&mut harness, &format!("/s/{HOME}/c/{SPIELE}"));
        finds_jonas(&mut harness, &api);
    }

    #[test]
    fn only_who_moderates_sees_the_entry() {
        for (right, shown) in [
            ("moderate_members", true),
            ("manage_server", false),
            ("manage_channels", false),
        ] {
            let _config = TempConfig::new("member-messages-right");
            let api = api(member_workspace, right, true);
            let harness = profile(&api);
            assert_eq!(harness.query_by_label(ENTRY).is_some(), shown, "{right}");
        }
    }

    /// A v0.23 server cannot search by author (remove in v0.25).
    #[test]
    fn an_older_server_has_no_entry() {
        let _config = TempConfig::new("member-messages-older");
        let api = api(member_workspace, "manage_messages", false);
        let harness = profile(&api);
        assert!(harness.query_by_label(ENTRY).is_none());
    }
}
