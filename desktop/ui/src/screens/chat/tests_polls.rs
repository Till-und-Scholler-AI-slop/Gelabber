//! Polls (GEL-90) in the running app against the stand-in API.

use std::sync::Arc;

use chrono::{Duration, Utc};
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, EPOCH, FakeApi, HOME, LENA, Reply, SPIELE, click, click_role, focused_label,
    launcher, painted_texts, wait_for, wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const DM: &str = "00000000-0000-4000-8000-0000000000e5";
const ALL: &[&str] = &["send_messages", "send_files", "add_reactions"];
const DRAFT: &str = "Nachricht an #allgemein";

type App = Harness<'static, Launcher>;

/// What the stand-in holds and what it is to refuse.
#[derive(Default)]
struct Room {
    messages: Vec<Value>,
    rights: Vec<&'static str>,
    /// Lena blocks Jonas.
    blocks: bool,
    /// The answer to the next write instead of doing it.
    refuse: Option<(u16, Value)>,
    /// The polls it was sent, refused ones too.
    sent: Vec<Value>,
}

#[derive(Clone)]
struct Server(Arc<Mutex<Room>>);

impl Server {
    fn new(messages: Vec<Value>, rights: &[&'static str]) -> Self {
        Self(Arc::new(Mutex::new(Room {
            messages,
            rights: rights.to_vec(),
            ..Room::default()
        })))
    }

    fn refuse(&self, status: u16, error: Value) {
        self.0.lock().refuse = Some((status, error));
    }

    fn start(&self) -> FakeApi {
        let room = self.0.clone();
        FakeApi::with_gateway(true, move |method, path, body| {
            room.lock().answer(method, path, body)
        })
    }

    fn open(&self, api: &FakeApi) -> App {
        let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, DRAFT);
        wait_until_idle(&mut harness);
        harness
    }
}

impl Room {
    fn answer(&mut self, method: &str, path: &str, body: &str) -> Option<Reply> {
        if matches!(method, "PUT" | "DELETE" | "POST")
            && (path.contains("/poll/") || path.ends_with("/messages"))
        {
            if path.ends_with("/messages") {
                self.sent.push(serde_json::from_str(body).ok()?);
            }
            if let Some((status, error)) = self.refuse.take() {
                return Some(Reply::status(status, error));
            }
        }
        if let Some(rest) = path.strip_prefix("/messages/") {
            let (id, act) = rest.split_once("/poll/")?;
            let message = self.messages.iter_mut().find(|m| m["id"] == id)?;
            if act == "end" {
                message["poll"]["ended_at"] = json!(Utc::now());
            } else {
                let index: usize = act.strip_prefix("votes/")?.parse().ok()?;
                if method == "GET" {
                    return Some(Reply::json(json!({"voters": [
                        {"id": JONAS, "name": "Jonas", "avatar_url": null},
                        {"id": LENA, "name": "Lena", "avatar_url": null},
                    ]})));
                }
                vote(&mut message["poll"], index, method == "PUT");
            }
            message["revision"] = json!(message["revision"].as_i64()? + 1);
            return Some(Reply::json(message.clone()));
        }
        match (method, path) {
            ("GET", "/users/me/blocks") if self.blocks => Some(Reply::json(json!([
                {"id": JONAS, "name": "Jonas", "created_at": "2026-01-01T00:00:00Z"}
            ]))),
            ("GET", "/dms") => Some(Reply::json(json!([self.dm()]))),
            ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(self.dm())),
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(
                json!({"messages": self.messages, "has_more": false}),
            )),
            ("POST", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let sent = self.sent.last()?;
                let mut created = poll(90, LENA, &[], json!([]));
                created["content"] = sent["poll"]["question"].clone();
                created["nonce"] = sent["nonce"].clone();
                self.messages.push(created.clone());
                Some(Reply::status(201, created))
            }
            _ => {
                let mut reply = workspace(method, path)?;
                if let Some(list) = reply.body.get_mut("permissions") {
                    let list = list.as_array_mut()?;
                    list.extend(self.rights.iter().map(|right| json!(right)));
                }
                Some(reply)
            }
        }
    }

    /// A message request of Lena's.
    fn dm(&self) -> Value {
        json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null},
            "last_message": null,
            "request": {"incoming": false, "remaining": 3},
        })
    }
}

/// Lena's vote as the API counts it.
fn vote(poll: &mut Value, index: usize, add: bool) {
    let mut mine: Vec<usize> = serde_json::from_value(poll["mine"].clone()).expect("mine");
    let before = mine.clone();
    if add && poll["multiple"] == false {
        mine.clear();
    }
    mine.retain(|i| *i != index);
    if add {
        mine.push(index);
    }
    let count = |list: &[usize], i| i64::from(list.contains(&i));
    for (i, answer) in poll["answers"]
        .as_array_mut()
        .expect("answers")
        .iter_mut()
        .enumerate()
    {
        let votes = answer["votes"].as_i64().expect("votes");
        answer["votes"] = json!(votes + count(&mine, i) - count(&before, i));
    }
    let people = poll["voters"].as_i64().expect("voters");
    let one = |list: &[usize]| i64::from(!list.is_empty());
    poll["voters"] = json!(people + one(&mine) - one(&before));
    poll["mine"] = json!(mine);
}

fn id(n: usize) -> String {
    format!("00000000-0000-4000-8000-0000000001{n:02}")
}

fn message(n: usize, author: &str, content: &str) -> Value {
    json!({
        "id": id(n), "channel_id": ALLGEMEIN,
        "author": {"id": author, "name": if author == LENA { "Lena" } else { "Jonas" },
                   "avatar_url": null},
        "content": content,
        "created_at": format!("2026-12-05T16:{:02}:00Z", n % 60),
        "edited_at": null, "revision": 0, "created_order": n,
    })
}

/// A running poll "Essen?" with Pizza, Pasta and Salat, `votes` for each and
/// as many voters.
fn poll(n: usize, author: &str, votes: &[i64], mine: Value) -> Value {
    let answers: Vec<Value> = ["Pizza", "Pasta", "Salat"]
        .iter()
        .enumerate()
        .map(|(i, text)| json!({"text": text, "votes": votes.get(i).unwrap_or(&0)}))
        .collect();
    let mut message = message(n, author, "Essen?");
    message["poll"] = json!({
        "answers": answers, "multiple": false, "voters": votes.iter().sum::<i64>(),
        "ends_at": Utc::now() + Duration::hours(47), "ended_at": null, "mine": mine,
    });
    message
}

/// The named answers and whether each is pressed.
fn pressed(harness: &App, labels: &[&str]) -> Vec<bool> {
    labels
        .iter()
        .map(|label| {
            let node = harness.get_by_role_and_label(Role::Button, label);
            node.accesskit_node().toggled() == Some(Toggled::True)
        })
        .collect()
}

/// Whether the field `label` is described by `note`, its error or hint.
fn says(harness: &App, label: &str, note: &str) -> bool {
    let field = harness.get_by_role_and_label(Role::TextInput, label);
    field.accesskit_node().description().as_deref() == Some(note)
}

fn count(harness: &Harness<'_, Launcher>, text: &str) -> usize {
    harness.query_all_by_label_contains(text).count()
}

fn gone(harness: &mut App, label: &'static str) {
    wait_for(harness, label, |h| h.query_by_label(label).is_none());
    wait_until_idle(harness);
}

fn write(harness: &mut App, text: &str) {
    harness.event(egui::Event::Text(text.into()));
    harness.run_steps(2);
}

fn press(harness: &mut App, key: egui::Key) {
    harness.key_press(key);
    harness.run_steps(3);
}

#[test]
fn a_click_votes_another_moves_the_vote_and_a_second_takes_it_back() {
    let _config = TempConfig::new("poll-vote");
    let server = Server::new(vec![poll(1, JONAS, &[1, 1], json!([]))], ALL);
    let api = server.start();
    let mut harness = server.open(&api);
    harness.get_by_label("Wähle eine Antwort");
    harness.get_by_label("Noch 2 Tage, 2 Personen haben abgestimmt");
    assert!(harness.query_by_label("Umfrage beenden").is_none());
    let before = [
        "Pizza, 1 Stimme, 50 %",
        "Pasta, 1 Stimme, 50 %",
        "Salat, 0 Stimmen, 0 %",
    ];
    assert_eq!(pressed(&harness, &before), [false; 3]);

    click_role(&mut harness, Role::Button, before[0]);
    wait_for_label(&mut harness, "Noch 2 Tage, 3 Personen haben abgestimmt");
    let pizza = ["Pizza, 2 Stimmen, 67 %", "Pasta, 1 Stimme, 33 %"];
    assert_eq!(pressed(&harness, &pizza), [true, false]);

    click_role(&mut harness, Role::Button, pizza[1]);
    wait_for_label(&mut harness, "Pasta, 2 Stimmen, 67 %");
    let pasta = ["Pizza, 1 Stimme, 33 %", "Pasta, 2 Stimmen, 67 %"];
    assert_eq!(pressed(&harness, &pasta), [false, true]);

    click_role(&mut harness, Role::Button, pasta[1]);
    wait_for_label(&mut harness, "Noch 2 Tage, 2 Personen haben abgestimmt");
    wait_until_idle(&mut harness);
    assert_eq!(pressed(&harness, &before), [false; 3]);
    let path = |i| format!("/messages/{}/poll/votes/{i}", id(1));
    assert!(api.saw(&format!("PUT {}", path(1))));
    assert!(api.saw(&format!("DELETE {}", path(1))));
}

#[test]
fn a_refused_vote_goes_back_and_says_why() {
    let _config = TempConfig::new("poll-refused");
    let server = Server::new(vec![poll(1, JONAS, &[1, 1], json!([1]))], ALL);
    server.refuse(
        422,
        json!({"error": "validation_failed", "fields": {"poll": "ended"}}),
    );
    let api = server.start();
    let mut harness = server.open(&api);
    click_role(&mut harness, Role::Button, "Pizza, 1 Stimme, 50 %");
    wait_for(&mut harness, "the reason", |h| {
        h.query_by_label_contains(
            "Deine Stimme wurde nicht gespeichert. Diese Umfrage ist beendet.",
        )
        .is_some()
    });
    let labels = ["Pizza, 1 Stimme, 50 %", "Pasta, 1 Stimme, 50 %"];
    assert_eq!(pressed(&harness, &labels), [false, true]);
}

#[test]
fn without_the_right_to_react_only_my_vote_can_be_taken_back() {
    let _config = TempConfig::new("poll-no-right");
    let server = Server::new(
        vec![poll(1, JONAS, &[1, 1], json!([1]))],
        &["send_messages"],
    );
    let api = server.start();
    let mut harness = server.open(&api);
    let pizza = harness.get_by_role_and_label(Role::Button, "Pizza, 1 Stimme, 50 %");
    assert!(pizza.accesskit_node().is_disabled());
    click_role(&mut harness, Role::Button, "Pasta, 1 Stimme, 50 %");
    wait_for_label(&mut harness, "Noch 2 Tage, 1 Person hat abgestimmt");
    let pasta = harness.get_by_role_and_label(Role::Button, "Pasta, 0 Stimmen, 0 %");
    assert!(pasta.accesskit_node().is_disabled());
}

#[test]
fn an_ended_poll_names_every_answer_that_won_and_takes_no_vote() {
    let _config = TempConfig::new("poll-ended");
    let ended = |n, votes: &[i64]| {
        let mut message = poll(n, LENA, votes, json!([]));
        message["poll"]["ended_at"] = json!("2026-12-06T12:00:00Z");
        message
    };
    let mut running = poll(4, LENA, &[], json!([]));
    running["poll"]["multiple"] = json!(true);
    // Plain text, marks and tokens included.
    running["content"] = json!("**Wann** <@1> :smile:?");
    let server = Server::new(
        vec![
            ended(1, &[3, 1]),
            ended(2, &[2, 2, 1]),
            ended(3, &[]),
            running,
        ],
        ALL,
    );
    let api = server.start();
    let mut harness = server.open(&api);
    harness.set_size(egui::vec2(1280.0, 1600.0));
    wait_until_idle(&mut harness);
    for label in [
        "Pizza, 3 Stimmen, 75 %, Gewonnen",
        "Pasta, 1 Stimme, 25 %",
        "Pizza, 2 Stimmen, 40 %, Gewonnen",
        "Pasta, 2 Stimmen, 40 %, Gewonnen",
        "Salat, 1 Stimme, 20 %",
    ] {
        let answer = harness.get_by_role_and_label(Role::Button, label);
        assert!(answer.accesskit_node().is_disabled(), "{label}");
    }
    harness.get_by_label("Beendet, 4 Personen haben abgestimmt");
    harness.get_by_label("Beendet");
    // The running one: the only hint and the only way to end one.
    harness.get_by_label("Mehrere Antworten möglich");
    harness.get_by_label("Noch 2 Tage");
    harness.get_by_role_and_label(Role::Button, "Umfrage beenden");
    harness.get_by_role_and_label(Role::Label, "**Wann** <@1> :smile:?");
}

#[test]
fn the_author_ends_a_poll_after_a_question() {
    let _config = TempConfig::new("poll-end");
    let server = Server::new(vec![poll(1, LENA, &[1], json!([]))], ALL);
    let api = server.start();
    let mut harness = server.open(&api);
    let request = format!("POST /messages/{}/poll/end", id(1));
    click_role(&mut harness, Role::Button, "Umfrage beenden");
    wait_for_label(&mut harness, "Umfrage beenden?");
    press(&mut harness, egui::Key::Escape);
    gone(&mut harness, "Umfrage beenden?");
    assert!(!api.saw(&request));

    click_role(&mut harness, Role::Button, "Umfrage beenden");
    wait_for_label(&mut harness, "Umfrage beenden?");
    crate::app::testkit::click_last(&mut harness, Role::Button, "Umfrage beenden");
    wait_for_label(&mut harness, "Beendet, 1 Person hat abgestimmt");
    assert!(api.saw(&request));
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Umfrage beenden").is_none());
}

/// The pointer on an answer's share says how many chose it and who, without
/// a click; it goes with the pointer.
#[test]
fn the_pointer_on_a_share_shows_who_voted() {
    let _config = TempConfig::new("poll-peek");
    let server = Server::new(vec![poll(1, JONAS, &[2], json!([0]))], ALL);
    let api = server.start();
    let mut harness = server.open(&api);
    let count = "2 Stimmen, 100 %, Stimmen für „Pizza“";
    let says = |h: &Harness<'_, Launcher>, words: &str| {
        let texts = painted_texts(h);
        texts.iter().any(|(text, _)| text.contains(words))
    };
    assert!(!says(&harness, "2 Stimmen"));
    let share = harness.get_by_role_and_label(Role::Button, count).rect();
    harness.hover_at(share.center());
    wait_for(&mut harness, "the names", |h| {
        says(h, "2 Stimmen") && says(h, "Jonas und")
    });
    assert!(harness.query_by_role(Role::Dialog).is_none());
    harness.hover_at(egui::pos2(4.0, 4.0));
    wait_for(&mut harness, "them to go", |h| !says(h, "2 Stimmen"));
}

#[test]
fn the_count_shows_who_voted_with_blocked_people_folded() {
    let _config = TempConfig::new("poll-voters");
    let server = Server::new(vec![poll(1, LENA, &[2], json!([0]))], ALL);
    server.0.lock().blocks = true;
    let api = server.start();
    let mut harness = server.open(&api);
    let count = "2 Stimmen, 100 %, Stimmen für „Pizza“";
    click_role(&mut harness, Role::Button, count);
    wait_for_label(&mut harness, "Blockierte Person");
    harness.get_by_role_and_label(Role::Heading, "Stimmen für „Pizza“");
    assert!(harness.query_by_label("Jonas").is_none());
    click(&mut harness, "Anzeigen");
    wait_for_label(&mut harness, "Jonas");
    press(&mut harness, egui::Key::Escape);
    gone(&mut harness, "Jonas");
    assert_eq!(focused_label(&harness).as_deref(), Some(count));
}

/// "/poll" to the poll in the list: the fields one after another, what the
/// button waits for, and an error that keeps the dialog as it was.
#[test]
fn a_poll_is_made_in_the_dialog() {
    let _config = TempConfig::new("poll-create");
    let server = Server::new(vec![message(1, LENA, "Hallo")], ALL);
    let api = server.start();
    let mut harness = server.open(&api);
    let create = |h: &App| {
        h.get_by_role_and_label(Role::Button, "Erstellen")
            .accesskit_node()
            .is_disabled()
    };
    write(&mut harness, "/poll  Was   essen wir?");
    press(&mut harness, egui::Key::Enter);
    wait_for_label(&mut harness, "Antwort hinzufügen");
    wait_until_idle(&mut harness);
    assert_eq!(focused_label(&harness).as_deref(), Some("Frage"));
    press(&mut harness, egui::Key::Enter);
    write(&mut harness, "Pizza");
    assert!(create(&harness));
    press(&mut harness, egui::Key::Enter);
    assert_eq!(focused_label(&harness).as_deref(), Some("Antwort 2"));
    let long = "x".repeat(56);
    write(&mut harness, &long);
    assert!(says(&harness, "Antwort 2", "Antwort: zu lang."));
    assert!(create(&harness));
    press(&mut harness, egui::Key::Backspace);
    // From the last field Enter goes nowhere; the third one stays empty.
    press(&mut harness, egui::Key::Enter);
    assert_eq!(focused_label(&harness).as_deref(), Some("Antwort 2"));
    click(&mut harness, "Antwort hinzufügen");
    wait_for_label(&mut harness, "Antwort 3 entfernen");
    assert_eq!(focused_label(&harness).as_deref(), Some("Antwort 3"));
    assert!(harness.query_by_label("Antwort 2 entfernen").is_none());

    server.refuse(403, json!({"error": "forbidden"}));
    click_role(&mut harness, Role::Button, "Erstellen");
    wait_for(&mut harness, "the error", |h| {
        h.query_by_label("Dafür fehlt dir die Berechtigung.")
            .is_some()
    });
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Erstellen");
    gone(&mut harness, "Antwort hinzufügen");
    harness.get_by_role_and_label(Role::Label, "Was essen wir?");
    let sent = server.0.lock().sent.clone();
    assert_eq!(
        sent[0]["poll"],
        json!({"question": "Was essen wir?", "answers": ["Pizza", "x".repeat(55)],
               "multiple": false, "duration_hours": 24})
    );
    // The same poll again, not a second one.
    assert_eq!((sent.len(), &sent[0]), (2, &sent[1]));
    assert!(sent[0]["nonce"].is_string());
}

#[test]
fn the_paperclip_offers_a_file_and_a_poll_and_the_draft_stays() {
    let _config = TempConfig::new("poll-menu");
    let server = Server::new(vec![], ALL);
    let api = server.start();
    let mut harness = server.open(&api);
    write(&mut harness, "Gleich");
    click_role(&mut harness, Role::Button, "Anhängen");
    wait_for(&mut harness, "the menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Umfrage")
            .is_some()
    });
    wait_until_idle(&mut harness);
    assert_eq!(focused_label(&harness).as_deref(), Some("Datei"));
    press(&mut harness, egui::Key::Escape);
    wait_until_idle(&mut harness);
    assert_eq!(focused_label(&harness).as_deref(), Some("Anhängen"));
    click_role(&mut harness, Role::Button, "Anhängen");
    wait_until_idle(&mut harness);
    press(&mut harness, egui::Key::ArrowDown);
    assert_eq!(focused_label(&harness).as_deref(), Some("Umfrage"));
    press(&mut harness, egui::Key::Enter);
    wait_for_label(&mut harness, "Antwort hinzufügen");
    click_role(&mut harness, Role::Button, "Abbrechen");
    gone(&mut harness, "Antwort hinzufügen");
    assert_eq!(focused_label(&harness).as_deref(), Some("Anhängen"));
    let draft = harness.get_by_label(DRAFT).accesskit_node().value();
    assert_eq!(draft.as_deref(), Some("Gleich"));
}

#[test]
fn without_the_right_to_send_files_the_menu_has_only_the_poll() {
    let _config = TempConfig::new("poll-menu-no-files");
    let server = Server::new(vec![], &["send_messages"]);
    let api = server.start();
    let mut harness = server.open(&api);
    click_role(&mut harness, Role::Button, "Anhängen");
    wait_for(&mut harness, "the menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Umfrage")
            .is_some()
    });
    assert!(harness.query_by_label("Datei").is_none());
}

#[test]
fn a_message_request_offers_none() {
    let _config = TempConfig::new("poll-none");
    let server = Server::new(vec![poll(1, JONAS, &[1], json!([]))], ALL);
    let api = server.start();
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    wait_for_label(&mut harness, "Nachricht an @Jonas");
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Anhängen").is_none());
}

#[test]
fn a_preview_names_the_poll_and_reads_the_line() {
    let (names, channels) = Default::default();
    let said = |message: Value| {
        let message = serde_json::from_value(message).expect("a message");
        super::poll::one_line(&message, &names, &channels)
    };
    let mut marked = poll(1, LENA, &[], json!([]));
    marked["content"] = json!("**Wann** <@1>?");
    assert_eq!(said(marked), "Umfrage: **Wann** <@1>?");
    let mut unknown = message(2, LENA, "Someone joined the server.");
    unknown["system"] = json!({"kind": "joined", "params": {}});
    assert_eq!(said(unknown), "Someone joined the server.");
    assert_eq!(said(message(3, LENA, "**Hallo**")), "Hallo");
}

/// The line of a poll's end names the winner in the reader's language, leads
/// to the poll, and tells nobody: the message after it does.
#[test]
fn the_line_of_the_result_is_quiet_and_leads_to_the_poll() {
    let _config = TempConfig::new("poll-line");
    let line = |n, channel: &str| {
        let mut line = message(n, JONAS, "Poll ended: Essen?");
        line["channel_id"] = json!(channel);
        line["system"] = json!({"kind": "poll_ended",
                                "params": {"question": "Essen?", "winners": ["Pizza"]}});
        line["reply"] = json!({"id": id(1), "deleted": false, "has_poll": true, "excerpt": "Essen?",
                               "author": {"id": LENA, "name": "Lena"}});
        line
    };
    let mut answer = message(3, JONAS, "Schade");
    answer["reply"] = line(0, ALLGEMEIN)["reply"].clone();
    let server = Server::new(
        vec![poll(1, LENA, &[1], json!([])), line(2, ALLGEMEIN), answer],
        ALL,
    );
    let api = server.start();
    let mut harness = server.open(&api);
    let said = "Die Umfrage „Essen?“ ist beendet. Gewonnen hat „Pizza“.";
    let lines = count(&harness, said);
    assert!(lines > 0);
    click(&mut harness, "Umfrage ansehen");
    wait_until_idle(&mut harness);

    wait_for(&mut harness, "the subscription", |_| {
        api.gateway.subscribed(HOME, None)
    });
    let mut loud = message(5, "00000000-0000-4000-8000-00000000007d", "Spielt wer mit?");
    loud["channel_id"] = json!(SPIELE);
    for (n, message) in [(1, line(4, SPIELE)), (2, loud)] {
        api.gateway.push(json!({
            "op": "e", "t": "c", "s": HOME, "c": SPIELE, "n": n, "ep": EPOCH,
            "i": message["id"], "d": message, "r": 0,
        }));
    }
    wait_for(&mut harness, "the next message's toast", |h| {
        count(h, "Spielt wer mit?") > 0
    });
    wait_until_idle(&mut harness);
    assert_eq!(count(&harness, said), lines);
}
