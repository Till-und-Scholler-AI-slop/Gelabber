//! Duplicating and creating a channel (GEL-178): what the copy's dialog
//! holds and sends, the hint for a name in use, and where the app goes once
//! the channel is there.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_client::Channel;
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use super::new_channel::copy_name;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, MODERATION, Reply, SPIELE, STAMMGAESTE, click, click_last,
    click_role, focused_label, launcher, member_workspace, wait_for, wait_for_label, wait_for_path,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
type Handler = fn(&str, &str) -> Option<Reply>;

const SPRACHKANAELE: &str = "00000000-0000-4000-8000-0000000000b2";
const PLAUDERN: &str = "00000000-0000-4000-8000-0000000000b3";
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const NEW: &str = "00000000-0000-4000-8000-0000000000c9";
const IN_USE: &str = "Es gibt schon einen Kanal mit diesem Namen";

/// `rest` with a topic for "spiele" and the voice channel "Lounge" for five
/// in high quality. It keeps the channel the app creates, and every write.
struct Server {
    api: FakeApi,
    sent: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Server {
    fn start(rest: Handler) -> Self {
        let sent: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let log = sent.clone();
        let made: Mutex<Option<Value>> = Mutex::default();
        let api = FakeApi::start(true, move |method, path, body| {
            let body: Value = serde_json::from_str(body).unwrap_or_default();
            if method != "GET" {
                log.lock().push((format!("{method} {path}"), body.clone()));
            }
            if method == "POST" && path == format!("/servers/{HOME}/channels") {
                let mut channel = body;
                channel["id"] = json!(NEW);
                channel["server_id"] = json!(HOME);
                channel["created_at"] = json!("2026-01-02T00:00:00Z");
                *made.lock() = Some(channel.clone());
                return Some(Reply::json(channel));
            }
            if method == "PATCH" && path == format!("/channels/{NEW}") {
                let mut made = made.lock();
                let channel = made.as_mut()?;
                for (key, value) in body.as_object()? {
                    channel[key] = value.clone();
                }
                return Some(Reply::json(channel.clone()));
            }
            let mut reply = rest(method, path)?;
            if method == "GET" && path == format!("/servers/{HOME}") {
                let channels = reply.body["channels"].as_array_mut()?;
                for channel in channels.iter_mut() {
                    channel["topic"] = Value::Null;
                    if channel["id"] == SPIELE {
                        channel["topic"] = json!("Heute Schach");
                    }
                    if channel["id"] == LOUNGE {
                        channel["name"] = json!("Lounge");
                        channel["user_limit"] = json!(5);
                        channel["audio_quality"] = json!("high");
                    }
                }
                channels.extend(made.lock().clone());
            }
            Some(reply)
        });
        Self { api, sent }
    }

    /// The app with "allgemein" open.
    fn open(&self) -> Harness {
        let mut h = launcher(&self.api, &allgemein());
        wait_for_label(&mut h, "musik");
        wait_until_idle(&mut h);
        h
    }

    fn body_of(&self, request: &str) -> Option<Value> {
        let sent = self.sent.lock();
        sent.iter()
            .rfind(|(r, _)| r == request)
            .map(|(_, body)| body.clone())
    }

    fn created(&self) -> Value {
        self.body_of(&format!("POST /servers/{HOME}/channels"))
            .expect("the create")
    }
}

fn allgemein() -> String {
    format!("/s/{HOME}/c/{ALLGEMEIN}")
}

fn row_menu(h: &mut Harness, row: &str) {
    h.get_by_role_and_label(Role::Link, row).click_secondary();
    h.run_steps(4);
}

fn duplicate(h: &mut Harness, row: &str) {
    row_menu(h, row);
    click(h, "Kanal duplizieren");
    wait_for(h, "the dialog", |h| {
        h.query_by_role_and_label(Role::Button, "Erstellen")
            .is_some()
    });
}

fn name(h: &Harness) -> String {
    let field = h.get_by_role_and_label(Role::TextInput, "Name");
    field.accesskit_node().value().unwrap_or_default()
}

fn type_name(h: &mut Harness, text: &str) {
    let field = h.get_by_role_and_label(Role::TextInput, "Name");
    field.focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.step();
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text(text);
    h.run_steps(3);
}

/// The button can lie below the window's edge.
fn submit(h: &mut Harness) {
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    h.step();
    h.key_press(egui::Key::Enter);
    h.step();
}

fn wait_for_focus(h: &mut Harness, row: &str) {
    wait_for(h, "the new row's focus", |h| {
        focused_label(h).is_some_and(|label| label.starts_with(row))
    });
}

fn in_a_call(h: &mut Harness) -> bool {
    let app = h.state_mut().app().expect("the app");
    app.call().with_state(|call| call.channel.is_some())
}

fn warns(h: &Harness) -> bool {
    let field = h.get_by_role_and_label(Role::TextInput, "Name");
    let hint = field.accesskit_node().description().unwrap_or_default();
    hint.contains(IN_USE)
}

/// The copy of a limited channel is limited from the request that makes it,
/// carries the topic, and opens.
#[test]
fn a_copied_text_channel_is_limited_from_the_start_and_opens() {
    let _config = TempConfig::new("duplicate-text");
    let server = Server::start(workspace);
    let mut h = server.open();
    duplicate(&mut h, "spiele");
    assert_eq!(name(&h), "spiele-2");
    assert!(!warns(&h));
    submit(&mut h);
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{NEW}"));

    let body = server.created();
    assert_eq!(body["name"], "spiele-2");
    assert_eq!(body["kind"], "text");
    assert_eq!(body["category_id"], PLAUDERN);
    assert_eq!(body["limited"], true, "{body}");
    assert_eq!(body["role_ids"], json!([MODERATION, STAMMGAESTE]));
    assert_eq!(body["topic"], "Heute Schach");
    // Nothing is left to save afterwards.
    assert_eq!(server.body_of(&format!("PATCH /channels/{NEW}")), None);
}

/// The copy of a voice channel takes limit and quality; its row gets the
/// focus, while the open channel stays and nobody joins.
#[test]
fn a_copied_voice_channel_is_shown_in_the_list() {
    let _config = TempConfig::new("duplicate-voice");
    let server = Server::start(workspace);
    let mut h = server.open();
    duplicate(&mut h, "Lounge");
    assert_eq!(name(&h), "Lounge 2");
    submit(&mut h);
    wait_for_focus(&mut h, "Lounge 2");
    wait_until_idle(&mut h);

    let body = server.created();
    assert_eq!(body["kind"], "voice");
    assert_eq!(body["category_id"], SPRACHKANAELE);
    let settings = server.body_of(&format!("PATCH /channels/{NEW}"));
    let expected = json!({"user_limit": 5, "audio_quality": "high"});
    assert_eq!(settings, Some(expected));
    wait_for_path(&mut h, &allgemein());
    assert!(!in_a_call(&mut h));
}

/// A new voice channel in a folded category opens it.
#[test]
fn a_new_voice_channel_opens_its_folded_category() {
    let _config = TempConfig::new("new-voice-folded");
    let server = Server::start(workspace);
    let mut h = server.open();
    click_role(&mut h, Role::Button, "Sprachkanäle");
    wait_for(&mut h, "the folded category", |h| {
        h.query_by_role_and_label(Role::Link, "Lounge").is_none()
    });
    let id = |id: &str| id.parse().expect("id");
    let category = Some(id(SPRACHKANAELE));
    super::dialogs::open_channel(&h.ctx.clone(), id(HOME), None, category);
    wait_for_label(&mut h, "Schreiben");
    click_role(&mut h, Role::RadioButton, "Sprache");
    type_name(&mut h, "Werkstatt");
    submit(&mut h);
    wait_for_focus(&mut h, "Werkstatt");
    wait_until_idle(&mut h);
    assert!(h.query_by_role_and_label(Role::Link, "Lounge").is_some());
    wait_for_path(&mut h, &allgemein());
    assert!(!in_a_call(&mut h));
}

/// The hint counts every channel of the server, compares what is saved
/// ("Lounge" is a voice channel's), and never blocks.
#[test]
fn a_name_in_use_is_a_hint_only() {
    let _config = TempConfig::new("name-in-use");
    let server = Server::start(workspace);
    let mut h = server.open();
    duplicate(&mut h, "spiele");
    for (typed, in_use) in [("MUSIK", true), ("musik 3", false), ("Lounge", true)] {
        type_name(&mut h, typed);
        assert_eq!(warns(&h), in_use, "{typed}");
    }
    submit(&mut h);
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{NEW}"));
    assert_eq!(server.created()["name"], "Lounge");
}

/// A channel's own name is no other channel's.
#[test]
fn editing_a_channel_does_not_warn_about_its_own_name() {
    let _config = TempConfig::new("name-in-use-edit");
    let server = Server::start(workspace);
    let mut h = server.open();
    row_menu(&mut h, "spiele");
    click_last(&mut h, Role::MenuItem, "Kanal bearbeiten");
    wait_for_label(&mut h, "Schreiben");
    assert_eq!(name(&h), "spiele");
    assert!(!warns(&h));
    type_name(&mut h, "allgemein");
    assert!(warns(&h));
}

#[test]
fn only_managers_duplicate_channels() {
    for (rest, manages) in [(workspace as Handler, true), (member_workspace, false)] {
        let _config = TempConfig::new("duplicate-managers");
        let server = Server::start(rest);
        let mut h = server.open();
        row_menu(&mut h, "musik");
        wait_for_label(&mut h, "Link kopieren");
        let offered = h.query_by_label("Kanal duplizieren").is_some();
        assert_eq!(offered, manages);
    }
}

/// Numbers count up past names in use, and a long name keeps its number.
#[test]
fn copies_count_up() {
    let channel = |name: &str, kind: &str| -> Channel {
        serde_json::from_value(json!({
            "id": Uuid::new_v4(), "server_id": HOME, "category_id": null, "name": name,
            "kind": kind, "limited": false, "role_ids": [], "created_at": "2026-01-01T00:00:00Z"
        }))
        .expect("channel")
    };
    let channels = [
        channel("plan", "text"),
        channel("plan-2", "text"),
        channel("PLAN-3", "voice"),
        channel("Lounge", "voice"),
        channel("lounge 2", "voice"),
    ];
    assert_eq!(copy_name(&channels[0], &channels), "plan-4");
    assert_eq!(copy_name(&channels[3], &channels), "Lounge 3");
    let long = channel(&"ä".repeat(100), "text");
    assert_eq!(copy_name(&long, &channels), format!("{}-2", "ä".repeat(98)));
}
