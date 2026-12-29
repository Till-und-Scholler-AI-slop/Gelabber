//! The rules of a server (GEL-160): the dialog after joining, the notice
//! until they are accepted, and their settings.

use std::sync::Arc;

use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, Reply, STAMMGAESTE, click, click_last, click_role, click_save, launcher, lena,
    member_workspace, wait_for, wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{painted, wait_for_painted};

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

const TITLE: &str = "Regeln von Wohnzimmer";
const NOTICE: &str = "Akzeptiere die Regeln, um mitzumachen.";
const ACCEPT: &str = "Akzeptieren";
const ROLES: &str = "Was interessiert dich?";
const REQUIRED: &str = "Regeln müssen akzeptiert werden";
const ASK_AGAIN: &str = "Alle erneut fragen";

/// The server as the API holds it, and the changes sent to it.
struct Held {
    detail: Value,
    sent: Vec<Value>,
}

fn rules(text: &str, version: i32) -> Value {
    json!({"text": text, "required": true, "version": version})
}

/// Wohnzimmer of its owner Lena, with `rules`.
fn own(rules: Value) -> Value {
    let mut detail = workspace("GET", &format!("/servers/{HOME}")).unwrap().body;
    detail["rules"] = rules;
    detail
}

/// Wohnzimmer that Lena joined just now, with rules to accept.
fn joined() -> Value {
    let mut detail = member_workspace("GET", &format!("/servers/{HOME}"))
        .unwrap()
        .body;
    detail["members"][0]["role"] = json!("member");
    detail["rules"] = rules("Seid **nett** zueinander", 1);
    detail["needs_rules"] = json!(true);
    detail
}

fn api(user: Value, detail: Value) -> (FakeApi, Arc<Mutex<Held>>) {
    let held = Arc::new(Mutex::new(Held {
        detail,
        sent: Vec::new(),
    }));
    let server = held.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        let mut held = server.lock();
        let home = format!("/servers/{HOME}");
        let sent = || serde_json::from_str::<Value>(body).unwrap();
        match (method, path.strip_prefix(home.as_str())) {
            ("GET", Some("")) => Some(Reply::json(held.detail.clone())),
            ("PATCH", Some("")) => {
                let patch = sent();
                match patch["rules_text"].as_str() {
                    Some("") => held.detail["rules"] = Value::Null,
                    Some(text) if held.detail["rules"].is_null() => {
                        held.detail["rules"] = rules(text, 1);
                    }
                    Some(text) => held.detail["rules"]["text"] = json!(text),
                    None => {}
                }
                if let Some(required) = patch["rules_required"].as_bool() {
                    held.detail["rules"]["required"] = json!(required);
                }
                held.sent.push(patch);
                Some(Reply::json(held.detail.clone()))
            }
            ("POST", Some("/rules/accept")) => {
                let accepted = sent();
                if accepted["version"] != held.detail["rules"]["version"] {
                    return Some(Reply::status(
                        422,
                        json!({
                            "error": "validation_failed", "message": "x",
                            "fields": {"version": "outdated"},
                        }),
                    ));
                }
                held.detail["needs_rules"] = json!(false);
                held.sent.push(accepted);
                Some(Reply::status(204, Value::Null))
            }
            ("POST", Some("/rules/ask-again")) => {
                let version = held.detail["rules"]["version"].as_i64().unwrap() + 1;
                held.detail["rules"]["version"] = json!(version);
                Some(Reply::json(held.detail["rules"].clone()))
            }
            _ => match (method, path) {
                ("GET", "/auth/session") => Some(Reply::json(json!({
                    "user": user, "csrf_token": "csrf", "operator": false,
                    "server_version": env!("CARGO_PKG_VERSION"),
                }))),
                ("GET", "/servers") => Some(Reply::json(json!([held.detail]))),
                _ => workspace(method, path),
            },
        }
    });
    (api, held)
}

fn open(api: &FakeApi) -> Harness {
    let mut h = launcher(api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    h
}

/// The settings with "Regeln" in sight.
fn settings(api: &FakeApi) -> Harness {
    let mut h = launcher(api, &format!("/s/{HOME}/settings#server-settings-regeln"));
    h.set_size(egui::vec2(1280.0, 2000.0));
    wait_for(&mut h, "the page", |h| {
        h.query_by_role_and_label(Role::MultilineTextInput, "Regeln")
            .is_some()
    });
    wait_until_idle(&mut h);
    h
}

fn reload(h: &mut Harness) {
    let client = h.state_mut().app().expect("the app").client().clone();
    client.refresh_server(HOME.parse().unwrap());
}

fn gone(h: &mut Harness, label: &'static str) {
    wait_for(h, "it to go", |h| h.query_by_label(label).is_none());
}

fn menu(h: &mut Harness) {
    click_role(h, Role::DisclosureTriangle, "Wohnzimmer");
    wait_for_label(h, "Serverprofil bearbeiten");
}

fn field<'t>(h: &'t egui_kittest::Harness<'_, crate::Launcher>) -> egui_kittest::Node<'t> {
    h.query_all_by_label("Regeln")
        .find(|n| n.accesskit_node().role() == Role::MultilineTextInput)
        .expect("the field")
}

fn required(h: &egui_kittest::Harness<'_, crate::Launcher>) -> bool {
    h.query_all_by_role_and_label(Role::Switch, REQUIRED)
        .any(|switch| switch.accesskit_node().toggled() == Some(Toggled::True))
}

/// The roles come once the rules are accepted, and no notice stays.
#[test]
fn a_new_member_accepts_the_rules_and_then_picks_roles() {
    let _config = TempConfig::new("rules-join");
    let mut detail = joined();
    detail["roles"][1]["self_assignable"] = json!(true);
    detail["role_choice"] = json!(true);
    assert_eq!(detail["roles"][1]["id"], STAMMGAESTE);
    let (api, held) = api(lena(), detail);
    let mut h = open(&api);
    wait_for_label(&mut h, TITLE);
    wait_for_painted(&mut h, "Seid nett zueinander");
    wait_for_label(&mut h, NOTICE);
    assert!(h.query_by_label(ROLES).is_none());

    click(&mut h, ACCEPT);
    wait_for_label(&mut h, ROLES);
    assert_eq!(held.lock().sent, [json!({"version": 1})]);
    assert!(h.query_by_label(TITLE).is_none());
    assert!(h.query_by_label(NOTICE).is_none());
}

/// The top of the overview's first line.
fn greeting(h: &Harness) -> f32 {
    let shapes = &h.output().shapes;
    let top = shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text().starts_with("Guten ") => Some(t.pos.y),
        _ => None,
    });
    top.expect("the greeting")
}

/// Closed, they stay closed while the row over the page asks and leads back
/// to them; the page starts under it, and the roles wait.
#[test]
fn whoever_closes_the_rules_can_accept_them_later() {
    let _config = TempConfig::new("rules-later");
    let mut detail = joined();
    detail["roles"][1]["self_assignable"] = json!(true);
    detail["role_choice"] = json!(true);
    let (api, _) = api(lena(), detail);
    let mut h = open(&api);
    click(&mut h, "Später");
    gone(&mut h, TITLE);
    wait_until_idle(&mut h);
    assert!(h.query_by_label(TITLE).is_none(), "it stays closed");
    assert!(h.query_by_label(ROLES).is_none());

    let sentence = h.get_by_label(NOTICE).rect();
    assert!(sentence.bottom() < greeting(&h), "it pushes the page down");
    // The row's button; the room to join has one too.
    crate::app::testkit::click_node(&mut h, "Regeln", |h| {
        h.query_all_by_role_and_label(Role::Button, "Regeln")
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .map(crate::app::testkit::id_of)
    });
    wait_for_label(&mut h, TITLE);
    click(&mut h, ACCEPT);
    gone(&mut h, NOTICE);
    wait_for_label(&mut h, ROLES);
}

/// The owner asked everyone again while an older round was open: nobody
/// accepts what they have not seen, and the newer rules show.
#[test]
fn rules_of_an_older_round_are_not_accepted() {
    let _config = TempConfig::new("rules-outdated");
    let (api, held) = api(lena(), joined());
    let mut h = open(&api);
    wait_for_label(&mut h, ACCEPT);
    held.lock().detail["rules"] = rules("Und kein Spam", 2);
    click(&mut h, ACCEPT);
    wait_for_painted(&mut h, "Und kein Spam");
    wait_until_idle(&mut h);
    assert!(h.query_by_label(NOTICE).is_some());
    click(&mut h, ACCEPT);
    gone(&mut h, NOTICE);
    assert_eq!(held.lock().sent, [json!({"version": 2})]);
}

/// Asked again, a member who had closed the rules sees them once more.
#[test]
fn asking_again_opens_the_rules_again() {
    let _config = TempConfig::new("rules-again");
    let mut detail = joined();
    detail["needs_rules"] = json!(false);
    let (api, held) = api(lena(), detail);
    let mut h = open(&api);
    wait_until_idle(&mut h);
    assert!(h.query_by_label(TITLE).is_none());
    for version in [2, 3] {
        {
            let mut held = held.lock();
            held.detail["rules"]["version"] = json!(version);
            held.detail["needs_rules"] = json!(true);
        }
        reload(&mut h);
        wait_for_label(&mut h, TITLE);
        click(&mut h, "Später");
        gone(&mut h, TITLE);
    }
}

/// The dialog about the username comes first.
#[test]
fn the_rules_wait_for_the_username() {
    let _config = TempConfig::new("rules-username");
    let mut user = lena();
    user["username_chosen"] = json!(false);
    let (api, _) = api(user, joined());
    let mut h = open(&api);
    wait_for_label(&mut h, "Wähle deinen Benutzernamen");
    wait_until_idle(&mut h);
    assert!(h.query_by_label(TITLE).is_none());
}

/// Whoever has nothing to accept, such as the owner, reads them from the
/// overview and the server menu.
#[test]
fn the_overview_and_the_server_menu_open_the_rules() {
    let _config = TempConfig::new("rules-read");
    let (api, _) = api(lena(), own(rules("Kein Spam", 1)));
    let mut h = open(&api);
    wait_until_idle(&mut h);
    assert!(h.query_by_label(TITLE).is_none());
    assert!(h.query_by_label(NOTICE).is_none());
    click_role(&mut h, Role::Button, "Regeln");
    wait_for_painted(&mut h, "Kein Spam");
    assert!(h.query_by_label(ACCEPT).is_none());
    click(&mut h, "Fertig");
    gone(&mut h, TITLE);

    menu(&mut h);
    click_last(&mut h, Role::Button, "Regeln");
    wait_for_label(&mut h, TITLE);
}

/// Without rules nothing names them but the settings, which offer them.
#[test]
fn nothing_shows_without_rules() {
    let _config = TempConfig::new("rules-none");
    let (api, _) = api(lena(), own(Value::Null));
    let mut h = open(&api);
    wait_until_idle(&mut h);
    menu(&mut h);
    assert!(h.query_by_label("Regeln").is_none());
    drop(h);
    let h = settings(&api);
    field(&h);
    assert!(h.query_by_label(REQUIRED).is_none(), "no rules to accept");
}

#[test]
fn the_rules_are_written_in_the_settings() {
    let _config = TempConfig::new("rules-settings");
    let (api, held) = api(lena(), own(Value::Null));
    let mut h = settings(&api);
    field(&h).focus();
    h.run_steps(2);
    field(&h).type_text(&"a".repeat(4001));
    wait_for_painted(&mut h, "4001 / 4000 Zeichen");
    click_save(&mut h);
    wait_until_idle(&mut h);
    assert!(held.lock().sent.is_empty(), "too long");
    assert!(field(&h).accesskit_node().is_focused(), "it leads there");
    assert!(h.state_mut().app().expect("the app").nav().unsaved());

    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    field(&h).type_text("Kein Spam");
    wait_for(&mut h, "the short text", |h| {
        field(h).accesskit_node().value().as_deref() == Some("Kein Spam")
    });
    click_save(&mut h);
    wait_for_painted(&mut h, REQUIRED);
    assert!(required(&h));
    click_last(&mut h, Role::Switch, REQUIRED);
    wait_for(&mut h, "the requirement off", |h| {
        !required(h) && h.query_by_label(ASK_AGAIN).is_none()
    });
    assert_eq!(
        held.lock().sent,
        [
            json!({"rules_text": "Kein Spam"}),
            json!({"rules_required": false})
        ]
    );
}

#[test]
fn the_owner_asks_everyone_again_after_a_question() {
    let _config = TempConfig::new("rules-ask-again");
    let (api, _) = api(lena(), own(rules("Kein Spam", 1)));
    let mut h = settings(&api);
    let asked = format!("POST /servers/{HOME}/rules/ask-again");
    click_role(&mut h, Role::Button, ASK_AGAIN);
    wait_for_label(&mut h, "Alle erneut fragen?");
    assert!(!api.saw(&asked));
    click_last(&mut h, Role::Button, ASK_AGAIN);
    wait_for_painted(&mut h, "Alle werden gefragt.");
    assert!(api.saw(&asked));
}

/// `manage_server` edits the rules; asking everyone again is the owner's.
#[test]
fn a_member_who_manages_the_server_cannot_ask_everyone_again() {
    let _config = TempConfig::new("rules-manager");
    let mut detail = own(rules("Kein Spam", 1));
    detail["role"] = json!("member");
    detail["permissions"] = json!(["manage_server"]);
    let (api, _) = api(lena(), detail);
    let h = settings(&api);
    assert_eq!(
        field(&h).accesskit_node().value().as_deref(),
        Some("Kein Spam")
    );
    assert!(painted(&h, REQUIRED));
    assert!(h.query_by_label(ASK_AGAIN).is_none());
}
