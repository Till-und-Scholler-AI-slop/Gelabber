//! Forwarding a message (GEL-151) in the running app against the stand-in
//! API: the menu entry, the dialog, and how a forwarded message shows.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_last, click_role, eventually,
    focused_label, launcher, wait_for, wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const MIA: &str = "00000000-0000-4000-8000-000000000038";
const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
const DM_MIA: &str = "00000000-0000-4000-8000-0000000000e5";
const DM_JONAS: &str = "00000000-0000-4000-8000-0000000000e6";
const DM_KURT: &str = "00000000-0000-4000-8000-0000000000e7";
const DIALOG: &str = "Weiterleiten";
const SEARCH: &str = "Kanal oder Person suchen";

/// What was posted: the channel and the body.
type Posts = Arc<Mutex<Vec<(String, Value)>>>;

fn id(n: u64) -> String {
    format!("00000000-0000-4000-8000-0000000001{n:02}")
}

fn message(n: u64, author: &str, content: &str) -> Value {
    json!({
        "id": id(n), "channel_id": ALLGEMEIN,
        "author": {"id": author, "name": if author == LENA { "Lena" } else { "Mia" }},
        "content": content, "created_at": format!("2026-11-05T16:{n:02}:00Z"),
        "edited_at": null, "revision": 0, "created_order": n,
    })
}

fn forwarded(mut message: Value, origin: Value) -> Value {
    message["forward"] = json!({"created_at": "2026-11-03T08:15:00Z", "origin": origin});
    message
}

/// Why the stand-in turns a post down, by what was posted so far.
type Refuses = fn(&[(String, Value)]) -> Option<Reply>;

/// Lena in #allgemein with `history`, two DMs and one with someone she
/// blocks.
fn open(
    name: &str,
    history: Vec<Value>,
    refuses: Refuses,
) -> (TempConfig, FakeApi, Harness<'static, Launcher>, Posts) {
    let config = TempConfig::new(name);
    let posts = Posts::default();
    let log = posts.clone();
    let last = history.last().unwrap()["content"].clone();
    let api = FakeApi::start(true, move |method, path, body| {
        let dm = |id: &str, name: &str, blocked: bool| {
            json!({
                "id": id, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z", "blocked": blocked,
                "peer": {"id": id.replace("0000000000e", "00000000003"), "name": name},
            })
        };
        let channel = path
            .strip_prefix("/channels/")
            .and_then(|rest| rest.strip_suffix("/messages"));
        match (method, path, channel) {
            ("GET", "/dms", _) => Some(Reply::json(json!([
                dm(DM_MIA, "Mia", false),
                dm(DM_JONAS, "Jonas", false),
                dm(DM_KURT, "Kurt", true),
            ]))),
            ("GET", _, Some(ALLGEMEIN)) => {
                Some(Reply::json(json!({"messages": history, "has_more": false})))
            }
            ("POST", _, Some(channel)) => {
                let body: Value = serde_json::from_str(body).unwrap();
                let mut log = log.lock();
                log.push((channel.to_owned(), body.clone()));
                if let Some(refusal) = refuses(&log) {
                    return Some(refusal);
                }
                let mut sent = message(50 + log.len() as u64, LENA, "Kopie");
                sent["channel_id"] = json!(channel);
                sent["nonce"] = body["nonce"].clone();
                Some(Reply::json(sent))
            }
            _ => {
                let mut reply = workspace(method, path)?;
                if let Some(list) = reply.body.get_mut("permissions") {
                    *list = json!(["send_messages", "send_files"]);
                }
                Some(reply)
            }
        }
    });
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut h, last.as_str().unwrap());
    wait_until_idle(&mut h);
    (config, api, h, posts)
}

fn takes_all(_: &[(String, Value)]) -> Option<Reply> {
    None
}

fn menu(h: &mut Harness<'_, Launcher>, message: &str) -> Vec<String> {
    h.get_by_label(message).click_secondary();
    wait_for(h, "the menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Kopieren")
            .is_some()
    });
    let items = h.query_all_by_role(Role::MenuItem);
    items.filter_map(|n| n.accesskit_node().label()).collect()
}

/// The dialog for `message`, its lists loaded.
fn forward(h: &mut Harness<'_, Launcher>, message: &str) {
    menu(h, message);
    click_role(h, Role::MenuItem, "Weiterleiten");
    wait_for(h, "the dialog's list", |h| option(h, "#musik").is_some());
}

fn option<'a>(h: &'a Harness<'_, Launcher>, label: &'a str) -> Option<egui_kittest::Node<'a>> {
    h.query_by_role_and_label(Role::ListBoxOption, label)
}

fn chosen(h: &Harness<'_, Launcher>, label: &str) -> bool {
    option(h, label).unwrap().accesskit_node().toggled() == Some(Toggled::True)
}

fn dialog_open(h: &Harness<'_, Launcher>) -> bool {
    h.query_by_role_and_label(Role::Heading, DIALOG).is_some()
}

fn poll() -> Value {
    let mut poll = message(2, LENA, "Essen?");
    poll["poll"] = json!({
        "answers": [{"text": "Pizza", "votes": 0}, {"text": "Pasta", "votes": 0}],
        "multiple": false, "voters": 0, "ends_at": "2099-01-01T00:00:00Z", "ended_at": null,
    });
    poll
}

#[test]
fn the_menu_offers_to_forward_what_can_be_forwarded() {
    let copy = forwarded(message(3, LENA, "Weitergesagt"), Value::Null);
    let history = vec![message(1, LENA, "Hallo"), poll(), copy];
    let (_config, _api, mut h, _) = open("forward-menu", history, takes_all);
    let items = menu(&mut h, "Hallo");
    let at = |item: &str| items.iter().position(|i| i == item);
    assert_eq!(at("Weiterleiten"), at("Antworten").map(|reply| reply + 1));
    assert!(at("Bearbeiten").is_some());
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!menu(&mut h, "Essen?").contains(&"Weiterleiten".to_owned()));
    h.key_press(Key::Escape);
    h.run_steps(2);
    // A forwarded message goes on like any other, and is never edited.
    let items = menu(&mut h, "Weitergesagt");
    assert!(items.contains(&"Weiterleiten".to_owned()));
    assert!(items.contains(&"Löschen".to_owned()));
    assert!(!items.contains(&"Bearbeiten".to_owned()));
}

#[test]
fn a_message_goes_to_the_chosen_conversations_with_the_comment() {
    let history = vec![message(1, MIA, "Hallo")];
    let (_config, _api, mut h, posts) = open("forward-send", history, takes_all);
    forward(&mut h, "Hallo");
    assert!(
        h.query_by_label("Mia: Hallo").is_some(),
        "what is forwarded"
    );
    assert_eq!(focused_label(&h).as_deref(), Some(SEARCH));
    // Enter takes the first hit, and the field is ready for the next name.
    h.get_by_label(SEARCH).type_text("mus");
    wait_for(&mut h, "the hits", |h| option(h, "Mia").is_none());
    h.key_press(Key::Enter);
    wait_for(&mut h, "every conversation again", |h| {
        option(h, "Mia").is_some()
    });
    assert!(chosen(&h, "#musik"));
    click_role(&mut h, Role::ListBoxOption, "Mia");
    h.get_by_label("Kommentar (optional)").focus();
    h.run_steps(2);
    h.get_by_label("Kommentar (optional)")
        .type_text("Schau mal");
    h.run_steps(2);
    click_last(&mut h, Role::Button, "Senden");
    wait_for_label(&mut h, "Weitergeleitet.");
    assert!(!dialog_open(&h));

    let posts = posts.lock();
    let to: Vec<&str> = posts.iter().map(|(channel, _)| channel.as_str()).collect();
    assert_eq!(to, [MUSIK, MUSIK, DM_MIA, DM_MIA]);
    for copy in [&posts[0].1, &posts[2].1] {
        assert_eq!(*copy, json!({"forward_of": id(1), "nonce": copy["nonce"]}));
    }
    for comment in [&posts[1].1, &posts[3].1] {
        assert_eq!(comment["content"], "Schau mal");
    }
}

#[test]
fn five_conversations_at_most_and_only_ones_to_write_in() {
    let history = vec![message(1, MIA, "Hallo")];
    let (_config, _api, mut h, _) = open("forward-limit", history, takes_all);
    forward(&mut h, "Hallo");
    assert!(option(&h, "Kurt").is_none(), "Lena blocks Kurt");
    // The one the message is in too.
    for label in ["#allgemein", "#spiele", "#musik", "Mia", "Jonas"] {
        assert!(h.query_by_label("Höchstens 5 Unterhaltungen.").is_none());
        click_role(&mut h, Role::ListBoxOption, label);
        h.run_steps(2);
        assert!(chosen(&h, label), "{label}");
    }
    wait_for_label(&mut h, "Höchstens 5 Unterhaltungen.");
    let disabled = |h: &Harness<'_, Launcher>, label: &str| {
        option(h, label).unwrap().accesskit_node().is_disabled()
    };
    assert!(disabled(&h, "Wohnzimmer"));
    assert!(!disabled(&h, "Mia"));
    // A chosen one that the search hides can still be taken back.
    h.get_by_label(SEARCH).focus();
    h.run_steps(2);
    h.get_by_label(SEARCH).type_text("wohn");
    wait_for(&mut h, "the hits", |h| option(h, "Mia").is_none());
    click(&mut h, "Mia entfernen");
    h.run_steps(2);
    assert!(!disabled(&h, "Wohnzimmer"));
}

#[test]
fn what_failed_stays_chosen_with_its_reason() {
    let history = vec![message(1, MIA, "Hallo")];
    // #musik refuses the first copy.
    let (_config, _api, mut h, posts) = open("forward-failed", history, |posts| {
        let first = posts.len() == 1;
        first.then(|| {
            Reply::status(
                422,
                json!({"error": "validation_failed", "fields": {"forward_of": "not_forwardable"}}),
            )
        })
    });
    forward(&mut h, "Hallo");
    click_role(&mut h, Role::ListBoxOption, "#musik");
    click_role(&mut h, Role::ListBoxOption, "Mia");
    h.run_steps(2);
    click_last(&mut h, Role::Button, "Senden");
    wait_for_label(
        &mut h,
        "#musik: Diese Nachricht kannst du nicht weiterleiten.",
    );
    wait_for(&mut h, "Mia has it", |h| !chosen(h, "Mia"));
    assert!(dialog_open(&h) && chosen(&h, "#musik"));
    click_last(&mut h, Role::Button, "Senden");
    wait_for_label(&mut h, "Weitergeleitet.");
    let posts = posts.lock();
    let to: Vec<&str> = posts.iter().map(|(channel, _)| channel.as_str()).collect();
    assert_eq!(to, [MUSIK, DM_MIA, MUSIK]);
    assert_eq!(posts[0].1, posts[2].1, "the same nonce");
}

/// Closed while it sends, the dialog is gone, and a toast says what failed.
#[test]
fn a_failure_after_closing_is_still_said() {
    static CLOSED: AtomicBool = AtomicBool::new(false);
    let history = vec![message(1, MIA, "Hallo")];
    let (_config, _api, mut h, _) = open("forward-closed", history, |_| {
        eventually("the dialog closes", || CLOSED.load(Ordering::SeqCst));
        Some(Reply::error(403, "forbidden"))
    });
    forward(&mut h, "Hallo");
    click_role(&mut h, Role::ListBoxOption, "#musik");
    h.run_steps(2);
    click_last(&mut h, Role::Button, "Senden");
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!dialog_open(&h));
    CLOSED.store(true, Ordering::SeqCst);
    wait_for_label(&mut h, "#musik: Du darfst hier keine Nachrichten senden.");
}

#[test]
fn a_forwarded_message_says_where_it_is_from_to_whoever_sees_it_there() {
    let channel = json!({
        "server_id": HOME, "channel_id": MUSIK, "channel_name": "musik", "message_id": id(40),
    });
    let history = vec![
        forwarded(message(1, MIA, "Aus dem Kanal"), channel),
        forwarded(
            message(2, MIA, "Aus der DM"),
            json!({"channel_id": DM_JONAS, "message_id": id(41)}),
        ),
        forwarded(message(3, MIA, "Von irgendwo"), Value::Null),
    ];
    let (_config, _api, mut h, _) = open("forward-label", history, takes_all);
    let labels: Vec<String> = h
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.value())
        .filter(|label| label.starts_with("Weitergeleitet"))
        .collect();
    // Of the third only when it was written.
    let when = labels[2].strip_prefix("Weitergeleitet, ").expect("when");
    assert!(when.starts_with(|c: char| c.is_ascii_digit()), "{when}");
    assert_eq!(labels[0], format!("Weitergeleitet, #musik, {when}"));
    assert!(labels[1].starts_with("Weitergeleitet, Direktnachricht, "));
    // No way to an original the reader cannot see.
    let links = h.query_all_by_label("Zum Original").count();
    assert_eq!(links, 2);
    h.query_all_by_label("Zum Original").next().unwrap().click();
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{MUSIK}"));
}

#[test]
fn the_up_key_skips_a_forwarded_message() {
    let copy = forwarded(message(2, LENA, "Weitergesagt"), Value::Null);
    let history = vec![message(1, LENA, "Selbst geschrieben"), copy];
    let (_config, _api, mut h, _) = open("forward-up", history, takes_all);
    click(&mut h, "Nachricht an #allgemein");
    h.run_steps(2);
    h.key_press(Key::ArrowUp);
    wait_for(&mut h, "the editor", |h| {
        let fields = h.query_all_by_role(Role::MultilineTextInput);
        fields
            .filter_map(|n| n.value())
            .any(|text| text == "Selbst geschrieben")
    });
}

/// The way to the original and the dialog's link name the message itself.
#[test]
fn a_forward_leads_and_links_to_the_message() {
    use super::page_tests::{copied, record_copies};
    let origin = json!({
        "server_id": HOME, "channel_id": MUSIK, "channel_name": "musik", "message_id": id(40),
    });
    let history = vec![forwarded(message(1, MIA, "Aus dem Kanal"), origin)];
    let (_config, api, mut h, _) = open("forward-address", history, takes_all);
    record_copies(&h.ctx);
    forward(&mut h, "Aus dem Kanal");
    click(&mut h, "Link kopieren");
    wait_for(&mut h, "the copy", |h| copied(&h.ctx).is_some());
    let link = format!("{}/s/{HOME}/c/{ALLGEMEIN}?m={}", api.origin, id(1));
    assert_eq!(copied(&h.ctx), Some(link));
    h.key_press(Key::Escape);
    wait_for(&mut h, "the dialog closed", |h| !dialog_open(h));
    click(&mut h, "Zum Original");
    wait_for(&mut h, "the page asking for the message", |_| {
        api.seen.lock().iter().any(|line| line.contains(&id(40)))
    });
}
