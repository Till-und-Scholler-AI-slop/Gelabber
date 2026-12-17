//! Preview the server as a role (GEL-110): the start from the role
//! editor, and the banner over the previewed server's pages with
//! "Beenden". What the pages show comes from the lensed detail
//! ([`gelabber_client::store::State::detail`]); nothing here asks the
//! server for anything.

use egui::Context;
use gelabber_i18n::{roles as role_texts, shell as texts};
use uuid::Uuid;

use super::{channel_sidebar, state};
use crate::app::AppCtx;
use crate::platform::update::{self, NoticeButton};
use crate::route::Route;

/// Its place among the top notices.
const KEY: &str = "gelabber-preview-notice";
/// Below the shell's 52px header, as the other top notices.
const TOP: f32 = 52.0 + 8.0;

/// Previews `server` as "Alle Mitglieder" and `role` (`None`: "Alle
/// Mitglieder" alone), and opens its workspace: the channel last open
/// there if the role sees it, else the first it sees, else the server's
/// overview.
pub fn start(ctx: &Context, app: &mut AppCtx, server: Uuid, role: Option<Uuid>) {
    app.client.start_preview(server, role.into_iter().collect());
    let user = app.client.with_state(|s| s.me().map(|u| u.id));
    let last = state::memory(ctx, user).channels.get(&server).copied();
    let target = app.client.with_state(|s| {
        let order = channel_sidebar::channel_order(s.detail(server)?);
        last.filter(|c| order.contains(c))
            .or_else(|| order.first().copied())
    });
    match target {
        Some(channel) => app.nav.navigate(&format!("/s/{server}/c/{channel}")),
        None => app.nav.navigate(&format!("/s/{server}")),
    }
}

/// The previewed role on `route`'s server, by id (`None`: "Alle
/// Mitglieder") and name; `None` without a preview there.
fn shown(app: &AppCtx, route: &Route) -> Option<(Uuid, Option<Uuid>, String)> {
    let (Route::Server(server) | Route::Channel(server, _) | Route::ServerSettings(server)) =
        *route
    else {
        return None;
    };
    app.client.with_state(|s| {
        let preview = s.preview().filter(|p| p.server == server)?;
        let role = preview.roles.first().copied();
        let name = match role {
            Some(id) => s.raw_detail(server)?.role(id)?.name.clone(),
            None => role_texts::base().to_owned(),
        };
        Some((server, role, name))
    })
}

/// "Vorschau als {Rolle}" with "Beenden" under the top bar, while the
/// route's server is previewed: "Beenden" ends the preview and goes back
/// to Server settings › Rollen with that role chosen.
pub fn banner(ctx: &Context, app: &mut AppCtx, route: &Route) {
    let Some((server, role, name)) = shown(app, route) else {
        return;
    };
    let end = [NoticeButton {
        label: texts::preview_end(),
        primary: true,
        external: false,
    }];
    let text = texts::preview_as(&name);
    if update::paint_notice(ctx, KEY, TOP, &text, None, &end, true).is_some() {
        app.client.end_preview();
        crate::screens::server_settings::open_role(ctx, app, server, role);
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role as A11y;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;
    use uuid::Uuid;

    use crate::Launcher;
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, MODERATION, Reply, click, click_role, launcher, lena, wait_for,
        wait_for_label, wait_until, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
    const SENDS_NOTHING: &str = "Vorschau: Hier wird nichts gesendet.";

    fn id(text: &str) -> Uuid {
        text.parse().expect("an id")
    }

    fn client(h: &mut Harness<'_, Launcher>) -> gelabber_client::Client {
        h.state_mut().app().expect("the app").client().clone()
    }

    /// Whether a node says `label` (several may: the sidebar and the
    /// page).
    fn has(h: &Harness<'_, Launcher>, label: &str) -> bool {
        h.query_all_by_label(label).next().is_some()
    }

    fn path(h: &mut Harness<'_, Launcher>) -> String {
        h.state_mut().app().expect("the app").nav().route().path()
    }

    /// [`workspace`] on a server of this version, which knows `create_invites`.
    fn current(method: &str, path: &str, _: &str) -> Option<Reply> {
        if (method, path) == ("GET", "/auth/session") {
            return Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": env!("CARGO_PKG_VERSION")
            })));
        }
        workspace(method, path)
    }

    /// [`current`] where "Alle Mitglieder" also writes and joins voice
    /// channels, and #allgemein lets only Moderation write.
    fn talking(method: &str, path: &str, body: &str) -> Option<Reply> {
        let mut reply = current(method, path, body)?;
        let flags = json!([
            "view_channels",
            "create_invites",
            "send_messages",
            "join_voice",
            "speak"
        ]);
        match &mut reply.body {
            serde_json::Value::Array(servers) => {
                for server in servers {
                    server["member_permissions"] = flags.clone();
                }
            }
            server if server.get("channels").is_some() => {
                server["member_permissions"] = flags;
                for channel in server["channels"].as_array_mut().expect("channels") {
                    if channel["id"] == ALLGEMEIN {
                        channel["send_limited"] = json!(true);
                        channel["send_role_ids"] = json!([MODERATION]);
                    }
                }
            }
            _ => {}
        }
        Some(reply)
    }

    /// The channel list shows what the previewed role sees: "Alle
    /// Mitglieder" alone not #spiele, which is limited to Moderation and
    /// Stammgäste, and none of the owner's tools; Moderation sees #spiele.
    /// Ended, the owner's list is back.
    #[test]
    fn the_channel_list_shows_what_the_role_sees() {
        let _config = TempConfig::new("preview-sidebar");
        let api = FakeApi::start(true, current);
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut h, "spiele");
        wait_until_idle(&mut h);
        assert!(has(&h, "Leute einladen"));
        let client = client(&mut h);

        client.start_preview(id(HOME), vec![]);
        wait_for(&mut h, "#spiele hidden", |h| !has(h, "spiele"));
        assert!(has(&h, "musik"));
        assert!(!has(&h, "Leute einladen"), "no invites");
        wait_for_label(&mut h, "Vorschau als Alle Mitglieder");

        client.start_preview(id(HOME), vec![id(MODERATION)]);
        wait_for_label(&mut h, "spiele");
        wait_for_label(&mut h, "Vorschau als Moderation");

        client.end_preview();
        wait_for(&mut h, "the invite back", |h| has(h, "Leute einladen"));
        assert!(!has(&h, "Vorschau als Moderation"));
    }

    /// "Als diese Rolle ansehen" in the role editor opens the server as the
    /// role, under its banner; "Beenden" ends the preview and goes back to
    /// Rollen with that role chosen.
    #[test]
    fn the_banner_ends_the_preview_back_in_the_role_editor() {
        let _config = TempConfig::new("preview-banner");
        let api = FakeApi::start(true, current);
        let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut h, "Rollen");
        click_role(&mut h, A11y::Link, "Rollen");
        wait_until_idle(&mut h);
        click_role(&mut h, A11y::Button, "Stammgäste");
        wait_until_idle(&mut h);
        // Stammgäste unlocks #spiele and is named in no other list.
        assert!(has(&h, "#spiele"));
        assert_eq!(h.query_all_by_label("Keine Kanäle").count(), 2);
        h.get_by_label("Als diese Rolle ansehen").scroll_to_me();
        h.run_steps(4);
        click(&mut h, "Als diese Rolle ansehen");
        wait_until(&mut h, "the server's workspace", |h| {
            path(h).starts_with(&format!("/s/{HOME}/c/"))
        });
        wait_for_label(&mut h, "Vorschau als Stammgäste");
        assert!(client(&mut h).with_state(|s| s.previewing(id(HOME))));
        wait_until_idle(&mut h);

        click_role(&mut h, A11y::Button, "Beenden");
        wait_until(&mut h, "Server settings", |h| {
            path(h) == format!("/s/{HOME}/settings")
        });
        wait_for(&mut h, "Stammgäste chosen", |h| {
            h.query_by_role_and_label(A11y::Button, "Stammgäste")
                .is_some_and(|n| {
                    n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
                })
        });
        assert!(client(&mut h).with_state(|s| s.preview().is_none()));
        assert!(!has(&h, "Vorschau als Stammgäste"));
    }

    /// Where the previewed role writes, the composer stays off and says
    /// that nothing is sent; where it does not, it says who writes there.
    #[test]
    fn the_composer_sends_nothing_in_a_preview() {
        let _config = TempConfig::new("preview-composer");
        let api = FakeApi::start(true, talking);
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut h, "musik");
        wait_until_idle(&mut h);
        assert!(!has(&h, SENDS_NOTHING));
        let client = client(&mut h);

        client.start_preview(id(HOME), vec![id(MODERATION)]);
        wait_for_label(&mut h, SENDS_NOTHING);

        client.start_preview(id(HOME), vec![]);
        wait_for_label(&mut h, "Nur Moderation können hier schreiben.");
        assert!(!has(&h, SENDS_NOTHING));

        client.end_preview();
        wait_for(&mut h, "the composer back", |h| {
            !has(h, "Nur Moderation können hier schreiben.")
        });
    }

    /// A voice channel cannot be joined in a preview, though the role may
    /// join: the page says why, and no way in starts a join.
    #[test]
    fn a_voice_channel_cannot_be_joined_in_a_preview() {
        use crate::app::{AppCtx, Nav, Session};
        use crate::screens::voice::session;

        let _config = TempConfig::new("preview-voice");
        let api = FakeApi::start(true, talking);
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{VOICE}"));
        wait_for_label(&mut h, "musik");
        wait_until_idle(&mut h);
        let call = h.state_mut().app().expect("the app").call().clone();
        call.count_joins_only();
        assert!(
            h.query_by_role_and_label(A11y::Button, "Beitreten")
                .is_some()
        );
        let client = client(&mut h);

        client.start_preview(id(HOME), vec![]);
        wait_for_label(&mut h, "Vorschau: Sprachkanäle lassen sich nicht betreten.");
        assert!(
            h.query_by_role_and_label(A11y::Button, "Beitreten")
                .is_none()
        );

        let images = crate::images::Images::new(client.clone());
        let mut nav = Nav::new("/");
        let mut signed_in = Session::new();
        let mut toasts = crate::toasts::Toasts::default();
        let mut app = AppCtx {
            client: &client,
            call: &call,
            images: &images,
            nav: &mut nav,
            session: &mut signed_in,
            account_mail: None,
            toasts: &mut toasts,
            public_pages: None,
        };
        let ctx = h.ctx.clone();
        assert!(!session::can_join(&app, id(HOME)));
        assert!(!session::join(&ctx, &mut app, id(HOME), id(VOICE)));
        session::ask(&ctx, &mut app, session::Join::new(id(HOME), id(VOICE)));
        assert_eq!(call.join_attempts(), 0);
        // "Erneut versuchen" of the user's own call joins again as the
        // user: the preview leaves the call as it is.
        session::retry(&ctx, &mut app, id(HOME), id(VOICE));
        assert_eq!(call.join_attempts(), 1);

        client.end_preview();
        assert!(session::can_join(&app, id(HOME)));
    }
}
