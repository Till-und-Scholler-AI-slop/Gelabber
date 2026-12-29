//! Duplicating and creating a channel (GEL-178): what the copy's dialog
//! holds and sends, the hint for a name in use, and where the app goes once
//! the channel is there.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_client::Channel;
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use super::new_channel::copy_name;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, MODERATION, Reply, SPIELE, STAMMGAESTE, click, click_last,
    click_role, eventually, focused_label, launcher, member_workspace, wait_for, wait_for_label,
    wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::layout;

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
    /// The server's channels come without the created one.
    unlisted: Arc<AtomicBool>,
}

impl Server {
    fn start(rest: Handler) -> Self {
        let sent: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let log = sent.clone();
        let unlisted: Arc<AtomicBool> = Arc::default();
        let leaves_out = unlisted.clone();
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
                if !leaves_out.load(Ordering::Relaxed) {
                    channels.extend(made.lock().clone());
                }
            }
            Some(reply)
        });
        Self {
            api,
            sent,
            unlisted,
        }
    }

    /// The app with "allgemein" open.
    fn open(&self) -> Harness {
        let mut h = launcher(&self.api, &allgemein());
        wait_for_label(&mut h, "Lounge");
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

/// `workspace` with more voice channels than the window has room for.
fn crowded(method: &str, path: &str) -> Option<Reply> {
    let mut reply = workspace(method, path)?;
    if method == "GET" && path == format!("/servers/{HOME}") {
        let channels = reply.body["channels"].as_array_mut()?;
        let lounge = channels.iter().find(|c| c["id"] == LOUNGE)?.clone();
        channels.extend((0..40).map(|n| {
            let mut channel = lounge.clone();
            channel["id"] = json!(Uuid::from_u128(0xf00 + n));
            channel["name"] = json!(format!("Raum {n}"));
            channel
        }));
    }
    Some(reply)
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

fn client(h: &mut Harness) -> gelabber_client::Client {
    let app = h.state_mut().app().expect("the app");
    app.client().clone()
}

/// Enter, and the server's answer with no frame drawn in between. Only the
/// key's press: its release draws a frame of its own.
fn answer_before_the_next_frame(h: &mut Harness) {
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    h.step();
    h.key_down(egui::Key::Enter);
    h.step();
    let client = client(h);
    eventually("the channel, with no frame drawn", || !client.busy());
}

/// Reads the server's channels again, as its event does.
fn read_again(h: &mut Harness) {
    client(h).refresh_server(HOME.parse().expect("id"));
    settle(h);
}

fn focused(h: &Harness) -> String {
    focused_label(h).unwrap_or_default()
}

/// Until nothing is on its way, and a few frames more.
fn settle(h: &mut Harness) {
    wait_until_idle(h);
    h.run_steps(3);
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
    wait_for(&mut h, "the dialog", |h| {
        h.query_by_role_and_label(Role::RadioButton, "Sprache")
            .is_some()
    });
    click_role(&mut h, Role::RadioButton, "Sprache");
    type_name(&mut h, "Werkstatt");
    submit(&mut h);
    wait_for_focus(&mut h, "Werkstatt");
    wait_until_idle(&mut h);
    assert!(h.query_by_role_and_label(Role::Link, "Lounge").is_some());
    wait_for_path(&mut h, &allgemein());
    assert!(!in_a_call(&mut h));
}

/// A slow frame gives the server time to answer before the next one, the
/// first without the dialog. egui still keeps the page's rows from the
/// focus then, as under the dialog (GEL-735).
#[test]
fn a_new_voice_channel_answered_before_the_next_frame_gets_the_focus() {
    let _config = TempConfig::new("new-voice-at-once");
    let server = Server::start(workspace);
    let mut h = server.open();
    duplicate(&mut h, "Lounge");
    answer_before_the_next_frame(&mut h);
    settle(&mut h);
    assert!(focused(&h).starts_with("Lounge 2"), "{}", focused(&h));
}

/// The server's channels can come without the new one, while a move in the
/// list is on its way or when reading them fails: its row, here far below
/// the window's edge, is shown once they have it.
#[test]
fn a_new_voice_channel_is_shown_once_the_list_has_it() {
    let _config = TempConfig::new("new-voice-late");
    let server = Server::start(crowded);
    let mut h = server.open();
    server.unlisted.store(true, Ordering::Relaxed);
    duplicate(&mut h, "Lounge");
    submit(&mut h);
    settle(&mut h);
    assert!(!focused(&h).starts_with("Lounge 2"));

    server.unlisted.store(false, Ordering::Relaxed);
    read_again(&mut h);
    assert!(focused(&h).starts_with("Lounge 2"), "{}", focused(&h));
    // The list glides there.
    wait_for(&mut h, "the row in view", |h| {
        let row = h.get_by(|n| n.is_focused()).rect();
        row.top() > 100.0 && row.bottom() < 740.0
    });
}

/// A dialog opened before the row could be shown keeps the focus, and the
/// row does not take it later.
#[test]
fn a_dialog_opened_meanwhile_keeps_the_focus() {
    let _config = TempConfig::new("new-voice-dialog");
    let server = Server::start(workspace);
    let mut h = server.open();
    server.unlisted.store(true, Ordering::Relaxed);
    duplicate(&mut h, "Lounge");
    submit(&mut h);
    settle(&mut h);
    super::dialogs::open_category(&h.ctx.clone(), HOME.parse().expect("id"), None);
    wait_for_label(&mut h, "Erstellen");

    server.unlisted.store(false, Ordering::Relaxed);
    read_again(&mut h);
    assert_eq!(focused(&h), "Name");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!focused(&h).starts_with("Lounge 2"));
}

/// The user folded the channel list away: the row waits for it.
#[test]
fn a_new_voice_channel_waits_for_the_folded_list() {
    let _config = TempConfig::new("new-voice-no-list");
    let server = Server::start(workspace);
    let mut h = server.open();
    duplicate(&mut h, "Lounge");
    layout::set_collapsed(&h.ctx.clone(), true);
    submit(&mut h);
    settle(&mut h);
    assert!(!focused(&h).starts_with("Lounge 2"));
    layout::set_collapsed(&h.ctx.clone(), false);
    settle(&mut h);
    assert!(focused(&h).starts_with("Lounge 2"), "{}", focused(&h));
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
    wait_for_label(&mut h, "Zugriff");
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
