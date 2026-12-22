//! Roles that members pick for themselves (GEL-163): the step after
//! joining, "Rollen wählen" in the server menu, and the option in the role
//! editor.

use std::sync::Arc;

use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, LENA, MODERATION, Reply, STAMMGAESTE, click, click_last, click_role, launcher,
    lena, member_workspace, wait_for, wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
type Detail = Arc<Mutex<Value>>;

const TITLE: &str = "Rollen wählen";
const SKIP: &str = "Überspringen";
const OPTION: &str = "Mitglieder können diese Rolle selbst wählen";
const LOCKED: &str =
    "Mitglieder können diese Rolle selbst wählen. Schalte das zuerst aus, um ihr Rechte zu geben.";
const ONLY_WITHOUT: &str = "Nur für Rollen ohne Rechte";
const EVERY_MEMBER: &str = "Jedes Mitglied kann diese Rolle selbst wählen.";

/// Wohnzimmer, whose Stammgäste members may pick; it opens the channel
/// spiele.
fn pickable(of: fn(&str, &str) -> Option<Reply>) -> Value {
    let mut detail = of("GET", &format!("/servers/{HOME}")).unwrap().body;
    detail["roles"][1]["self_assignable"] = json!(true);
    detail["roles"][1]["description"] = json!("Für die Spieleabende");
    detail
}

/// Lena joined it just now.
fn joined() -> Value {
    let mut detail = pickable(member_workspace);
    detail["members"][0]["role"] = json!("member");
    detail["role_choice"] = json!(true);
    detail
}

/// A server of `version` that keeps `detail` as the API does.
fn api(version: &'static str, user: Value, detail: Value) -> (FakeApi, Detail) {
    let kept: Detail = Arc::new(Mutex::new(detail));
    let state = kept.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        let mut detail = state.lock();
        let me = format!("/servers/{HOME}/members/me");
        if let Some(role) = path.strip_prefix(&format!("{me}/roles/")) {
            let held = detail["members"][0]["role_ids"].as_array_mut().unwrap();
            held.retain(|id| id != role);
            if method == "PUT" {
                held.push(json!(role));
            }
            return Some(Reply::json(json!({"user_id": LENA, "role_ids": held})));
        }
        if let Some(id) = path.strip_prefix("/roles/") {
            let roles = detail["roles"].as_array_mut().unwrap();
            let role = roles.iter_mut().find(|role| role["id"] == id).unwrap();
            let sent: Value = serde_json::from_str(body).unwrap();
            role.as_object_mut()
                .unwrap()
                .extend(sent.as_object().unwrap().clone());
            return Some(Reply::json(role.clone()));
        }
        match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": user, "csrf_token": "csrf", "operator": false,
                "server_version": version,
            }))),
            ("GET", "/servers") => Some(Reply::json(json!([*detail]))),
            ("GET", at) if at == format!("/servers/{HOME}") => {
                let mut shown = detail.clone();
                let sees = shown["role"] == "owner"
                    || shown["members"][0]["role_ids"] == json!([STAMMGAESTE]);
                let channels = shown["channels"].as_array_mut().unwrap();
                channels.retain(|channel| sees || channel["limited"] == false);
                Some(Reply::json(shown))
            }
            ("DELETE", at) if at == format!("{me}/role-choice") => {
                detail["role_choice"] = json!(false);
                Some(Reply::json(Value::Null))
            }
            _ => workspace(method, path),
        }
    });
    (api, kept)
}

fn open(api: &FakeApi) -> Harness {
    let mut h = launcher(api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    h
}

/// The switch `label`: on, and whether it is off limits.
fn switch(h: &Harness, label: &str) -> (bool, bool) {
    let node = h.query_all_by_label(label).next().expect(label);
    let node = node.accesskit_node();
    (node.toggled() == Some(Toggled::True), node.is_disabled())
}

fn menu(h: &mut Harness) {
    click_role(h, Role::DisclosureTriangle, "Wohnzimmer");
    wait_for_label(h, "Mitglieder");
}

#[test]
fn a_new_member_picks_roles_once() {
    let _config = TempConfig::new("role-choice-join");
    let (api, _) = api("0.30.0", lena(), joined());
    let mut h = open(&api);
    wait_for_label(&mut h, TITLE);
    wait_for_label(&mut h, SKIP);
    assert_eq!(switch(&h, "Stammgäste"), (false, false));
    assert_eq!(
        said(&h, "Stammgäste").as_deref(),
        Some("Für die Spieleabende")
    );
    assert!(h.query_by_label("Moderation").is_none(), "not to pick");
    assert!(h.query_by_label("spiele").is_none());

    click_role(&mut h, Role::Switch, "Stammgäste");
    wait_for_label(&mut h, "spiele");
    assert_eq!(switch(&h, "Stammgäste"), (true, false));
    assert!(h.query_by_label(SKIP).is_none());
    click(&mut h, "Fertig");
    let closed = format!("DELETE /servers/{HOME}/members/me/role-choice");
    wait_for(&mut h, "the step closed", |_| api.saw(&closed));
    wait_until_idle(&mut h);
    assert!(h.query_by_label(TITLE).is_none());

    let mut again = open(&api);
    wait_until_idle(&mut again);
    assert!(again.query_by_label(TITLE).is_none());
}

#[test]
fn the_step_can_be_skipped() {
    let _config = TempConfig::new("role-choice-skip");
    let (api, detail) = api("0.30.0", lena(), joined());
    let mut h = open(&api);
    click(&mut h, SKIP);
    wait_until_idle(&mut h);
    assert!(h.query_by_label(TITLE).is_none());
    let detail = detail.lock();
    assert_eq!(detail["role_choice"], false);
    assert_eq!(detail["members"][0]["role_ids"], json!([]));
}

/// The dialog about the username comes first.
#[test]
fn the_step_waits_for_the_username() {
    let _config = TempConfig::new("role-choice-username");
    let mut user = lena();
    user["username_chosen"] = json!(false);
    let (api, _) = api("0.30.0", user, joined());
    let mut h = open(&api);
    wait_for_label(&mut h, "Wähle deinen Benutzernamen");
    wait_until_idle(&mut h);
    assert!(h.query_by_label(TITLE).is_none());
}

#[test]
fn the_server_menu_opens_the_choice() {
    let _config = TempConfig::new("role-choice-menu");
    let mut member = joined();
    member["role_choice"] = json!(false);
    member["members"][0]["role_ids"] = json!([STAMMGAESTE]);
    let (api, detail) = api("0.30.0", lena(), member);
    let mut h = open(&api);
    wait_for_label(&mut h, "spiele");
    assert!(h.query_by_label(TITLE).is_none(), "no step");
    menu(&mut h);
    click(&mut h, TITLE);
    wait_for_label(&mut h, "Fertig");
    assert_eq!(switch(&h, "Stammgäste"), (true, false));
    click_role(&mut h, Role::Switch, "Stammgäste");
    wait_for(&mut h, "the channel gone", |h| {
        h.query_by_label("spiele").is_none()
    });
    assert_eq!(detail.lock()["members"][0]["role_ids"], json!([]));
    click(&mut h, "Fertig");
    wait_until_idle(&mut h);
    assert!(h.query_by_label(TITLE).is_none());
    assert!(!api.saw(&format!("DELETE /servers/{HOME}/members/me/role-choice")));
}

#[test]
fn a_timeout_holds_the_choice() {
    let _config = TempConfig::new("role-choice-timeout");
    let mut member = joined();
    member["timeout_until"] = json!(chrono::Utc::now() + chrono::TimeDelta::hours(1));
    let (api, _) = api("0.30.0", lena(), member);
    let mut h = open(&api);
    wait_for_label(&mut h, TITLE);
    assert_eq!(switch(&h, "Stammgäste"), (false, true));
}

#[test]
fn the_menu_has_no_choice_without_such_roles_or_for_the_owner() {
    let _config = TempConfig::new("role-choice-none");
    let mut plain = joined();
    plain["roles"][1]["self_assignable"] = json!(false);
    for detail in [plain, pickable(workspace)] {
        let (api, _) = api("0.30.0", lena(), detail);
        let mut h = open(&api);
        wait_until_idle(&mut h);
        assert!(h.query_by_label(TITLE).is_none(), "no step");
        click_role(&mut h, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut h, "Serverprofil bearbeiten");
        assert!(h.query_by_label(TITLE).is_none());
    }
}

/// It would not know the requests (remove in v0.31).
#[test]
fn a_v029_server_has_no_choice_and_no_option() {
    let _config = TempConfig::new("role-choice-v029");
    let (member, _) = api("0.29.0", lena(), joined());
    let mut h = open(&member);
    menu(&mut h);
    assert!(h.query_by_label(TITLE).is_none());

    let (owner, _) = api("0.29.0", lena(), workspace_detail());
    let h = editor(&owner, "Stammgäste");
    assert!(h.query_all_by_label(OPTION).next().is_none());
    assert!(h.query_by_label("Beschreibung").is_none());
}

fn workspace_detail() -> Value {
    workspace("GET", &format!("/servers/{HOME}")).unwrap().body
}

/// Lena's role editor on `role`.
fn editor(api: &FakeApi, role: &str) -> Harness {
    let mut h = launcher(api, &format!("/s/{HOME}/settings"));
    h.set_size(egui::vec2(1280.0, 2400.0));
    wait_for_label(&mut h, "Neue Rolle");
    // The notice about a server two minor versions behind lies over the tabs.
    if h.query_by_label("Später").is_some() {
        click(&mut h, "Später");
    }
    click_role(&mut h, Role::Link, "Rollen");
    click_role(&mut h, Role::Button, role);
    wait_until_idle(&mut h);
    h
}

#[test]
fn the_editor_lets_members_pick_a_role_without_permissions() {
    let _config = TempConfig::new("role-choice-editor");
    let (api, detail) = api("0.30.0", lena(), workspace_detail());
    let mut h = editor(&api, "Moderation");
    assert_eq!(switch(&h, OPTION), (false, true), "it has permissions");
    wait_for_label(&mut h, ONLY_WITHOUT);

    click_role(&mut h, Role::Button, "Stammgäste");
    wait_until_idle(&mut h);
    assert!(h.query_by_label(ONLY_WITHOUT).is_none());
    assert_eq!(switch(&h, "Kanäle verwalten"), (false, false));
    click_last(&mut h, Role::Switch, OPTION);
    wait_for_label(&mut h, LOCKED);
    assert_eq!(switch(&h, "Kanäle verwalten"), (false, true));
    wait_until_idle(&mut h);
    assert_eq!(detail.lock()["roles"][1]["self_assignable"], true);

    let field = |h: &Harness| {
        h.query_by_role_and_label(Role::TextInput, "Beschreibung")
            .is_some()
    };
    assert!(field(&h));
    click_role(&mut h, Role::TextInput, "Beschreibung");
    h.query_by_role_and_label(Role::TextInput, "Beschreibung")
        .unwrap()
        .type_text("Für die Spieleabende");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    wait_for(&mut h, "the description saved", |_| {
        detail.lock()["roles"][1]["description"] == "Für die Spieleabende"
    });
    assert_eq!(detail.lock()["roles"][0]["id"], MODERATION);
}

/// What the checkbox `role` says beside its name.
fn said(h: &egui_kittest::Harness<'_, crate::Launcher>, role: &str) -> Option<String> {
    let node = h.query_all_by_label(role).next()?;
    node.accesskit_node().description()
}

#[test]
fn a_channels_access_says_that_every_member_can_pick_the_role() {
    let _config = TempConfig::new("role-choice-access");
    let (api, _) = api("0.30.0", lena(), pickable(workspace));
    let mut h = open(&api);
    super::dialogs::open_channel(&h.ctx.clone(), HOME.parse().unwrap(), None, None);
    click_role(&mut h, Role::Button, "Zugriff");
    wait_for(&mut h, "the note", |h| {
        said(h, "Stammgäste").as_deref() == Some(EVERY_MEMBER)
    });
    assert_eq!(said(&h, "Moderation"), None);
}
