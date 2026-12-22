//! A server's welcome text (GEL-156): written in the settings, read on top
//! of the overview.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::testkit::{
    FakeApi, HOME, Reply, SPIELE, click_node, click_role, id_of, launcher, member_workspace,
    press_at, wait_for, wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{painted, wait_for_painted};

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

const ADD: &str = "Willkommenstext hinzufügen";
const LABEL: &str = "Willkommenstext";

/// The server's `welcome` as the API holds it, and what was sent to it.
#[derive(Default)]
struct Held {
    welcome: Value,
    sent: Vec<String>,
}

fn says(text: &str, day: u32) -> Value {
    json!({"text": text, "updated_at": format!("2026-12-{day}T10:00:00Z")})
}

/// Wohnzimmer at `path`, with `welcome` in its detail; for its owner, or
/// else for a member.
fn opened(owner: bool, path: &str, welcome: Value) -> (Harness, FakeApi, Arc<Mutex<Held>>) {
    let held = Arc::new(Mutex::new(Held {
        welcome,
        sent: Vec::new(),
    }));
    let server = held.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        let home = format!("/servers/{HOME}");
        let mut held = server.lock();
        if (method, path) == ("PATCH", home.as_str()) {
            let patch: Value = serde_json::from_str(body).unwrap();
            let text = patch["welcome_text"].as_str().unwrap().to_owned();
            held.welcome = match text.as_str() {
                "" => Value::Null,
                text => says(text, 24),
            };
            held.sent.push(text);
            let mut answer = workspace("GET", "/servers")?.body[0].clone();
            answer["welcome"] = held.welcome.clone();
            return Some(Reply::json(answer));
        }
        let mut reply = if owner {
            workspace(method, path)?
        } else {
            member_workspace(method, path)?
        };
        if (method, path) == ("GET", home.as_str()) {
            reply.body["welcome"] = held.welcome.clone();
        }
        Some(reply)
    });
    let mut h = launcher(&api, &format!("/s/{HOME}{path}"));
    h.set_size(egui::vec2(1280.0, 2000.0));
    (h, api, held)
}

/// The text changes on the server, and the app hears of it.
fn change(h: &mut Harness, held: &Mutex<Held>, welcome: Value) {
    held.lock().welcome = welcome;
    let client = h.state_mut().app().expect("the app").client().clone();
    client.refresh_server(HOME.parse::<Uuid>().unwrap());
}

/// The field; its label is a text of its own, too.
fn field<'t>(h: &'t Harness) -> egui_kittest::Node<'t> {
    h.query_all_by_label(LABEL)
        .find(|n| n.accesskit_node().role() == Role::MultilineTextInput)
        .expect("the field")
}

fn gone(h: &mut Harness, label: &'static str) {
    wait_for(h, "it to go", |h| h.query_by_label(label).is_none());
}

/// A member reads it above everything else, collapses it, and sees it again
/// once it says something new.
#[test]
fn a_collapsed_text_stays_collapsed_until_it_changes() {
    let _config = TempConfig::new("welcome-collapse");
    let (mut h, _api, held) = opened(false, "", says("**Hallo** zusammen", 22));
    wait_for_painted(&mut h, "Hallo zusammen");
    assert!(
        h.query_by_role_and_label(Role::Heading, "Wohnzimmer")
            .is_some()
    );
    click_role(&mut h, Role::Button, "Einklappen");
    wait_for_label(&mut h, "Willkommenstext anzeigen");
    assert!(!painted(&h, "Hallo zusammen"));

    change(&mut h, &held, says("Neu hier?", 23));
    wait_for_painted(&mut h, "Neu hier?");
    click_role(&mut h, Role::Button, "Einklappen");
    click_role(&mut h, Role::Button, "Willkommenstext anzeigen");
    wait_for_painted(&mut h, "Neu hier?");
}

/// A long text leaves room for the calls until the reader wants all of it.
#[test]
fn a_long_text_is_cut_off_until_it_is_asked_for() {
    let _config = TempConfig::new("welcome-long");
    let lines: Vec<String> = (1..=40).map(|n| format!("Zeile {n}")).collect();
    let (mut h, _api, _) = opened(false, "", says(&lines.join("\n"), 22));
    wait_for_label(&mut h, "Mehr anzeigen");
    // How far under the block's first line the text ends.
    let ends = |h: &Harness, label: &str| {
        let place = |label| h.get_by_role_and_label(Role::Button, label).rect();
        place(label).top() - place("Einklappen").bottom()
    };
    let cut = ends(&h, "Mehr anzeigen");
    assert!(cut < 350.0, "{cut}");
    click_role(&mut h, Role::Button, "Mehr anzeigen");
    wait_for_label(&mut h, "Weniger anzeigen");
    let whole = ends(&h, "Weniger anzeigen");
    assert!(whole > cut + 300.0, "{whole}");
    click_role(&mut h, Role::Button, "Weniger anzeigen");
    wait_for_label(&mut h, "Mehr anzeigen");
    assert_eq!(ends(&h, "Mehr anzeigen"), cut);
}

/// A channel link leads to its channel, as in a message.
#[test]
fn a_channel_in_the_text_opens() {
    let _config = TempConfig::new("welcome-channel");
    let (mut h, _api, _) = opened(true, "", says(&format!("Schau in <#{SPIELE}>"), 22));
    wait_for_painted(&mut h, "Schau in");
    wait_until_idle(&mut h);
    // The chip lies right of the channel list's row of the same name.
    let chip = h
        .query_all_by_role_and_label(Role::Link, "spiele")
        .map(|link| link.rect())
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .expect("the chip");
    press_at(&mut h, chip.center());
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{SPIELE}"));
}

/// Without a text, whoever may write one is asked for it, nobody else, and
/// not on a v0.29 server, which has none (remove in v0.31).
#[test]
fn a_missing_text_asks_only_those_who_may_write_it() {
    let _config = TempConfig::new("welcome-missing");
    let (mut h, _api, _) = opened(false, "", Value::Null);
    wait_until_idle(&mut h);
    assert!(h.query_by_label(ADD).is_none());
    drop(h);

    let old = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = launcher(&old, &format!("/s/{HOME}"));
    wait_until_idle(&mut h);
    assert!(h.query_by_label(ADD).is_none());
    drop(h);

    let (mut h, _api, _) = opened(true, "", Value::Null);
    click_role(&mut h, Role::Button, ADD);
    wait_for_path(&mut h, &format!("/s/{HOME}/settings"));
}

/// Written with a name for a channel, saved as its token, shown as typed;
/// saved empty, it is gone.
#[test]
fn the_text_is_written_in_the_settings() {
    let _config = TempConfig::new("welcome-settings");
    let (mut h, _api, held) = opened(true, "/settings", Value::Null);
    wait_for_label(&mut h, "Servername");
    wait_until_idle(&mut h);
    let save = |h: &mut Harness| {
        click_node(h, "the save", |h| {
            h.query_all_by_role_and_label(Role::Button, "Speichern")
                .find(|n| !n.accesskit_node().is_disabled())
                .map(id_of)
        });
    };
    field(&h).focus();
    h.run_steps(2);
    field(&h).type_text("**Hallo**, schau in #spiele");
    h.run_steps(2);
    wait_for_painted(&mut h, "Vorschau");
    // Enter breaks the line, as in any form's text.
    h.key_press(egui::Key::End);
    field(&h).type_text(" vorbei");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    field(&h).type_text("Bis dann");
    h.run_steps(2);
    assert!(h.state_mut().app().expect("the app").nav().unsaved());
    save(&mut h);
    wait_for(&mut h, "the save", |_| held.lock().sent.len() == 1);
    let wire = format!("**Hallo**, schau in <#{SPIELE}> vorbei\nBis dann");
    assert_eq!(held.lock().sent, [wire]);
    gone(&mut h, "Zurücksetzen");
    let shown = field(&h).accesskit_node().value();
    assert_eq!(
        shown.as_deref(),
        Some("**Hallo**, schau in #spiele vorbei\nBis dann")
    );

    field(&h).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    wait_for_label(&mut h, "Zurücksetzen");
    save(&mut h);
    wait_for(&mut h, "the save", |_| held.lock().sent.len() == 2);
    assert_eq!(held.lock().sent[1], "");
}

/// Too long, it is not sent, and the reason stands under the field.
#[test]
fn a_text_over_the_limit_is_not_saved() {
    let _config = TempConfig::new("welcome-limit");
    let (mut h, _api, held) = opened(true, "/settings", says("Hallo", 22));
    wait_for_label(&mut h, "Servername");
    wait_until_idle(&mut h);
    field(&h).focus();
    h.run_steps(2);
    field(&h).type_text(&"a".repeat(2001));
    wait_for_painted(&mut h, "/ 2000 Zeichen");
    click_node(&mut h, "the save", |h| {
        h.query_all_by_role_and_label(Role::Button, "Speichern")
            .find(|n| !n.accesskit_node().is_disabled())
            .map(id_of)
    });
    wait_until_idle(&mut h);
    assert!(held.lock().sent.is_empty());
    let node = field(&h);
    let about = node.accesskit_node().description().unwrap_or_default();
    assert!(about.contains("zu lang"), "{about}");
    click_role(&mut h, Role::Button, "Zurücksetzen");
    gone(&mut h, "Zurücksetzen");
    assert_eq!(field(&h).accesskit_node().value().as_deref(), Some("Hallo"));
}
