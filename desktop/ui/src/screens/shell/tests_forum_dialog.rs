//! A forum in the channel dialog (GEL-272): the kind, its guideline and its
//! tags.

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use crate::app::testkit::{HOME, click, click_role, wait_for, wait_for_label, wait_until_idle};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::painted;
use crate::screens::chat::tests_forums::{Board, HILFE, Harness, tag_id, three, wrote};

const ADD_TAG: &str = "Tag hinzufügen";
const TAG_NAME: &str = "Name des Tags";

fn manager() -> Board {
    three().allowed("manage_channels")
}

fn open_new(harness: &mut Harness) {
    let server = HOME.parse().expect("id");
    super::dialogs::open_channel(&harness.ctx.clone(), server, None, None);
    wait_for_label(harness, "Schreiben");
}

fn open_edit(harness: &mut Harness) {
    let row = harness.get_by_role_and_label(Role::Link, "hilfe, 2 ungelesene Benachrichtigungen");
    row.click_secondary();
    harness.run_steps(4);
    click(harness, "Kanal bearbeiten");
    wait_for_label(harness, ADD_TAG);
}

fn write(harness: &mut Harness, field: impl Fn(&Harness) -> egui::accesskit::NodeId, text: &str) {
    let id = field(harness);
    harness.get_by(|n| n.locate().0 == id).focus();
    harness.step();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.step();
    harness.event(egui::Event::Text(text.into()));
    harness.run_steps(3);
}

fn name(harness: &Harness) -> egui::accesskit::NodeId {
    crate::app::testkit::id_of(harness.get_by_role_and_label(Role::TextInput, "Name"))
}

/// The field of the tag in row `row`, from the top.
fn tag(row: usize) -> impl Fn(&Harness) -> egui::accesskit::NodeId {
    move |harness| {
        let mut rows = harness.query_all_by_role_and_label(Role::TextInput, TAG_NAME);
        crate::app::testkit::id_of(rows.nth(row).expect("the row"))
    }
}

/// Enter in the name: the button can lie below the window's edge.
fn submit(harness: &mut Harness) {
    harness
        .get_by_role_and_label(Role::TextInput, "Name")
        .focus();
    harness.step();
    harness.key_press(egui::Key::Enter);
    harness.step();
}

fn saved(harness: &mut Harness) {
    wait_for(harness, "the dialog to close", |h| {
        h.query_by_label(ADD_TAG).is_none()
    });
    wait_until_idle(harness);
}

#[test]
fn a_server_without_forums_offers_none() {
    let _config = TempConfig::new("forum-kind");
    let mut board = manager();
    board.has_forums = false;
    let (_board, _api, mut harness) = board.open(&format!("/s/{HOME}"));
    wait_for_label(&mut harness, "allgemein");
    wait_until_idle(&mut harness);
    open_new(&mut harness);
    let offered: Vec<String> = harness
        .query_all_by_role(Role::RadioButton)
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    assert_eq!(offered, ["Text", "Sprache"]);
}

#[test]
fn a_new_forum_is_made_with_its_tags() {
    let _config = TempConfig::new("forum-create");
    let mut board = manager();
    board.forum["tags"] = json!([]);
    let (board, _api, mut harness) = board.open(&format!("/s/{HOME}"));
    wait_for_label(&mut harness, "allgemein");
    wait_until_idle(&mut harness);
    open_new(&mut harness);
    click_role(&mut harness, Role::RadioButton, "Forum");
    wait_for_label(&mut harness, ADD_TAG);
    assert!(painted(&harness, "Leitfaden"));
    write(&mut harness, name, "Fragen und Ideen");
    harness.get_by_label(ADD_TAG).focus();
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    write(&mut harness, tag(0), "Frage");
    submit(&mut harness);
    saved(&mut harness);

    let body = wrote(&board, &format!("POST /servers/{HOME}/channels")).expect("the forum");
    assert_eq!(
        (&body["name"], &body["kind"]),
        (&json!("Fragen und Ideen"), &json!("forum"))
    );
    let created = wrote(&board, &format!("POST /channels/{HILFE}/tags"));
    assert_eq!(created, Some(json!({"name": "Frage", "emoji": null})));
}

/// It has what a forum has: the guideline and tags (GEL-276).
#[test]
fn a_media_channel_is_offered_beside_the_forum() {
    let _config = TempConfig::new("media-create");
    let (board, _api, mut harness) = manager().open(&format!("/s/{HOME}"));
    wait_for_label(&mut harness, "allgemein");
    wait_until_idle(&mut harness);
    open_new(&mut harness);
    click_role(&mut harness, Role::RadioButton, "Medien");
    wait_for_label(&mut harness, ADD_TAG);
    assert!(painted(&harness, "Leitfaden"));
    write(&mut harness, name, "Clips");
    submit(&mut harness);
    saved(&mut harness);
    let body = wrote(&board, &format!("POST /servers/{HOME}/channels")).expect("the channel");
    assert_eq!(body["kind"], json!("media"));
}

#[test]
fn a_forums_tags_are_saved_with_its_dialog() {
    let _config = TempConfig::new("forum-tags");
    let (board, _api, mut harness) = manager().open_forum("Mein Mikrofon knackt");
    open_edit(&mut harness);
    write(&mut harness, tag(0), "Regeln");
    submit(&mut harness);
    // Two of one name.
    wait_for_label(&mut harness, "Diesen Tag gibt es schon.");
    assert!(
        board
            .lock()
            .writes
            .iter()
            .all(|(line, _)| !line.contains("tag"))
    );

    write(&mut harness, tag(0), "Ton");
    click(&mut harness, "„Regeln“ entfernen");
    harness.run_steps(2);
    submit(&mut harness);
    saved(&mut harness);
    let renamed = wrote(&board, &format!("PATCH /forum-tags/{}", tag_id(1)));
    assert_eq!(renamed, Some(json!({"name": "Ton"})));
    let removed = wrote(&board, &format!("DELETE /forum-tags/{}", tag_id(2)));
    assert_eq!(removed, Some(Value::Null));
    // The filter over the posts follows.
    wait_for_label(&mut harness, "🎧 Ton");
    assert!(harness.query_by_label("Regeln").is_none());
}

#[test]
fn two_tags_trade_their_names_in_one_save() {
    let _config = TempConfig::new("forum-tags-trade");
    let (board, _api, mut harness) = manager().open_forum("Mein Mikrofon knackt");
    open_edit(&mut harness);
    write(&mut harness, tag(0), "Regeln");
    write(&mut harness, tag(1), "Technik");
    submit(&mut harness);
    saved(&mut harness);
    let board = board.lock();
    let names = ["/forum/tags/0/name", "/forum/tags/1/name"];
    let forum = json!({"forum": board.forum});
    let names = names.map(|at| forum.pointer(at).cloned().unwrap());
    assert_eq!(names, [json!("Regeln"), json!("Technik")]);
}
