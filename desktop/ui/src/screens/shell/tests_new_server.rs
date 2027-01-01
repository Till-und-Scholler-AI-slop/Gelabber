//! A new server (GEL-115): what "Server erstellen" keeps and sends, the
//! first channels in the reader's language, and "Erste Schritte".

use std::sync::Arc;

use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click_role, english_account, film_night, launcher, pressable,
    raw_body, wait_for, wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
/// Writes with their bodies.
type Writes = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

const NEW: &str = "00000000-0000-4000-8000-0000000000a9";

/// `workspace`'s Wohnzimmer as `id`, created just now with the channels a
/// new server starts with, as the API sends it to a German creator.
fn new_server(id: &str) -> Value {
    let created = chrono::Utc::now();
    let mut detail = workspace("GET", &format!("/servers/{HOME}")).unwrap().body;
    for (list, keys) in [
        ("categories", ["text_channels", "voice_channels"]),
        ("channels", ["general", "living_room"]),
    ] {
        let rows = detail[list].as_array_mut().unwrap();
        rows.truncate(2);
        for (row, key) in rows.iter_mut().zip(keys) {
            row["starter_key"] = json!(key);
            row["server_id"] = json!(id);
            // The API makes them a moment after their server.
            row["created_at"] = json!(created + chrono::TimeDelta::milliseconds(3));
        }
    }
    detail["id"] = json!(id);
    detail["created_at"] = json!(created);
    detail
}

/// The starter layouts by name alone: "Freunde" is chosen first and
/// "Leer" stands last. The server is made from the chosen one.
#[test]
fn a_starter_layout_can_be_chosen() {
    let _config = TempConfig::new("new-server-layout");
    for (pick, template) in [(None, "friends"), (Some("Leer"), "empty")] {
        let writes = Writes::default();
        let log = writes.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if method == "POST" {
                log.lock().push((format!("{method} {path}"), raw_body()));
            }
            match (method, path) {
                ("GET", "/templates") => Some(Reply::json(json!([
                    {"id": "empty", "name": "Leer", "layout": {
                        "roles": [], "categories": [], "channels": [
                            {"name": "general", "starter_key": "general", "kind": "text",
                             "category": null, "seen_by": null}]}},
                    {"id": "friends", "name": "Freunde", "layout": film_night()},
                ]))),
                ("POST", "/servers") => Some(Reply::status(201, new_server(NEW))),
                ("GET", p) if p == format!("/servers/{NEW}") => Some(Reply::json(new_server(NEW))),
                _ => workspace(method, path),
            }
        });
        let mut h = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut h, "allgemein");
        super::dialogs::open_add(&h.ctx.clone());
        click_role(&mut h, Role::Button, "Server erstellen");
        wait_for_label(&mut h, "Freunde");
        let chip = |name: &str| {
            let chip = h.get_by_role_and_label(Role::RadioButton, name);
            let on = chip.accesskit_node().toggled() == Some(Toggled::True);
            (on, chip.rect().left())
        };
        let (friends, empty) = (chip("Freunde"), chip("Leer"));
        assert!(friends.0 && !empty.0);
        assert!(friends.1 < empty.1);
        wait_until_idle(&mut h);
        assert!(!pressable(&h, "Erstellen"), "a server without a name");
        type_into(&mut h, "Name", "Werkstatt");
        if let Some(pick) = pick {
            click_role(&mut h, Role::RadioButton, pick);
        }
        click_role(&mut h, Role::Button, "Erstellen");
        wait_for_path(&mut h, &format!("/s/{NEW}"));
        let writes = writes.lock();
        let (_, body) = writes.iter().find(|(l, _)| l == "POST /servers").unwrap();
        let body: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(body, json!({"name": "Werkstatt", "template": template}));
    }
}

/// Someone without a server: the page asks only for a name, with one
/// suggested, and "Erstellen und betreten" leads into the new server's
/// room.
#[test]
fn the_first_server_is_one_click_and_leads_into_its_room() {
    let _config = TempConfig::new("first-server");
    let writes = Writes::default();
    let log = writes.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if method == "POST" {
            log.lock().push((format!("{method} {path}"), raw_body()));
        }
        match (method, path) {
            ("GET", "/servers") => Some(Reply::json(json!([]))),
            ("POST", "/servers") => Some(Reply::status(201, new_server(NEW))),
            ("GET", p) if p == format!("/servers/{NEW}") => Some(Reply::json(new_server(NEW))),
            _ => workspace(method, path),
        }
    });
    let mut h = launcher(&api, "/");
    // The smallest window holds the whole page's way in.
    h.set_size(egui::vec2(480.0, 360.0));
    wait_for(&mut h, "the page", |h| {
        h.query_by_role_and_label(Role::Button, "Erstellen und betreten")
            .is_some()
    });
    wait_until_idle(&mut h);
    let window = h.ctx.content_rect();
    let create = h.get_by_role_and_label(Role::Button, "Erstellen und betreten");
    assert!(window.contains_rect(create.rect()), "{:?}", create.rect());
    let field = h.get_by_role_and_label(Role::TextInput, "Wie heißt dein Server?");
    let suggested = field.accesskit_node().value().unwrap_or_default();
    assert!(suggested.contains("Lena"), "{suggested:?}");

    let call = h.state_mut().app().expect("the app").call().clone();
    call.count_joins_only();
    click_role(&mut h, Role::Button, "Erstellen und betreten");
    wait_for_path(&mut h, &format!("/s/{NEW}"));
    let room = new_server(NEW)["channels"][1]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    wait_for(&mut h, "the call", |_| {
        call.last_join().is_some_and(|(server, channel, _)| {
            (server.to_string(), channel.to_string()) == (NEW.to_owned(), room.clone())
        })
    });
    let writes = writes.lock();
    let (_, body) = writes.iter().find(|(l, _)| l == "POST /servers").unwrap();
    let body: Value = serde_json::from_slice(body).unwrap();
    assert_eq!(body, json!({"name": suggested}));
}

fn type_into(h: &mut Harness, field: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, field).focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, field)
        .type_text(text);
    h.run_steps(2);
}

/// The new server as Lena opens it, in the language `english` says.
fn opened(english: bool, writes: &Writes) -> (Harness, FakeApi) {
    let log = writes.clone();
    // One answer for the whole test: its times stay the same.
    let detail = new_server(HOME);
    let api = FakeApi::start(true, move |method, path, _| {
        if method == "PATCH" {
            log.lock().push((format!("{method} {path}"), raw_body()));
            let channel = json!({"category_id": null, "limited": false, "role_ids": []});
            let mut row = detail["channels"][0].clone();
            row.as_object_mut()?.extend(channel.as_object()?.clone());
            return Some(Reply::json(row));
        }
        match (method, path) {
            ("GET", "/servers") => Some(Reply::json(json!([detail]))),
            ("GET", p) if p == format!("/servers/{HOME}") => Some(Reply::json(detail.clone())),
            _ if english => english_account(method, path).or_else(|| workspace(method, path)),
            _ => workspace(method, path),
        }
    });
    let h = launcher(&api, &format!("/s/{HOME}"));
    (h, api)
}

/// The first channels are named in the reader's language wherever they
/// show, and saving a new name makes one a channel like any other.
#[test]
fn the_first_channels_are_named_in_the_readers_language() {
    let _config = TempConfig::new("new-server-names");
    let writes = Writes::default();
    let (mut h, _api) = opened(true, &writes);
    h.set_size(egui::vec2(1280.0, 1200.0));
    for name in ["Text channels", "general", "Living room"] {
        wait_for(&mut h, name, |h| {
            h.query_all_by_label_contains(name).next().is_some()
        });
    }
    assert!(h.query_by_label("allgemein").is_none());

    let client = h.state_mut().app().expect("the app").client().clone();
    let home: Uuid = HOME.parse().unwrap();
    // The sidebar paints this heading without a label.
    let voice = client.with_state(|s| s.detail(home).unwrap().categories[1].name().to_owned());
    assert_eq!(voice, "Voice channels");
    let save = |h: &mut Harness, name: &str| {
        let channel = client
            .with_state(|s| s.channel(ALLGEMEIN.parse().unwrap()).cloned())
            .unwrap();
        super::dialogs::open_channel(&h.ctx.clone(), home, Some(&channel), None);
        wait_for_label(h, "Save");
        let field = h.get_by_role_and_label(Role::TextInput, "Name");
        assert_eq!(field.accesskit_node().value().as_deref(), Some("general"));
        field.focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.run_steps(2);
        h.get_by_role_and_label(Role::TextInput, "Name")
            .type_text(name);
        h.run_steps(2);
        let before = writes.lock().len();
        h.key_press(Key::Enter);
        wait_for(h, "the save", |_| writes.lock().len() > before);
        wait_until_idle(h);
        let sent: Value = serde_json::from_slice(&writes.lock().last().unwrap().1).unwrap();
        (sent["name"].clone(), sent["starter_key"].clone())
    };
    // Saved as it shows, it stays what it is.
    assert_eq!(save(&mut h, "general"), (Value::Null, Value::Null));
    // The name the server stored is still a new one to this reader.
    assert_eq!(save(&mut h, "allgemein"), (json!("allgemein"), json!("")));
}

/// A new server's overview shows its room, the way in and the link that
/// brings someone. Hidden by mistake, "Rückgängig" brings it back.
#[test]
fn the_first_steps_can_be_hidden_and_brought_back() {
    let _config = TempConfig::new("new-server-steps");
    let (mut h, api) = opened(false, &Writes::default());
    let enter = "Wohnzimmer betreten";
    wait_for_label(&mut h, enter);
    wait_for(&mut h, "the invite link", |_| {
        api.asked_starting(&format!("POST /api/servers/{HOME}/invites"))
    });
    // Alone here, but the room says how to change that.
    let alone = "Noch keine weiteren Mitglieder.";
    assert!(h.query_by_label(alone).is_none());

    click_role(&mut h, Role::Button, "Ausblenden");
    wait_for(&mut h, "it to fold away", |h| {
        h.query_by_label(enter).is_none()
    });
    click_role(&mut h, Role::Button, "Rückgängig");
    wait_for_label(&mut h, enter);

    click_role(&mut h, Role::Button, "Ausblenden");
    wait_for(&mut h, "it to fold away", |h| {
        h.query_by_label(enter).is_none()
    });
    assert!(h.query_by_label(alone).is_none());
}
