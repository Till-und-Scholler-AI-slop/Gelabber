//! Groups of friends (GEL-311) in the shell: their row in the DM list,
//! and "Neue Nachricht" picking one person or several friends.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, LENA, Reply, click, click_role, launcher, wait_for, wait_for_label,
    wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

const GROUP: &str = "00000000-0000-4000-8000-0000000000a1";
const DM: &str = "00000000-0000-4000-8000-0000000000d1";
const PEOPLE: [(&str, &str); 4] = [
    ("00000000-0000-4000-8000-000000000071", "Anna"),
    ("00000000-0000-4000-8000-000000000072", "Ben"),
    ("00000000-0000-4000-8000-000000000073", "Cem"),
    ("00000000-0000-4000-8000-000000000074", "Dana"),
];

fn member(id: &str, name: &str) -> Value {
    json!({"id": id, "name": name, "avatar_url": null, "joined_at": "2026-12-01T00:00:00Z"})
}

/// A group of Lena and the first `others` of [`PEOPLE`], unnamed.
fn group(others: usize) -> Value {
    let mut members = vec![member(LENA, "Lena")];
    members.extend(PEOPLE[..others].iter().map(|(id, name)| member(id, name)));
    json!({"id": GROUP, "kind": "group", "callable": false, "created_at": "2026-12-01T00:00:00Z", "members": members})
}

/// `group` named "Wanderfreunde".
fn named(mut group: Value) -> Value {
    group["name"] = json!("Wanderfreunde");
    group
}

/// Every one of [`PEOPLE`] is Lena's friend.
fn friends() -> Value {
    let friends: Vec<Value> = PEOPLE
        .iter()
        .map(|(id, name)| {
            json!({"user": {"id": id, "name": name, "username": name.to_lowercase(),
                            "avatar_url": null},
                   "since": "2026-11-01T00:00:00Z"})
        })
        .collect();
    json!({"friends": friends, "incoming": [], "outgoing": []})
}

/// GEL-311: an unnamed group's row names three other members and counts
/// the rest, and says how many members it has.
#[test]
fn a_group_row_names_its_members_and_counts_them() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("group-row");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/dms") => Some(Reply::json(json!([group(4)]))),
        _ => workspace(method, path),
    });
    let mut h = launcher(&api, "/d");
    wait_for_label(&mut h, "Anna, Ben, Cem +1");
    assert!(h.query_by_label("5 Mitglieder").is_some());
}

/// The stand-in API for Lena with four friends: creating a group answers
/// [`group`] of two and keeps the request's body.
fn new_message_api(created: &Arc<Mutex<Option<Value>>>) -> FakeApi {
    let created = created.clone();
    FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/friends") => Some(Reply::json(friends())),
        ("POST", "/dms/groups") => {
            *created.lock() = serde_json::from_str(body).ok();
            Some(Reply::status(201, group(2)))
        }
        ("GET", p) if p == format!("/dms/{GROUP}") => Some(Reply::json(group(2))),
        ("POST", "/dms") => Some(Reply::json(json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": PEOPLE[0].0, "name": "Anna", "avatar_url": null}
        }))),
        ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": PEOPLE[0].0, "name": "Anna", "avatar_url": null}
        }))),
        _ => workspace(method, path),
    })
}

fn open_new_message(h: &mut egui_kittest::Harness<'static, crate::Launcher>) {
    wait_until_idle(h);
    super::dialogs::open_new_message(&h.ctx.clone());
    wait_for_label(h, "Anna");
}

/// GEL-311: two friends checked and a name make a group, which opens.
#[test]
fn new_message_creates_a_group_of_the_friends_checked() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("group-create");
    let created = Arc::new(Mutex::new(None));
    let api = new_message_api(&created);
    let mut h = launcher(&api, "/d");
    open_new_message(&mut h);
    click(&mut h, "Anna");
    // One person writes to them.
    wait_for_label(&mut h, "Nachricht schreiben");
    click(&mut h, "Ben");
    wait_for_label(&mut h, "Gruppe erstellen");
    h.get_by_role_and_label(Role::TextInput, "Gruppenname (optional)")
        .focus();
    h.run_steps(2);
    h.event(egui::Event::Text("Wanderfreunde".into()));
    h.run_steps(2);
    click(&mut h, "Gruppe erstellen");
    wait_for_path(&mut h, &format!("/d/{GROUP}"));
    let body = created.lock().clone().expect("the group was asked for");
    assert_eq!(
        body,
        json!({"user_ids": [PEOPLE[0].0, PEOPLE[1].0], "name": "Wanderfreunde"})
    );
}

/// GEL-311: the header opens the group's dialog: any member renames the
/// group, adds a friend who is not in it yet, and leaves after a question.
#[test]
fn the_group_dialog_renames_adds_and_leaves() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("group-dialog");
    let sent: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let kept = sent.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        let group_path = format!("/dms/{GROUP}");
        if path.starts_with(&group_path) && method != "GET" {
            kept.lock()
                .push((format!("{method} {path}"), body.to_owned()));
        }
        match (method, path) {
            ("GET", "/friends") => Some(Reply::json(friends())),
            ("GET", "/dms") => Some(Reply::json(json!([group(2)]))),
            ("GET", p) if p == group_path => Some(Reply::json(group(2))),
            ("PATCH", p) if p == group_path => Some(Reply::json(named(group(2)))),
            ("POST", p) if p == format!("{group_path}/members") => {
                Some(Reply::json(named(group(3))))
            }
            ("DELETE", p) if p == format!("{group_path}/members/me") => {
                Some(Reply::status(204, Value::Null))
            }
            _ => workspace(method, path),
        }
    });
    let mut h = launcher(&api, &format!("/d/{GROUP}"));
    wait_for_label(&mut h, "Anna, Ben, 3 Mitglieder");
    click(&mut h, "Anna, Ben, 3 Mitglieder");
    wait_for_label(&mut h, "Gruppe umbenennen");
    h.get_by_role_and_label(Role::TextInput, "Gruppenname (optional)")
        .focus();
    h.run_steps(2);
    h.event(egui::Event::Text("Wanderfreunde".into()));
    h.run_steps(2);
    click(&mut h, "Gruppe umbenennen");
    wait_for(&mut h, "the rename", |_| {
        sent.lock()
            .iter()
            .any(|(r, b)| *r == format!("PATCH /dms/{GROUP}") && b.contains("\"Wanderfreunde\""))
    });
    // Anna and Ben are members; Cem is a friend to add.
    wait_for_label(&mut h, "Cem");
    click(&mut h, "Cem");
    click(&mut h, "Hinzufügen");
    wait_for(&mut h, "the add", |_| {
        sent.lock()
            .iter()
            .any(|(r, b)| *r == format!("POST /dms/{GROUP}/members") && b.contains(PEOPLE[2].0))
    });
    wait_for_label(&mut h, "4 Mitglieder");
    click(&mut h, "Gruppe verlassen");
    wait_for_label(&mut h, "„Wanderfreunde“ verlassen?");
    click_role(&mut h, Role::Button, "Gruppe verlassen");
    wait_for_path(&mut h, "/d");
    wait_for(&mut h, "the leave", |_| {
        sent.lock()
            .iter()
            .any(|(r, _)| *r == format!("DELETE /dms/{GROUP}/members/me"))
    });
}

/// GEL-311: a refused group says why in the dialog that asked; the next
/// "Neue Nachricht" starts without the old refusal.
#[test]
fn a_refusal_shows_once_and_not_in_the_next_dialog() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("group-refused");
    const REFUSED: &str = "Ben kann nicht hinzugefügt werden.";
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", "/friends") => Some(Reply::json(friends())),
        ("POST", "/dms/groups") => Some(Reply::status(
            403,
            json!({"error": "group_member_refused", "message": REFUSED}),
        )),
        _ => workspace(method, path),
    });
    let mut h = launcher(&api, "/d");
    let pick_two = |h: &mut egui_kittest::Harness<'static, crate::Launcher>| {
        open_new_message(h);
        click(h, "Anna");
        wait_for_label(h, "Nachricht schreiben");
        click(h, "Ben");
        wait_for_label(h, "Gruppe erstellen");
    };
    pick_two(&mut h);
    click(&mut h, "Gruppe erstellen");
    wait_for(&mut h, "the refusal is shown", |h| shows(h, REFUSED));
    // "Neue Nachricht" again, as from the sidebar: a fresh dialog.
    pick_two(&mut h);
    wait_until_idle(&mut h);
    assert!(!shows(&h, REFUSED), "the old refusal is gone");
}

/// Some node says `text`: its label, value or description (a field's
/// error).
fn shows(h: &egui_kittest::Harness<'_, crate::Launcher>, text: &str) -> bool {
    h.query_all_by(|n| {
        [n.label(), n.value(), n.description()]
            .into_iter()
            .flatten()
            .any(|said| said.contains(text))
    })
    .next()
    .is_some()
}

/// A stranger's row names the servers both are on. That a message to them
/// is a request first shows once, when they are chosen.
#[test]
fn the_rule_for_requests_shows_once_a_stranger_is_chosen() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("new-message-stranger");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/friends") => Some(Reply::json(friends())),
        ("GET", p) if p == format!("/servers/{HOME}") => {
            let mut reply = workspace(method, path)?;
            let mut stranger = reply.body["members"][0].clone();
            stranger["user_id"] = json!("00000000-0000-4000-8000-000000000075");
            stranger["name"] = json!("Emil");
            stranger["username"] = json!("emil");
            stranger["role"] = json!("member");
            reply.body["members"]
                .as_array_mut()
                .expect("a list")
                .push(stranger);
            Some(reply)
        }
        _ => workspace(method, path),
    });
    let mut h = launcher(&api, "/d");
    open_new_message(&mut h);
    let rule = "Bis zur Annahme 3 Nachrichten, nur Text ohne Links.";
    wait_for_label(&mut h, "Emil");
    assert!(shows(&h, "Wohnzimmer"));
    assert!(!shows(&h, rule));
    click(&mut h, "Anna");
    wait_until_idle(&mut h);
    assert!(!shows(&h, rule), "Anna is a friend");
    click(&mut h, "Anna");
    click(&mut h, "Emil");
    wait_for_label(&mut h, rule);
}
