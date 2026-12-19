//! The composer's helpers (GEL-340) against the stand-in API: the mention
//! list, the question before `@everyone`, "s/old/new" and "+👍".

use std::sync::Arc;

use egui::Key;
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, EPOCH, FakeApi, HOME, LENA, Reply, click, focused_label, launcher, wait_for,
    wait_for_label, wait_until, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
/// The server's own emoji "fest", "party" until it was renamed.
const EMOJI: &str = "0190f7a2-0000-7000-8000-0000000000e1";
const FIELD: &str = "Nachricht an #allgemein";

fn message(n: u64, author: &str, content: &str) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000001{n:02}"),
        "channel_id": ALLGEMEIN,
        "author": {"id": author, "name": if author == LENA { "Lena" } else { "Jonas" }, "avatar_url": null},
        "content": content,
        "created_at": format!("2026-11-05T16:{n:02}:00Z"),
        "edited_at": null,
        "revision": 0,
        "created_order": n,
    })
}

/// #allgemein of a server with `members` people, Lena among them: two more
/// are called "Tom". What the app writes lands in the second as
/// "METHOD /path body".
fn api(members: u64, history: Vec<Value>) -> (FakeApi, Arc<Mutex<Vec<String>>>) {
    answering(members, history, None)
}

/// [`api`]; an edit is answered once `hold` says so or its sender goes.
fn answering(
    members: u64,
    history: Vec<Value>,
    hold: Option<std::sync::mpsc::Receiver<()>>,
) -> (FakeApi, Arc<Mutex<Vec<String>>>) {
    let hold = Mutex::new(hold);
    let written = Arc::new(Mutex::new(Vec::new()));
    let log = written.clone();
    let api = FakeApi::with_gateway(true, move |method, path, body| {
        if path == format!("/channels/{ALLGEMEIN}/messages") && method == "GET" {
            return Some(Reply::json(json!({"messages": history, "has_more": false})));
        }
        if path == "/users/me/blocks" && method == "GET" {
            return Some(Reply::json(json!([])));
        }
        let of_messages = path.starts_with("/messages/") || path.ends_with("/messages");
        if of_messages && method != "GET" {
            log.lock().push(format!("{method} {path} {body}"));
            if method == "PATCH"
                && let Some(hold) = &*hold.lock()
            {
                let _ = hold.recv();
            }
            let body: Value = serde_json::from_str(body).unwrap_or_default();
            let mut answer = history
                .iter()
                .find(|m| path.contains(m["id"].as_str().expect("an id")))
                .cloned()
                .unwrap_or_else(|| message(59, LENA, ""));
            answer["revision"] = json!(1);
            answer["nonce"] = body["nonce"].clone();
            if body["content"].is_string() {
                answer["content"] = body["content"].clone();
            }
            return Some(Reply::json(answer));
        }
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply.body.get_mut("permissions") {
            *list = json!(["send_messages", "add_reactions", "mention_everyone"]);
            reply.body["emoji"] = json!([{
                "id": EMOJI,
                "name": "fest",
                "url": "/api/server-emoji/fest",
                "uploader_id": null,
                "created_at": "2026-12-19T10:00:00Z",
            }]);
        }
        if let Some(list) = reply.body.get_mut("members").and_then(|m| m.as_array_mut()) {
            for n in 1..members {
                let mut member = list[0].clone();
                member["user_id"] = json!(format!("00000000-0000-4000-8000-0000000010{n:02}"));
                let (name, username) = match n {
                    1 => ("Tom".to_owned(), "tom".to_owned()),
                    2 => ("Tom".to_owned(), "tom.b".to_owned()),
                    _ => (format!("Person {n}"), format!("person{n}")),
                };
                member["name"] = json!(name);
                member["username"] = json!(username);
                member["role"] = json!("member");
                list.push(member);
            }
        }
        Some(reply)
    });
    (api, written)
}

fn open(api: &FakeApi) -> Harness {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, FIELD);
    wait_for(&mut harness, "the subscription", |_| {
        api.gateway.subscribed(HOME, Some(ALLGEMEIN))
    });
    click(&mut harness, FIELD);
    harness
}

fn write(harness: &mut Harness, text: &str) {
    harness.event(egui::Event::Text(text.into()));
    harness.run_steps(3);
}

fn press(harness: &mut Harness, key: Key) {
    harness.key_press(key);
    harness.run_steps(3);
}

fn draft(harness: &Harness) -> String {
    let chat = super::chat_state(&harness.ctx);
    let chat = chat.lock();
    let mut drafts = chat.composers.values().map(|c| c.draft.clone());
    drafts.next().unwrap_or_default()
}

fn texts(harness: &Harness) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let shapes = &harness.output().shapes;
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

#[test]
fn the_mention_list_tells_two_people_of_one_name_apart() {
    let _config = TempConfig::new("helpers-list");
    let (api, _) = api(5, Vec::new());
    let mut harness = open(&api);
    write(&mut harness, "@");
    let painted = texts(&harness);
    let times = |text: &str| painted.iter().filter(|t| *t == text).count();
    assert_eq!([times("@Tom"), times("@tom"), times("@tom.b")], [2, 1, 1]);
    assert_eq!([times("@Person 3"), times("@person3")], [1, 0]);
    assert!(times(&crate::initials::initials("Tom")) >= 2);
}

#[test]
fn everyone_asks_first_in_a_large_server() {
    let _config = TempConfig::new("helpers-everyone");
    let (api, written) = api(26, Vec::new());
    let mut harness = open(&api);
    write(&mut harness, "Essen ist da @everyone ");
    press(&mut harness, Key::Enter);
    wait_for_label(&mut harness, "Das benachrichtigt 25 Personen.");
    assert!(written.lock().is_empty());

    press(&mut harness, Key::Escape);
    let asks = |h: &Harness| h.query_by_label_contains("Das benachrichtigt").is_some();
    assert!(!asks(&harness));
    assert_eq!(draft(&harness), "Essen ist da @everyone ");
    assert_eq!(focused_label(&harness).as_deref(), Some(FIELD));
    press(&mut harness, Key::Enter);
    click(&mut harness, "Bearbeiten");
    harness.run_steps(3);
    assert!(!asks(&harness));
    assert_eq!(focused_label(&harness).as_deref(), Some(FIELD));
    assert!(written.lock().is_empty());

    press(&mut harness, Key::Enter);
    assert!(asks(&harness));
    press(&mut harness, Key::Enter);
    wait_for(&mut harness, "the message", |_| !written.lock().is_empty());
    assert!(written.lock()[0].contains("Essen ist da @everyone"));
    assert!(!asks(&harness));
    assert_eq!(draft(&harness), "");
    assert_eq!(focused_label(&harness).as_deref(), Some(FIELD));
}

/// Only Enter asks again, not the old text back in the field.
#[test]
fn an_edit_drops_the_question() {
    let _config = TempConfig::new("helpers-dropped");
    let (api, written) = api(26, Vec::new());
    let mut harness = open(&api);
    write(&mut harness, "@everyone ");
    press(&mut harness, Key::Enter);
    let asks = |h: &Harness| h.query_by_label_contains("Das benachrichtigt").is_some();
    assert!(asks(&harness));
    click(&mut harness, FIELD);
    press(&mut harness, Key::End);
    write(&mut harness, "x");
    press(&mut harness, Key::Backspace);
    assert_eq!(draft(&harness), "@everyone ");
    assert!(!asks(&harness));
    assert!(written.lock().is_empty());
}

/// The Enter that asked, held down, does not send; writing on drops the
/// question.
#[test]
fn a_held_enter_does_not_answer_the_question() {
    let _config = TempConfig::new("helpers-held");
    let (api, written) = api(26, Vec::new());
    let mut harness = open(&api);
    write(&mut harness, "@everyone ");
    for repeat in [false, true, true, true] {
        harness.event(egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
    }
    let asks = |h: &Harness| h.query_by_label_contains("Das benachrichtigt").is_some();
    assert!(asks(&harness));
    click(&mut harness, FIELD);
    write(&mut harness, "hallo");
    assert!(!asks(&harness));
    wait_until_idle(&mut harness);
    assert!(written.lock().is_empty());
}

#[test]
fn here_counts_who_is_online() {
    let _config = TempConfig::new("helpers-here");
    let (api, written) = api(30, Vec::new());
    let mut harness = open(&api);
    write(&mut harness, "@here ");
    press(&mut harness, Key::Enter);
    wait_for_label(&mut harness, "Das benachrichtigt bis zu 29 Personen.");
    press(&mut harness, Key::Escape);
    let online =
        |n: u8| json!({"u": format!("00000000-0000-4000-8000-0000000010{n:02}"), "st": "o"});
    api.gateway.push(json!({
        "op": "p", "s": HOME, "ep": EPOCH, "snap": [{"u": LENA, "st": "o"}, online(3), online(4)]
    }));
    wait_until(&mut harness, "the presence", |h| {
        let home = HOME.parse().expect("an id");
        let app = h.state_mut().app().expect("the app");
        app.client().with_state(|s| s.presence.contains_key(&home))
    });
    press(&mut harness, Key::Enter);
    wait_for_label(&mut harness, "Das benachrichtigt 2 Personen.");
    assert!(written.lock().is_empty());
}

#[test]
fn a_small_server_does_not_ask() {
    let _config = TempConfig::new("helpers-small");
    let (api, written) = api(25, Vec::new());
    let mut harness = open(&api);
    write(&mut harness, "@everyone ");
    press(&mut harness, Key::Enter);
    wait_for(&mut harness, "the message", |_| !written.lock().is_empty());
}

#[test]
fn a_replacement_edits_my_last_message() {
    let _config = TempConfig::new("helpers-replace");
    let history = vec![
        message(1, LENA, "Ich komme um acht"),
        message(2, LENA, "Bis glecih, glecih"),
        message(3, JONAS, "glecih?"),
    ];
    let (api, written) = api(5, history);
    let mut harness = open(&api);
    write(&mut harness, "s/glecih/gleich");
    press(&mut harness, Key::Enter);
    wait_for(&mut harness, "the edit", |_| !written.lock().is_empty());
    wait_until_idle(&mut harness);
    let edit = "PATCH /messages/00000000-0000-4000-8000-000000000102 ";
    assert_eq!(
        *written.lock(),
        [format!(r#"{edit}{{"content":"Bis gleich, glecih"}}"#)]
    );
    assert_eq!(draft(&harness), "");
}

/// The server answers no edit: the second builds on the first.
#[test]
fn a_second_replacement_keeps_the_first_one_on_its_way() {
    let _config = TempConfig::new("helpers-replace-twice");
    let (hold, held) = std::sync::mpsc::channel();
    let (api, written) = answering(5, vec![message(1, LENA, "helo wrld")], Some(held));
    let mut harness = open(&api);
    for (n, text) in [(1, "s/helo/hello"), (2, "s/wrld/world")] {
        write(&mut harness, text);
        press(&mut harness, Key::Enter);
        wait_for(&mut harness, "the edit", |_| written.lock().len() == n);
    }
    assert!(written.lock()[1].ends_with(r#"{"content":"hello world"}"#));
    drop(hold);
}

#[test]
fn a_replacement_without_a_match_says_so_and_stays() {
    let _config = TempConfig::new("helpers-no-match");
    let (api, written) = api(
        5,
        vec![message(1, LENA, "Hallo"), message(2, JONAS, "Moin")],
    );
    let mut harness = open(&api);
    for (text, why) in [
        (
            "s/Moin/Hi",
            "Nichts geändert: Dieser Text steht nicht in deiner letzten Nachricht.",
        ),
        (
            "s/Hallo/",
            "Nichts geändert: Die Nachricht wäre danach leer.",
        ),
    ] {
        write(&mut harness, text);
        press(&mut harness, Key::Enter);
        wait_for_label(&mut harness, why);
        assert_eq!(draft(&harness), text);
        let composer = super::chat_state(&harness.ctx);
        composer
            .lock()
            .composers
            .values_mut()
            .for_each(|c| c.clear_draft());
        harness.run_steps(2);
    }
    wait_until_idle(&mut harness);
    assert!(written.lock().is_empty());
}

#[test]
fn a_plus_and_an_emoji_react_to_the_newest_message() {
    let _config = TempConfig::new("helpers-react");
    let (api, written) = api(
        5,
        vec![message(1, LENA, "Hallo"), message(2, JONAS, "Moin")],
    );
    let mut harness = open(&api);
    write(&mut harness, "+:tada:");
    press(&mut harness, Key::Enter);
    wait_for(&mut harness, "the reaction", |_| !written.lock().is_empty());
    assert_eq!(
        *written.lock(),
        ["PUT /messages/00000000-0000-4000-8000-000000000102/reactions/%F0%9F%8E%89 "]
    );
    assert_eq!(draft(&harness), "");
    // "+1" is a message.
    write(&mut harness, "+1");
    press(&mut harness, Key::Enter);
    wait_for(&mut harness, "the message", |_| written.lock().len() == 2);
    assert!(written.lock()[1].starts_with("POST "));
}

#[test]
fn a_reaction_given_twice_stays() {
    let _config = TempConfig::new("helpers-react-twice");
    let mut newest = message(1, JONAS, "Moin");
    newest["reactions"] = json!([{"emoji": "👍", "user_ids": [LENA]}]);
    let (api, written) = api(5, vec![newest]);
    let mut harness = open(&api);
    write(&mut harness, "+👍");
    press(&mut harness, Key::Enter);
    wait_until_idle(&mut harness);
    assert_eq!(draft(&harness), "");
    assert!(written.lock().is_empty());
}

#[test]
fn a_text_command_knows_the_servers_own_emoji() {
    let _config = TempConfig::new("helpers-own-emoji");
    let party = format!("<:party:{EMOJI}>");
    let mut mine = message(1, LENA, &format!("bis {party}"));
    mine["reactions"] = json!([{"emoji": party, "user_ids": [JONAS]}]);
    let (api, written) = api(5, vec![mine]);
    let mut harness = open(&api);
    write(&mut harness, "+:fest:");
    press(&mut harness, Key::Enter);
    wait_for(&mut harness, "the reaction", |_| !written.lock().is_empty());
    let reaction = written.lock()[0].clone();
    assert!(reaction.starts_with("PUT "), "{reaction}");
    assert!(reaction.contains("party"), "{reaction}");
    write(&mut harness, "s/:fest:/dann");
    press(&mut harness, Key::Enter);
    wait_for(&mut harness, "the edit", |_| written.lock().len() == 2);
    assert!(written.lock()[1].ends_with(r#"{"content":"bis dann"}"#));
}
