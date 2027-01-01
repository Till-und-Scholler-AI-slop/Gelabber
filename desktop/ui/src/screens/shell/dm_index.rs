//! `/d` without a conversation (pages/DmIndexPage.tsx): what to do here,
//! "Neue Nachricht", or "Freund hinzufügen" for who knows nobody yet. It
//! stays: the rail's tile opens the last DM itself (GEL-265).

use egui::{Rect, Ui};
use gelabber_i18n::{dms, friends};

use super::state;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::widgets::Button;
use crate::widgets::empty::empty;

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    crate::gradient::paint_page(ui.painter(), rect);
    let (loaded, dms, user, bootstrap) = app.client.with_state(|s| {
        (
            s.dms_loaded,
            s.dms
                .iter()
                .map(gelabber_client::Conversation::id)
                .collect::<Vec<_>>(),
            s.me().map(|m| m.id),
            s.op("bootstrap").cloned(),
        )
    });
    let failed = super::home::bootstrap_failed(ui.ctx(), app.client, loaded);
    // A last DM the list no longer has is forgotten.
    let last = state::memory(ui.ctx(), user).dm;
    if loaded && last.is_some_and(|last| !dms.contains(&last)) {
        state::remember(ui.ctx(), user, |m| m.dm = None);
    }
    if !loaded && failed {
        // `.p-6` around LoadError.
        let area = rect.shrink(24.0);
        let mut box_ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let pending = matches!(bootstrap, Some(gelabber_client::OpState::Pending));
        if crate::widgets::load_error(&mut box_ui, dms::index_load_failed(), pending) {
            app.client.bootstrap();
        }
        return;
    }
    if !loaded {
        crate::widgets::skeleton::main(
            ui,
            rect,
            crate::widgets::skeleton::Kind::List,
            egui::Id::unique("dm-index-skeleton"),
        );
        return;
    }
    let new_message = Button::new(dms::new_message()).icon(Icon::Plus);
    if !dms.is_empty() {
        if empty(ui, rect, dms::index_pick(), vec![new_message]).is_some() {
            super::dialogs::open_new_message(ui.ctx());
        }
        return;
    }
    // Whoever knows nobody yet has no one to write to.
    let alone = app
        .client
        .with_state(|s| super::people::candidates(s).is_empty());
    let add = Button::new(friends::add_open());
    let actions = if alone {
        vec![add.primary()]
    } else {
        vec![new_message.primary(), add]
    };
    match empty(ui, rect, dms::index_empty(), actions) {
        Some(0) if !alone => super::dialogs::open_new_message(ui.ctx()),
        Some(_) => super::add_friend::open(ui.ctx()),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;

    use crate::app::testkit::{
        FakeApi, Reply, click_node, click_role, id_of, launcher, wait_for_label, wait_for_path,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    /// GEL-261: who has no DM and knows nobody adds a friend, right here.
    #[test]
    fn without_a_dm_the_page_offers_to_add_a_friend() {
        let _config = TempConfig::new("dm-index-empty");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut h = launcher(&api, "/d");
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Button, "Freund hinzufügen");
        wait_for_label(&mut h, "Anfrage senden");
    }

    /// The link named "Direktnachrichten" farthest left (the rail's tile)
    /// or right (the DM sidebar's heading).
    fn dms_link(
        h: &egui_kittest::Harness<'_, crate::Launcher>,
        rightmost: bool,
    ) -> Option<egui::accesskit::NodeId> {
        use egui_kittest::kittest::{NodeT, Queryable};
        let x =
            |n: &egui_kittest::Node<'_>| n.accesskit_node().bounding_box().map_or(0.0, |r| r.x0);
        let links = h
            .query_all_by_label("Direktnachrichten")
            .filter(|n| n.accesskit_node().role() == Role::Link);
        let pick = if rightmost {
            links.max_by(|a, b| x(a).total_cmp(&x(b)))
        } else {
            links.min_by(|a, b| x(a).total_cmp(&x(b)))
        };
        pick.map(id_of)
    }

    /// GEL-265: the DM sidebar's heading leads to the overview, which stays
    /// although the last DM is listed; the rail's tile opens that one.
    #[test]
    fn the_sidebar_heading_leads_to_the_overview() {
        const DM: &str = "00000000-0000-4000-8000-0000000000d7";
        let _config = TempConfig::new("dm-index-stays");
        let api = FakeApi::start(true, |method, path, _| {
            let dm = serde_json::json!({
                "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null}
            });
            match (method, path) {
                ("GET", "/dms") => Some(Reply::json(serde_json::json!([dm]))),
                ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm)),
                ("GET", p) if p.starts_with("/channels/") && p.ends_with("/messages") => Some(
                    Reply::json(serde_json::json!({"messages": [], "has_more": false})),
                ),
                _ => workspace(method, path),
            }
        });
        let mut h = launcher(&api, "/");
        // No conversation yet: the rail's tile opens the overview; there
        // the conversation is opened from the sidebar.
        click_node(&mut h, "the rail's tile", |h| dms_link(h, false));
        wait_for_path(&mut h, "/d");
        click_role(&mut h, Role::Link, "Jonas");
        wait_for_path(&mut h, &format!("/d/{DM}"));
        click_node(&mut h, "the sidebar's heading", |h| dms_link(h, true));
        wait_for_path(&mut h, "/d");
        wait_until_idle(&mut h);
        let route = h.state_mut().app().expect("app").nav().route().path();
        assert_eq!(route, "/d", "stays on the overview");
        click_node(&mut h, "the rail's tile", |h| dms_link(h, false));
        wait_for_path(&mut h, &format!("/d/{DM}"));
    }
}
