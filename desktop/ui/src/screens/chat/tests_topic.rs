//! A channel's topic (GEL-186): written in its dialog, read in the header
//! and in the details.

use std::sync::Arc;

use egui::accesskit::Role;
use egui::{Key, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, SPIELE, click_role, focused_label, launcher, press_at,
    wait_for, wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{painted, wait_for_painted};

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

const LABEL: &str = "Thema";
const WHOLE: &str = "Ganzes Thema anzeigen";

/// #allgemein's `topic` as the API holds it, no key at all from a v0.30
/// server, and the bodies the app sent.
struct Held {
    topic: Option<Value>,
    sent: Vec<Value>,
}

fn opened(topic: Option<Value>, size: egui::Vec2) -> (Harness, FakeApi, Arc<Mutex<Held>>) {
    let held = Arc::new(Mutex::new(Held {
        topic,
        sent: Vec::new(),
    }));
    let server = held.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        let mut held = server.lock();
        if (method == "PATCH" && path.starts_with("/channels/"))
            || (method == "POST" && path == format!("/servers/{HOME}/channels"))
        {
            held.sent.push(serde_json::from_str(body).unwrap());
        }
        let mut reply = workspace(method, path)?;
        if (method, path) == ("GET", format!("/servers/{HOME}").as_str())
            && let Some(topic) = &held.topic
        {
            for channel in reply.body["channels"].as_array_mut().unwrap() {
                let here = channel["id"] == ALLGEMEIN;
                channel["topic"] = if here { topic.clone() } else { Value::Null };
            }
        }
        Some(reply)
    });
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    h.set_size(size);
    wait_for_label(&mut h, "Details");
    wait_until_idle(&mut h);
    (h, api, held)
}

const WIDE: egui::Vec2 = vec2(1280.0, 800.0);

/// The first line in the header.
fn line<'t>(h: &'t egui_kittest::Harness<'_, crate::Launcher>) -> Option<egui_kittest::Node<'t>> {
    h.query_all_by_role(Role::Button)
        .find(|n| n.accesskit_node().description().as_deref() == Some(WHOLE))
}

fn line_text(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Option<String> {
    line(h).and_then(|n| n.accesskit_node().label())
}

fn wait_for_line(h: &mut Harness, text: Option<&str>) {
    wait_for(h, "the line", |h| line_text(h).as_deref() == text);
}

/// The first line only, as plain text; a change by someone else shows.
#[test]
fn the_header_shows_the_first_line() {
    let _config = TempConfig::new("topic-header");
    let first = format!("Fragen an <@{LENA}> und **mehr** in <#{SPIELE}>\nZweite Zeile");
    let (mut h, _api, held) = opened(Some(json!(first)), WIDE);
    wait_for_line(&mut h, Some("Fragen an @Lena und mehr in #spiele"));
    assert!(!painted(&h, "Zweite Zeile"));

    let mut change = |topic: Value| {
        held.lock().topic = Some(topic);
        let client = h.state_mut().app().expect("the app").client().clone();
        client.refresh_server(HOME.parse::<Uuid>().unwrap());
    };
    change(json!("Neues Thema"));
    wait_for_line(&mut h, Some("Neues Thema"));
}

/// A long line ends before the search field and leaves the name whole.
#[test]
fn a_long_line_is_cut_off() {
    let _config = TempConfig::new("topic-long");
    let (mut h, _api, _) = opened(Some(json!("Sehr lang ".repeat(60))), vec2(1000.0, 700.0));
    wait_for(&mut h, "the line", |h| line(h).is_some());
    let end = line(&h).unwrap().rect().right();
    let search = h.get_by_role_and_label(Role::TextInput, "Suchen").rect();
    assert!(end <= search.left(), "{end} {search:?}");
    assert!(painted(&h, "allgemein"));
}

/// Enter opens the whole topic, whose links work as in a message; Esc closes
/// it and gives the focus back.
#[test]
fn enter_opens_the_whole_topic() {
    let _config = TempConfig::new("topic-card");
    let text = format!("Was ansteht\nMehr in <#{SPIELE}>");
    let (mut h, _api, _) = opened(Some(json!(text)), WIDE);
    wait_for_line(&mut h, Some("Was ansteht"));
    line(&h).unwrap().focus();
    h.step();
    h.key_press(Key::Enter);
    wait_for_painted(&mut h, "Mehr in");
    h.key_press(Key::Escape);
    wait_for(&mut h, "it to close", |h| !painted(h, "Mehr in"));
    assert_eq!(focused_label(&h).as_deref(), Some("Was ansteht"));

    h.key_press(Key::Enter);
    wait_for_painted(&mut h, "Mehr in");
    // The chip lies right of the channel list's row of the same name.
    let chip = h
        .query_all_by_role_and_label(Role::Link, "spiele")
        .map(|link| link.rect())
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .expect("the chip");
    press_at(&mut h, chip.center());
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{SPIELE}"));
}

/// In a narrow window the name leads to it: it stands over the lists of the
/// details, not in the header.
#[test]
fn a_narrow_window_has_it_in_the_details() {
    let _config = TempConfig::new("topic-details");
    let topic = json!("Was ansteht\nund wann");
    let (mut h, _api, _) = opened(Some(topic), vec2(480.0, 800.0));
    assert!(line(&h).is_none());
    assert!(!painted(&h, "und wann"));
    click_role(&mut h, Role::Button, "allgemein");
    wait_for_painted(&mut h, "und wann");
    h.get_by_role_and_label(Role::Heading, LABEL);
}

/// Opens the dialog of #allgemein, or for a new channel.
fn open_dialog(h: &mut Harness, new: bool) {
    let client = h.state_mut().app().expect("the app").client().clone();
    let home: Uuid = HOME.parse().unwrap();
    let detail = client.with_state(|s| s.detail(home).cloned()).unwrap();
    let id: Uuid = ALLGEMEIN.parse().unwrap();
    let channel = detail.channels.iter().find(|c| c.id == id && !new);
    crate::screens::shell::dialogs::open_channel(&h.ctx.clone(), home, channel, None);
    wait_for_label(h, "Zugriff");
}

fn field<'t>(h: &'t Harness) -> egui_kittest::Node<'t> {
    h.get_by_role_and_label(Role::MultilineTextInput, LABEL)
}

fn write(h: &mut Harness, text: &str) {
    field(h).focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.step();
    if text.is_empty() {
        h.key_press(Key::Backspace);
    } else {
        field(h).type_text(text);
    }
    h.run_steps(3);
}

/// Enter in "Name" saves the dialog.
fn save(h: &mut Harness) {
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
}

fn wait_for_sent(h: &mut Harness, held: &Mutex<Held>, count: usize) -> Value {
    wait_for(h, "the write", |_| held.lock().sent.len() == count);
    held.lock().sent[count - 1].clone()
}

/// The dialog sends the topic when it changed, "" for none, and names as
/// their tokens.
#[test]
fn the_dialog_writes_the_topic() {
    let _config = TempConfig::new("topic-dialog");
    let (mut h, _api, held) = opened(Some(json!(format!("Für <@{LENA}>"))), WIDE);
    open_dialog(&mut h, false);
    let shown = field(&h).accesskit_node().value();
    assert_eq!(shown.as_deref(), Some("Für @Lena"));
    save(&mut h);
    assert_eq!(wait_for_sent(&mut h, &held, 1).get("topic"), None);

    open_dialog(&mut h, false);
    write(&mut h, "Frag @Lena");
    save(&mut h);
    let sent = wait_for_sent(&mut h, &held, 2);
    assert_eq!(sent["topic"], format!("Frag <@{LENA}>"));

    open_dialog(&mut h, false);
    write(&mut h, "");
    save(&mut h);
    assert_eq!(wait_for_sent(&mut h, &held, 3)["topic"], "");

    open_dialog(&mut h, true);
    write(&mut h, "Neu hier");
    let name = h.get_by_role_and_label(Role::TextInput, "Name");
    name.focus();
    h.step();
    h.get_by_role_and_label(Role::TextInput, "Name")
        .type_text("neu");
    save(&mut h);
    assert_eq!(wait_for_sent(&mut h, &held, 4)["topic"], "Neu hier");
}

/// More than 1024 characters stay in the dialog, which says why.
#[test]
fn the_dialog_refuses_a_topic_that_is_too_long() {
    let _config = TempConfig::new("topic-too-long");
    let (mut h, _api, held) = opened(Some(Value::Null), WIDE);
    open_dialog(&mut h, false);
    write(&mut h, &"x".repeat(1025));
    save(&mut h);
    wait_until_idle(&mut h);
    let why = field(&h).accesskit_node().description().unwrap();
    assert!(why.contains("1024"), "{why}");
    assert!(held.lock().sent.is_empty());
}

/// Esc closes the suggestions first, and the dialog after them.
#[test]
fn escape_closes_the_suggestions_before_the_dialog() {
    let _config = TempConfig::new("topic-escape");
    let (mut h, _api, _) = opened(Some(Value::Null), WIDE);
    open_dialog(&mut h, false);
    write(&mut h, "#spi");
    wait_for_painted(&mut h, "Plaudern");
    h.key_press(Key::Escape);
    wait_for(&mut h, "the list to close", |h| !painted(h, "Plaudern"));
    assert_eq!(field(&h).accesskit_node().value().as_deref(), Some("#spi"));
    h.key_press(Key::Escape);
    wait_for_label(&mut h, "Änderungen verwerfen?");
}

/// The suggestions open under the field, where a click picks one.
#[test]
fn a_suggestion_is_picked_with_the_pointer() {
    let _config = TempConfig::new("topic-suggest");
    let (mut h, _api, _) = opened(Some(Value::Null), WIDE);
    open_dialog(&mut h, false);
    write(&mut h, "#m");
    wait_for_painted(&mut h, "Plaudern");
    h.run_steps(3);
    let first = h
        .ctx
        .read_response(egui::Id::unique("channel-topic").with(("mention", 0usize)));
    let first = first.expect("the first row").rect;
    let name = h.get_by_role_and_label(Role::TextInput, "Name").rect();
    assert!(first.top() > name.bottom() + 60.0, "{first:?}");
    press_at(&mut h, first.center());
    wait_for(&mut h, "the pick", |h| {
        h.get_by_role_and_label(Role::MultilineTextInput, LABEL)
            .accesskit_node()
            .value()
            .is_some_and(|text| text == "#musik ")
    });
}

/// A v0.30 server keeps no topics: no field for one (remove in v0.32).
#[test]
fn an_older_server_has_no_topic() {
    let _config = TempConfig::new("topic-v030");
    let (mut h, _api, _) = opened(None, WIDE);
    assert!(line(&h).is_none());
    open_dialog(&mut h, false);
    assert!(
        h.query_by_role_and_label(Role::MultilineTextInput, LABEL)
            .is_none()
    );
}
