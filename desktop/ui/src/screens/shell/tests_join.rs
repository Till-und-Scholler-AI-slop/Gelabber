//! Ways to an invite and to Entdecken (GEL-119): "Server beitreten", the
//! welcome page and the quick switcher.

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use super::state::{self, AddStep};
use crate::app::testkit::{
    FakeApi, HOME, Reply, click_role, launcher, v029_session, wait_for, wait_for_label,
    wait_for_path, wait_until_idle, workspace,
};
use crate::platform::open_testing::Recording;
use crate::platform::paths::testing::TempConfig;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

const CODE: &str = "k7xm2pqrstuv";
const FIELD: &str = "Einladungslink oder Code";
const DISCOVER: &str = "Keine Einladung? Server entdecken";

/// Nobody's workspace, with the directory answering `enabled`, or failing.
fn without_servers(directory: Option<bool>) -> FakeApi {
    FakeApi::start(true, move |method, path, _| {
        ((method, path) == ("GET", "/directory")).then(|| match directory {
            Some(on) => Reply::json(json!({"enabled": on, "languages": []})),
            None => Reply::error(500, "internal"),
        })
    })
}

fn type_into(h: &mut Harness, field: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, field).focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, field)
        .type_text(text);
    h.run_steps(2);
}

fn own_link(h: &mut Harness, code: &str) -> String {
    let app = h.state_mut().app().expect("the app");
    app.client().http().invite_link(code)
}

#[test]
fn the_join_step_shows_an_example_of_this_instance() {
    let _config = TempConfig::new("join-example");
    let api = without_servers(Some(false));
    let mut h = launcher(&api, "/");
    wait_until_idle(&mut h);
    super::dialogs::open_add(&h.ctx.clone(), AddStep::Join);
    wait_until_idle(&mut h);
    let link = own_link(&mut h, "abcd2345efgh");
    let field = h.get_by_role_and_label(Role::TextInput, FIELD);
    assert_eq!(
        field.accesskit_node().description(),
        Some(format!("Zum Beispiel: {link} oder abcd2345efgh"))
    );
}

/// No link to Entdecken while the directory is off or its check failed.
#[test]
fn without_a_directory_nothing_links_to_it() {
    let _config = TempConfig::new("join-no-directory");
    for directory in [Some(false), None] {
        let api = without_servers(directory);
        let mut h = launcher(&api, "/");
        wait_for(&mut h, "the check", |_| api.saw("GET /directory"));
        wait_until_idle(&mut h);
        h.get_by_role_and_label(Role::Button, "Server beitreten");
        assert!(h.query_by_label(DISCOVER).is_none(), "{directory:?}");
        super::dialogs::open_add(&h.ctx.clone(), AddStep::Join);
        wait_until_idle(&mut h);
        h.get_by_role_and_label(Role::TextInput, FIELD);
        assert!(h.query_by_label(DISCOVER).is_none(), "{directory:?}");
    }
}

#[test]
fn the_welcome_and_the_join_step_link_to_the_directory() {
    let _config = TempConfig::new("join-directory");
    let api = without_servers(Some(true));
    let mut h = launcher(&api, "/");
    click_role(&mut h, Role::Link, DISCOVER);
    wait_for_path(&mut h, "/discover");

    super::dialogs::open_add(&h.ctx.clone(), AddStep::Join);
    wait_until_idle(&mut h);
    click_role(&mut h, Role::Link, DISCOVER);
    wait_until_idle(&mut h);
    assert!(state::with(&h.ctx, |s| s.dialog.is_none()));
}

/// Another instance's invite opens in the browser, only on a click.
#[test]
fn the_join_step_opens_a_foreign_invite_in_the_browser() {
    let _config = TempConfig::new("join-foreign");
    let browser = Recording::start();
    let api = without_servers(Some(false));
    let mut h = launcher(&api, "/");
    wait_until_idle(&mut h);
    super::dialogs::open_add(&h.ctx.clone(), AddStep::Join);
    wait_until_idle(&mut h);
    type_into(
        &mut h,
        FIELD,
        &format!("https://other.example/invite/{CODE}?a=b"),
    );
    let open = "other.example im Browser öffnen";
    assert!(h.query_by_label(open).is_none());
    click_role(&mut h, Role::Button, "Weiter");
    wait_for_label(&mut h, open);
    assert!(browser.opened().is_empty());
    click_role(&mut h, Role::Button, open);
    assert_eq!(
        browser.opened(),
        [format!("https://other.example/invite/{CODE}")]
    );
}

/// A template link goes in the same field (GEL-142). A v0.29 server has none
/// (remove in v0.31).
#[test]
fn the_join_step_opens_a_template_link() {
    let _config = TempConfig::new("join-template");
    let api = without_servers(Some(false));
    let mut h = launcher(&api, "/");
    wait_until_idle(&mut h);
    super::dialogs::open_add(&h.ctx.clone(), AddStep::Join);
    wait_until_idle(&mut h);
    let link = own_link(&mut h, CODE).replace("/invite/", "/template/");
    type_into(&mut h, FIELD, &link);
    click_role(&mut h, Role::Button, "Weiter");
    wait_for_path(&mut h, &format!("/template/{CODE}"));

    let old = FakeApi::start(true, |method, path, _| v029_session(method, path));
    let mut h = launcher(&old, "/");
    wait_until_idle(&mut h);
    super::dialogs::open_add(&h.ctx.clone(), AddStep::Join);
    wait_until_idle(&mut h);
    type_into(&mut h, FIELD, &format!("/template/{CODE}"));
    click_role(&mut h, Role::Button, "Weiter");
    wait_for(&mut h, "the refusal", |h| {
        let field = h.get_by_role_and_label(Role::TextInput, FIELD);
        let said = field.accesskit_node().description();
        said.is_some_and(|said| said.contains("Das sieht nicht wie ein Einladungslink aus."))
    });
    let app = h.state_mut().app().expect("the app");
    assert_eq!(app.nav().location().path, "/");
}

/// The app at Wohnzimmer with `text` in the quick switcher.
fn switching(api: &FakeApi, text: impl FnOnce(&mut Harness) -> String) -> Harness {
    let mut h = launcher(api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    super::overlays::open_switcher(&h.ctx.clone());
    wait_until_idle(&mut h);
    let text = text(&mut h);
    type_into(
        &mut h,
        "Server, Kanal, Person oder Einstellung suchen",
        &text,
    );
    h
}

#[test]
fn the_switcher_opens_the_page_of_an_invite() {
    let _config = TempConfig::new("switcher-invite");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = switching(&api, |h| own_link(h, CODE));
    wait_for_label(&mut h, "Einladung öffnen");
    // Nothing is asked of the server before it is chosen.
    assert!(!api.asked_starting("GET /api/invites/"));
    h.key_press(Key::Enter);
    wait_for_path(&mut h, &format!("/invite/{CODE}"));
    assert!(!api.asked_starting("POST /api/invites/"));
}

#[test]
fn the_switcher_opens_the_page_of_a_template() {
    let _config = TempConfig::new("switcher-template");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = switching(&api, |_| format!("/template/{CODE}"));
    wait_for_label(&mut h, "Vorlage öffnen");
    h.key_press(Key::Enter);
    wait_for_path(&mut h, &format!("/template/{CODE}"));
}

#[test]
fn the_switcher_opens_a_foreign_invite_in_the_browser() {
    let _config = TempConfig::new("switcher-foreign-invite");
    let browser = Recording::start();
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let url = format!("https://other.example/invite/{CODE}");
    let mut h = switching(&api, |_| url.clone());
    wait_for_label(&mut h, "other.example im Browser öffnen");
    assert!(browser.opened().is_empty());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(browser.opened(), [url]);
}
