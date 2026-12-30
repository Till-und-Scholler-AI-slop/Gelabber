//! "Neuer Beitrag" (GEL-272): what the dialog asks for, sends and keeps.

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::files;
use super::tests_forums::{Board, HILFE, Harness, first_message, page_of, tag_id, three, wrote};
use crate::app::testkit::{
    Dropped, EPOCH, HOME, Reply, click, click_role_now, pressable, wait_for, wait_for_label,
    wait_for_path, wait_until_idle,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{painted, wait_for_painted};
use crate::screens::shell::dialogs;

const POST: &str = "Veröffentlichen";
const TEXT_MISSING: &str = "Schreib einen Text oder hänge eine Datei an.";
const TAG_MISSING: &str = "Wähle mindestens einen Tag.";

pub(super) fn open(
    board: Board,
) -> (
    std::sync::Arc<Mutex<Board>>,
    crate::app::testkit::FakeApi,
    Harness,
) {
    let shown = board.posts[0]["title"].as_str().unwrap().to_owned();
    let (board, api, mut harness) = board.open_forum(&shown);
    click(&mut harness, "Neuer Beitrag");
    wait_for_label(&mut harness, POST);
    (board, api, harness)
}

fn write(harness: &mut Harness, role: Role, label: &str, text: &str) {
    harness.get_by_role_and_label(role, label).focus();
    harness.step();
    harness.event(egui::Event::Text(text.into()));
    harness.run_steps(2);
}

fn write_title(harness: &mut Harness, text: &str) {
    write(harness, Role::TextInput, "Titel", text);
}

fn write_text(harness: &mut Harness, text: &str) {
    write(harness, Role::MultilineTextInput, "Text", text);
}

pub(super) fn sent(board: &Mutex<Board>) -> Option<Value> {
    wrote(board, &format!("POST /channels/{HILFE}/posts"))
}

/// In the smallest window the title, the text, both tools and the buttons
/// are all inside it, and the post still goes out.
#[test]
fn the_dialog_fits_the_smallest_window() {
    let _config = TempConfig::new("new-post-small");
    let (board, _api, mut harness) = open(three());
    let size = egui::vec2(480.0, 360.0);
    harness.set_size(size);
    wait_until_idle(&mut harness);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    for (role, label) in [
        (Role::TextInput, "Titel"),
        (Role::MultilineTextInput, "Text"),
        (Role::Button, "Emoji einfügen"),
        (Role::Button, "Datei anhängen"),
        (Role::Button, POST),
    ] {
        let at = harness.get_by_role_and_label(role, label).rect();
        assert!(window.contains_rect(at), "{label} at {at}");
    }
    write_title(&mut harness, "Wo ist der Drucker?");
    write_text(&mut harness, "Im Keller war er nicht.");
    click(&mut harness, POST);
    wait_for(&mut harness, "the post", |_| sent(&board).is_some());
}

#[test]
fn a_new_post_goes_out_with_its_tags_and_opens() {
    let _config = TempConfig::new("new-post");
    let (board, _api, mut harness) = open(three());
    // The guideline stands over the fields.
    let guideline = harness.get_all_by_label("Leitfaden").last().unwrap().rect();
    let title = harness.get_by_role_and_label(Role::TextInput, "Titel");
    assert!(guideline.bottom() < title.rect().top());

    write_title(&mut harness, "  Wo ist der Drucker?  ");
    write_text(&mut harness, "Im Keller war er **nicht**.");
    // The dialog's chip, over the filter's of the same name.
    let chip = harness.get_all_by_label("Regeln").last().unwrap();
    chip.click();
    harness.run_steps(2);
    click(&mut harness, POST);
    wait_for_path(&mut harness, &page_of(90));
    wait_for(&mut harness, "the dialog to close", |h| {
        h.query_by_label(POST).is_none()
    });

    let mut body = sent(&board).expect("the post");
    let nonce = body["nonce"].take();
    assert!(
        nonce
            .as_str()
            .is_some_and(|n| n.parse::<uuid::Uuid>().is_ok())
    );
    assert_eq!(
        body,
        json!({
            "title": "Wo ist der Drucker?", "content": "Im Keller war er **nicht**.",
            "tag_ids": [tag_id(2)], "nonce": null,
        })
    );
}

#[test]
fn what_is_missing_is_said_at_its_field() {
    let _config = TempConfig::new("new-post-missing");
    let mut board = three();
    board.forum["require_tag"] = json!(true);
    let (board, _api, mut harness) = open(board);
    // Said before the first try, too.
    harness.get_by_label(TAG_MISSING);
    // Nothing to press before all of it is there; Enter says why.
    assert!(!pressable(&harness, POST));
    harness.key_press(egui::Key::Enter);
    wait_for_painted(&mut harness, TEXT_MISSING);
    assert!(painted(&harness, "Titel: "));
    let refused = harness.get_by_label(TAG_MISSING);
    assert_eq!(refused.accesskit_node().role(), Role::Alert);
    assert!(sent(&board).is_none());

    write_title(&mut harness, "Frage");
    write_text(&mut harness, "Wie?");
    for text in [TEXT_MISSING, "Titel: "] {
        assert!(!painted(&harness, text), "{text}");
    }
    assert!(!pressable(&harness, POST), "the tag is still missing");
    harness.get_all_by_label("Regeln").last().unwrap().click();
    harness.run_steps(2);
    assert!(pressable(&harness, POST));
}

/// The text stays, and a second try of the same post cannot make two.
#[test]
fn a_refused_post_stays_and_is_sent_again_as_the_same_one() {
    let _config = TempConfig::new("new-post-refused");
    let mut board = three();
    board.refuse = Some(Reply::error(403, "forbidden"));
    let (board, _api, mut harness) = open(board);
    write_title(&mut harness, "Frage");
    write_text(&mut harness, "Wie?");
    click(&mut harness, POST);
    wait_for_label(&mut harness, "Dafür fehlt dir das Recht.");
    let first = sent(&board).expect("the first try");
    board.lock().writes.clear();

    click(&mut harness, POST);
    wait_for_path(&mut harness, &page_of(90));
    assert_eq!(sent(&board), Some(first));
}

/// A moderator deleted the tag, and the app has not heard of it.
#[test]
fn a_tag_deleted_meanwhile_is_named_and_left_out_of_the_next_try() {
    let _config = TempConfig::new("new-post-tag-gone");
    let (board, _api, mut harness) = open(three());
    write_title(&mut harness, "Frage");
    write_text(&mut harness, "Wie?");
    let chip = harness.get_all_by_label("Regeln").last().unwrap();
    chip.click();
    harness.run_steps(2);
    {
        let mut board = board.lock();
        let tags = board.forum["tags"].as_array_mut().unwrap();
        tags.retain(|tag| tag["id"] != json!(tag_id(2)));
        board.refuse = Some(Reply::status(
            422,
            json!({"error": "validation_failed", "message": "", "fields": {"tag_ids": "invalid"}}),
        ));
    }
    click(&mut harness, POST);
    wait_for_label(&mut harness, "Ein gewählter Tag wurde inzwischen gelöscht.");
    wait_for(&mut harness, "the forum's tags as they are", |h| {
        h.query_all_by_label("Regeln").next().is_none()
    });
    board.lock().writes.clear();

    click(&mut harness, POST);
    wait_for_path(&mut harness, &page_of(90));
    assert_eq!(sent(&board).expect("the post").get("tag_ids"), None);
}

#[test]
fn closing_asks_once_something_is_written() {
    let _config = TempConfig::new("new-post-close");
    let (_board, _api, mut harness) = open(three());
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the empty dialog to close", |h| {
        h.query_by_label(POST).is_none()
    });

    click(&mut harness, "Neuer Beitrag");
    wait_for_label(&mut harness, POST);
    write_title(&mut harness, "Frage");
    harness.key_press(Key::Escape);
    wait_for_label(&mut harness, "Änderungen verwerfen?");
    harness.get_by_label(POST);
}

/// In a server of more than 25, as the composer asks (GEL-340).
#[test]
fn everyone_asks_before_the_post_goes_out() {
    let _config = TempConfig::new("new-post-everyone");
    let mut board = three().allowed("mention_everyone");
    board.crowd = 26;
    let (board, _api, mut harness) = open(board);
    let asks = |h: &Harness| h.query_by_label_contains("Das benachrichtigt").is_some();
    write_title(&mut harness, "Essen");
    write_text(&mut harness, "Es gibt Suppe @everyone ");
    click(&mut harness, POST);
    wait_for_label(&mut harness, "Das benachrichtigt 26 Personen.");
    // Esc answers the question alone; the dialog neither closes nor asks.
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(!asks(&harness));
    assert!(harness.query_by_label("Änderungen verwerfen?").is_none());
    // Writing on drops it.
    click(&mut harness, POST);
    harness.run_steps(3);
    assert!(asks(&harness));
    write_text(&mut harness, "da");
    assert!(!asks(&harness));
    assert!(sent(&board).is_none());

    click(&mut harness, POST);
    harness.run_steps(3);
    assert!(asks(&harness));
    harness.key_press(Key::Enter);
    wait_for_path(&mut harness, &page_of(90));
    let content = sent(&board).expect("the post")["content"].clone();
    assert!(content.as_str().unwrap().contains("@everyone"));
}

/// A file alone is enough, and it goes to the forum the post is for.
#[test]
fn a_dropped_file_goes_with_the_post() {
    let config = TempConfig::new("new-post-file");
    let (board, _api, mut harness) = open(three());
    let file = config.dir.join("liste.txt");
    std::fs::write(&file, "Würfel").unwrap();
    let dropped = std::sync::Arc::new(Dropped(file));
    harness.input_mut().dropped_files.push(dropped);
    wait_for_painted(&mut harness, "liste.txt");
    write_title(&mut harness, "Meine Liste");
    wait_until_idle(&mut harness);
    click(&mut harness, POST);
    wait_for_path(&mut harness, &page_of(90));
    let upload = wrote(&board, &format!("POST /channels/{HILFE}/attachments"));
    assert_eq!(upload.expect("the upload")["filename"], "liste.txt");
    let body = sent(&board).expect("the post");
    assert_eq!(body["content"], "");
    assert_eq!(body["attachment_ids"], json!([first_message(80)]));
}

/// The dialog with "liste.txt" attached.
fn open_with_file(
    board: Board,
    config: &TempConfig,
) -> (
    std::sync::Arc<Mutex<Board>>,
    crate::app::testkit::FakeApi,
    Harness,
) {
    let (board, api, mut harness) = open(board);
    let file = config.dir.join("liste.txt");
    std::fs::write(&file, "Würfel").unwrap();
    let dropped = std::sync::Arc::new(Dropped(file));
    harness.input_mut().dropped_files.push(dropped);
    wait_for_painted(&mut harness, "liste.txt");
    write_title(&mut harness, "Meine Liste");
    wait_until_idle(&mut harness);
    (board, api, harness)
}

/// However the dialog goes while the files are on their way, the post it was
/// for is not published behind the author's back.
#[test]
fn a_post_whose_dialog_goes_during_the_upload_is_not_published() {
    type Leave = fn(&mut Harness, &Mutex<Board>, &crate::app::testkit::FakeApi);
    let leave: [(&str, Leave); 3] = [
        ("cancel", |h, _, _| {
            click_role_now(h, Role::Button, "Abbrechen");
        }),
        ("discard", |h, _, _| {
            h.key_press(Key::Escape);
            wait_for_label(h, "Änderungen verwerfen?");
            click_role_now(h, Role::Button, "Verwerfen");
        }),
        ("the forum is hidden", |_, board, api| {
            board.lock().forum = Value::Null;
            api.gateway.push(json!({
                "op": "e", "t": "e", "s": HOME, "n": 1, "ep": EPOCH, "d": {"k": "a"},
            }));
        }),
    ];
    for (way, leave) in leave {
        let config = TempConfig::new("new-post-stopped");
        let board = three();
        let uploads = board.uploads.clone();
        let held = uploads.lock();
        let (board, api, mut harness) = open_with_file(board, &config);
        click(&mut harness, POST);
        wait_for(&mut harness, "the upload", |_| {
            api.asked_starting("PUT /upload/")
        });
        leave(&mut harness, &board, &api);
        wait_for(&mut harness, "the dialog to close", |h| {
            h.query_by_label("Titel").is_none()
        });
        drop(held);
        wait_until_idle(&mut harness);
        assert_eq!(sent(&board), None, "{way}");
    }
}

/// A large file, or one on a slow disk.
#[test]
fn a_post_waits_for_a_file_that_is_still_read() {
    let _config = TempConfig::new("new-post-reading");
    let (board, _api, mut harness) = open(three());
    let file = files::Loading::default();
    let reading = file.clone();
    dialogs::with_new_post(&harness.ctx, |draft| draft.reads(reading));
    write_title(&mut harness, "Meine Liste");
    write_text(&mut harness, "Hier ist sie");
    assert!(harness.query_by_label(POST).is_none());
    let busy = harness.get_by_role_and_label(Role::Button, "Wird geladen …");
    assert!(busy.accesskit_node().is_disabled());
    // Enter in the title publishes, too.
    harness
        .get_by_role_and_label(Role::TextInput, "Titel")
        .focus();
    harness.step();
    harness.key_press(Key::Enter);
    wait_until_idle(&mut harness);
    assert_eq!(sent(&board), None);

    *file.lock() = Some((vec![files::text_file("Würfel")], Vec::new()));
    wait_for_label(&mut harness, POST);
    click(&mut harness, POST);
    wait_for_path(&mut harness, &page_of(90));
    let body = sent(&board).expect("the post");
    assert_eq!(body["attachment_ids"], json!([first_message(80)]));
}

/// The dialog has no field for the files, so the line over the buttons says
/// what the server has against them.
#[test]
fn what_the_server_has_against_the_files_is_said() {
    for (fields, said) in [
        (
            json!({"size": "too_long"}),
            "Die Datei ist zu groß (max. 25 MB).",
        ),
        (
            json!({"filename": "invalid"}),
            "Dateiname: ungültige Angabe.",
        ),
        (
            json!({"attachment_ids": "invalid"}),
            "Datei nicht hochgeladen.",
        ),
        (json!({"attachment_ids.0": "mismatch"}), "liste.txt: "),
    ] {
        let config = TempConfig::new("new-post-files-refused");
        let mut board = three();
        board.refuse = Some(Reply::status(
            422,
            json!({"error": "validation_failed", "message": "", "fields": fields}),
        ));
        let (_board, _api, mut harness) = open_with_file(board, &config);
        click(&mut harness, POST);
        wait_for(&mut harness, said, |h| {
            h.query_all_by_role(Role::Alert)
                .any(|n| n.accesskit_node().label().is_some_and(|l| l.contains(said)))
        });
        harness.get_by_label(POST);
    }
}
