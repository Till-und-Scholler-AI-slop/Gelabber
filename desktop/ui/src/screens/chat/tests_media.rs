//! A media channel's gallery and an open post's files (GEL-276).

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use super::tests_forums::{
    Board, HILFE, Harness, card, facts, first_message, open_menu, page_of, post_id, wrote,
};
use super::tests_new_post::{open, sent};
use crate::app::testkit::{
    ALLGEMEIN, Dropped, HOME, click, focused_label, pressable, wait_for, wait_for_label,
    wait_for_path, wait_until_idle,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{painted, wait_for_painted};
use crate::screens::settings::prefs;

const UNTITLED: &str = "Beitrag von Jonas";
const TROLL: &str = "00000000-0000-4000-8000-00000000007e";
const FILE_MISSING: &str = "Hänge mindestens eine Datei an.";
const PUBLISH: &str = "Veröffentlichen";

fn file(n: u8, name: &str, content_type: &str) -> Value {
    json!({"id": first_message(n), "filename": name, "content_type": content_type, "size": 2048})
}

/// A media channel with these posts, the first the most recently active.
fn gallery(posts: Vec<(&str, Vec<Value>)>) -> Board {
    let cards = posts.into_iter().zip(1..).map(|((title, media), n)| {
        let mut post = card(n, title, i64::from(n));
        post["files"] = json!(media.len());
        post["media"] = json!(media);
        post
    });
    let mut board = Board::new(cards.collect());
    board.forum["kind"] = json!("media");
    board
}

/// A tile's line: titled, without a title, and with a spoiler.
fn mixed() -> Board {
    let mut spoiler = file(63, "ende.mp3", "audio/mpeg");
    spoiler["spoiler"] = json!(true);
    let mut board = gallery(vec![
        (
            "Urlaub",
            vec![
                file(61, "strand.zip", "application/zip"),
                file(62, "berg.pdf", "application/pdf"),
                file(64, "see.zip", "application/zip"),
            ],
        ),
        ("", vec![file(65, "rezept.pdf", "application/pdf")]),
        ("Das Ende", vec![spoiler]),
    ]);
    board.posts[0]["reply_count"] = json!(3);
    board.posts[2]["closed"] = json!(true);
    board
}

#[test]
fn a_tile_shows_the_first_file_the_title_and_the_replies() {
    let _config = TempConfig::new("media-tiles");
    let (_board, api, harness) = mixed().open_forum("Urlaub");
    assert!(api.asked(&format!(
        "GET /api/channels/{HILFE}/posts?sort=activity&limit=50"
    )));
    assert_eq!(facts(&harness, "Urlaub"), "strand.zip, 3 Antworten");
    assert!(painted(&harness, "strand.zip") && painted(&harness, "+2"));
    assert_eq!(facts(&harness, UNTITLED), "rezept.pdf, 0 Antworten");
    assert!(!painted(&harness, UNTITLED));
    assert_eq!(
        facts(&harness, "Das Ende"),
        "Geschlossen, Spoiler, 0 Antworten"
    );
    assert!(painted(&harness, "Spoiler") && !painted(&harness, "ende.mp3"));
}

#[test]
fn a_channel_marked_spoiler_covers_every_tile_until_spoilers_show() {
    let _config = TempConfig::new("media-covered");
    let mut board = mixed();
    board.forum["content_warning"] = json!("spoiler");
    let (_board, _api, mut harness) = board.open_forum("Urlaub");
    assert_eq!(facts(&harness, "Urlaub"), "Spoiler, 3 Antworten");
    assert!(!painted(&harness, "strand.zip"));
    prefs::update(&harness.ctx.clone(), |p| {
        p.spoilers = prefs::Spoilers::Always;
    });
    harness.run_steps(2);
    assert_eq!(facts(&harness, "Urlaub"), "strand.zip, 3 Antworten");
    assert!(painted(&harness, "ende.mp3"));
}

#[test]
fn the_arrow_keys_lead_through_the_grid_and_enter_opens() {
    let _config = TempConfig::new("media-keys");
    let (_board, _api, mut harness) = mixed().open_forum("Urlaub");
    harness.get_by_role_and_label(Role::Link, "Urlaub").focus();
    harness.run_steps(2);
    let mut press = |key: Key| {
        harness.key_press(key);
        harness.run_steps(2);
        focused_label(&harness)
    };
    assert_eq!(press(Key::ArrowRight).as_deref(), Some(UNTITLED));
    assert_eq!(press(Key::End).as_deref(), Some("Das Ende"));
    assert_eq!(press(Key::ArrowRight).as_deref(), Some("Das Ende"));
    assert_eq!(press(Key::ArrowLeft).as_deref(), Some(UNTITLED));
    // The grid is one stop: Tab leaves it, Shift+Tab comes back to the tile.
    let after = press(Key::Tab);
    assert!(!["Urlaub", UNTITLED, "Das Ende"].contains(&after.as_deref().unwrap_or("")));
    harness.key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
    harness.run_steps(2);
    assert_eq!(focused_label(&harness).as_deref(), Some(UNTITLED));
    harness.key_press(Key::Enter);
    wait_for_path(&mut harness, &page_of(2));
}

#[test]
fn a_post_shows_its_files_one_at_a_time_above_the_replies() {
    let _config = TempConfig::new("media-post");
    let (_board, _api, mut harness) = mixed().open(&page_of(1));
    wait_for_label(&mut harness, "1 / 3");
    wait_for_painted(&mut harness, "Weiß jemand Rat?");
    let shown = |h: &Harness, name: &str| h.query_by_label_contains(name).is_some();
    assert!(shown(&harness, "strand.zip") && !shown(&harness, "berg.pdf"));
    // The first message says how many they are, and does not repeat them.
    assert!(painted(&harness, "3 Dateien"));
    click(&mut harness, "Nächste Datei");
    wait_for_label(&mut harness, "2 / 3");
    assert!(shown(&harness, "berg.pdf") && !shown(&harness, "strand.zip"));
    click(&mut harness, "Vorherige Datei");
    click(&mut harness, "Vorherige Datei");
    wait_for_label(&mut harness, "3 / 3");
    assert!(shown(&harness, "see.zip"));
}

#[test]
fn a_blocked_persons_files_stay_hidden() {
    let _config = TempConfig::new("media-blocked");
    let mut board = mixed();
    board.posts[0]["author"] = json!({"id": TROLL, "name": "Troll", "avatar_url": null});
    let (_board, _api, mut harness) = board.open_forum("Urlaub");
    assert_eq!(
        facts(&harness, "Urlaub"),
        "Beitrag einer blockierten Person, 3 Antworten"
    );
    assert!(!painted(&harness, "strand.zip"));
    click(&mut harness, "Urlaub");
    wait_for_path(&mut harness, &page_of(1));
    wait_for_label(&mut harness, "Zurück zu hilfe");
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("1 / 3").is_none());
    assert!(!painted(&harness, "strand.zip"));
}

#[test]
fn a_new_post_needs_a_file_but_no_title() {
    let config = TempConfig::new("media-new");
    let (board, _api, mut harness) = open(mixed());
    harness.get_by_role_and_label(Role::TextInput, "Titel (optional)");
    assert!(!pressable(&harness, PUBLISH), "a picture is needed");
    harness.key_press(Key::Enter);
    wait_for_painted(&mut harness, FILE_MISSING);
    assert!(!painted(&harness, "Titel: "));
    assert!(sent(&board).is_none());

    let path = config.dir.join("liste.txt");
    std::fs::write(&path, "Würfel").unwrap();
    let dropped = std::sync::Arc::new(Dropped(path));
    harness.input_mut().dropped_files.push(dropped);
    wait_for_painted(&mut harness, "liste.txt");
    assert!(!painted(&harness, FILE_MISSING));
    wait_until_idle(&mut harness);
    click(&mut harness, PUBLISH);
    wait_for_path(&mut harness, &page_of(90));
    let body = sent(&board).expect("the post");
    assert_eq!((&body["title"], &body["content"]), (&json!(""), &json!("")));
    assert_eq!(body["attachment_ids"], json!([first_message(80)]));
}

#[test]
fn without_the_right_to_send_files_there_is_no_new_post() {
    let _config = TempConfig::new("media-no-files");
    let mut board = mixed();
    board.permissions.retain(|p| *p != "send_files");
    let (_board, _api, harness) = board.open_forum("Urlaub");
    harness.get_by_label("Du darfst hier keine Dateien senden.");
    let new = harness.get_by_role_and_label(Role::Button, "Neuer Beitrag");
    assert!(new.accesskit_node().is_disabled());
}

#[test]
fn a_posts_title_can_be_taken_away() {
    let _config = TempConfig::new("media-untitle");
    let mut board = mixed();
    let lena = crate::app::testkit::LENA;
    board.posts[0]["author"] = json!({"id": lena, "name": "Lena", "avatar_url": null});
    let (board, _api, mut harness) = board.open(&page_of(1));
    wait_for_label(&mut harness, "1 / 3");
    wait_until_idle(&mut harness);
    open_menu(&mut harness);
    wait_for_label(&mut harness, "Titel ändern");
    click(&mut harness, "Titel ändern");
    wait_for_label(&mut harness, "Titel (optional)");
    harness
        .get_by_role_and_label(Role::TextInput, "Titel (optional)")
        .focus();
    harness.step();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    harness.step();
    harness.key_press(Key::Backspace);
    harness.run_steps(2);
    click(&mut harness, "Speichern");
    wait_for(&mut harness, "the dialog to close", |h| {
        h.query_by_label("Titel (optional)").is_none()
    });
    let body = wrote(&board, &format!("PATCH /posts/{}", post_id(1)));
    assert_eq!(body, Some(json!({"title": ""})));
    wait_for_label(&mut harness, "Beitrag von Lena");
}

/// That a title has the words says what it is, so before its forum's content
/// notice (GEL-264) is confirmed the search leaves it out, and a message's
/// hit names the forum alone. Confirmed, both show at once.
#[test]
fn a_search_leaves_out_titles_behind_an_unconfirmed_notice() {
    let _config = TempConfig::new("media-search");
    let mut board = mixed();
    board.forum["content_warning"] = json!("adult");
    board.unconfirmed = true;
    let (_board, api, mut harness) = board.open(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Nachschlagen");
    wait_until_idle(&mut harness);
    click(&mut harness, "Nachschlagen");
    wait_for(&mut harness, "the field with the keyboard", |h| {
        focused_label(h).as_deref() == Some("Suchen")
    });
    harness.event(egui::Event::Text("urlaub".into()));
    wait_for_painted(
        &mut harness,
        "Wird erst angezeigt, wenn du den Kanal öffnest.",
    );
    for left_out in ["Urlaub", "Wie viele Karten?"] {
        assert!(!painted(&harness, left_out), "{left_out}");
    }

    api.gateway.push(json!({"op": "ca", "s": HOME, "c": HILFE}));
    wait_for_painted(&mut harness, "hilfe › Wie viele Karten?");
    assert!(painted(&harness, "Urlaub"));
}
