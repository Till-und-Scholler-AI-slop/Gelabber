//! "Verzeichnis", its tag under "Auftritt" and the requests to join under
//! "Offen", against the stand-in API.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_client::{DirectoryLanguage, JoinMode};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::directory::{Form, validate_language, validate_tag};
use super::pages::Page;
use super::testing::at;
use crate::app::testkit::{
    FakeApi, HOME, Reply, click_last, click_role, launcher, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

fn languages() -> Vec<DirectoryLanguage> {
    serde_json::from_value(serde_json::json!([
        {"code": "de", "name": "Deutsch", "listings": 1},
        {"code": "en", "name": "English", "listings": 0}
    ]))
    .unwrap()
}

/// The cases of discover/rules.test.ts.
#[test]
fn the_listing_rules() {
    assert_eq!(validate_language("", &languages()), Some("required"));
    assert_eq!(validate_language("en", &languages()), None);
    assert_eq!(validate_language("xx", &languages()), Some("invalid"));
    for (tag, emoji, code) in [
        ("", "", None),
        (" ", "🎬", Some("required")),
        ("FILM", "", None),
        (" ab ", "🎬", None),
        ("ÄÖ9", "", None),
        ("F", "", Some("invalid")),
        ("FILMS", "", Some("invalid")),
        ("F M", "", Some("invalid")),
        ("F🎬", "", Some("invalid")),
    ] {
        assert_eq!(validate_tag(tag, emoji), code, "{tag:?} {emoji:?}");
    }
}

/// What applies at once and what waits for the bar are told apart by the
/// listing's own page; here: the question counts while requests are taken
/// (GEL-150).
#[test]
fn a_draft_differs_from_what_is_saved() {
    let saved = Form {
        listed: true,
        language: "de".into(),
        topic: "art".into(),
        join_mode: JoinMode::Request,
        prompt: "Was baust du?".into(),
        message_required: false,
    };
    let mut draft = saved.clone();
    draft.prompt = " Was baust du? ".into();
    assert!(!draft.differs(&saved));
    draft.message_required = true;
    assert!(draft.differs(&saved));
    let open = Form {
        join_mode: JoinMode::Open,
        ..saved.clone()
    };
    assert!(open.differs(&saved));
    draft.join_mode = JoinMode::Open;
    assert!(!draft.differs(&open));
}

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
/// Writes with their bodies.
type Sent = Arc<Mutex<Vec<(String, String)>>>;

const KAI: &str = "00000000-0000-4000-8000-000000000044";

struct Stand {
    /// Lena's role on Wohnzimmer and her permissions there.
    role: &'static str,
    permissions: Value,
    /// What `GET /directory` answers: on, off, or (`None`) a failure.
    directory: Option<bool>,
    settings: Value,
    /// The server's fields of GEL-153.
    approval: Value,
    /// The link of Kai's request.
    invite: Value,
    /// `GET /directory` is answered once this is `false`.
    held: Arc<AtomicBool>,
}

fn settings(listed: bool, description: &str, language: Value, delisted: bool) -> Value {
    json!({
        "listed": listed, "description": description, "language": language,
        "topic": "art", "join_mode": "request", "delisted": delisted, "listed_at": null,
        "request_prompt": null, "message_required": false
    })
}

fn owner(settings: Value) -> Stand {
    Stand {
        role: "owner",
        permissions: json!(["manage_server", "moderate_members", "manage_channels"]),
        directory: Some(true),
        settings,
        approval: json!({}),
        invite: Value::Null,
        held: Arc::default(),
    }
}

/// Wohnzimmer as `stand` says, with Kai's request in the queue until it
/// is answered.
fn api(stand: Stand, sent: Sent) -> FakeApi {
    let answered = Arc::new(AtomicBool::new(false));
    FakeApi::start(true, move |method, path, body| {
        let base = format!("/servers/{HOME}");
        let fill = |server: &mut Value| {
            server["role"] = json!(stand.role);
            server["permissions"] = stand.permissions.clone();
            server["description"] = stand.settings["description"].clone();
            for (field, value) in stand.approval.as_object().expect("fields") {
                server[field] = value.clone();
            }
        };
        let write = || {
            sent.lock()
                .push((format!("{method} {path}"), body.to_owned()));
        };
        while path == "/directory" && stand.held.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        match (method, path) {
            ("GET", "/directory") if stand.directory == Some(true) => Some(Reply::json(json!({
                "enabled": true,
                "languages": [
                    {"code": "de", "name": "Deutsch", "listings": 1},
                    {"code": "en", "name": "English", "listings": 0}
                ],
                "topics": []
            }))),
            ("GET", "/directory") if stand.directory == Some(false) => Some(Reply::json(
                json!({"enabled": false, "languages": [], "topics": []}),
            )),
            ("GET", "/directory") => Some(Reply::error(500, "internal")),
            ("GET", "/servers") => {
                let mut list = workspace(method, path)?.body;
                fill(&mut list[0]);
                Some(Reply::json(list))
            }
            ("GET", p) if p == base => {
                let mut server = workspace(method, path)?.body;
                fill(&mut server);
                Some(Reply::json(server))
            }
            ("GET", p) if p == format!("{base}/listing") => {
                Some(Reply::json(stand.settings.clone()))
            }
            ("PUT", p) if p == format!("{base}/listing") => {
                write();
                let sent: serde_json::Map<String, Value> = serde_json::from_str(body).ok()?;
                let mut saved = stand.settings.clone();
                saved.as_object_mut()?.extend(sent);
                saved["delisted"] = json!(false);
                saved["listed_at"] = json!("2026-11-11T10:00:00Z");
                Some(Reply::json(saved))
            }
            ("GET", p) if p == format!("{base}/join-requests") => {
                if answered.load(Ordering::SeqCst) {
                    return Some(Reply::json(json!([])));
                }
                Some(Reply::json(json!([{
                    "user_id": KAI, "name": "Kai", "avatar_url": null,
                    "message": "Darf ich mitmachen?", "invite": stand.invite,
                    "created_at": "2026-11-11T08:00:00Z"
                }])))
            }
            ("POST", p) if p.starts_with(&format!("{base}/join-requests/")) => {
                write();
                answered.store(true, Ordering::SeqCst);
                Some(Reply::status(204, Value::Null))
            }
            // A ban deletes the account's request too.
            ("POST", p) if p == format!("{base}/ban") => {
                write();
                answered.store(true, Ordering::SeqCst);
                Some(Reply::json(Value::Null))
            }
            _ => workspace(method, path),
        }
    })
}

/// Wohnzimmer's page `id`, once its loads are through. "Verzeichnis" shows
/// another page until the instance has said that it runs a directory.
fn page(api: &FakeApi, id: &str) -> Harness {
    let title = Page::of_id(id).expect("a page").label();
    let mut harness = launcher(api, &at(id));
    wait_for(&mut harness, "the page", |h| {
        h.query_all_by_role_and_label(Role::Heading, title)
            .next()
            .is_some()
            && h.query_all_by_label_contains("Lade ").next().is_none()
    });
    wait_until_idle(&mut harness);
    harness
}

const LISTED: &str = "Im Verzeichnis zeigen";

/// Flips the last switch `label`, wherever the page has it.
fn flip(harness: &mut Harness, label: &str) {
    harness
        .query_all_by_role_and_label(Role::Switch, label)
        .last()
        .expect(label)
        .scroll_to_me();
    harness.run_steps(4);
    click_last(harness, Role::Switch, label);
    wait_until_idle(harness);
}

fn toggled(h: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> Option<bool> {
    let switch = h.query_all_by_role_and_label(Role::Switch, label).last()?;
    Some(switch.accesskit_node().toggled() == Some(Toggled::True))
}

fn mode(harness: &mut Harness, label: &str) {
    harness
        .get_by_role_and_label(Role::RadioButton, label)
        .scroll_to_me();
    harness.run_steps(4);
    click_role(harness, Role::RadioButton, label);
    wait_until_idle(harness);
}

fn write(harness: &mut Harness, field: &str, text: &str) {
    harness
        .get_by_role_and_label(Role::TextInput, field)
        .focus();
    harness.step();
    harness
        .get_by_role_and_label(Role::TextInput, field)
        .type_text(text);
    wait_until_idle(harness);
}

fn unsaved(h: &egui_kittest::Harness<'_, crate::Launcher>) -> bool {
    h.query_by_label("Nicht gespeichert").is_some()
}

fn description(
    h: &egui_kittest::Harness<'_, crate::Launcher>,
    role: Role,
    label: &str,
) -> Option<String> {
    h.query_by_role_and_label(role, label)
        .map(|n| n.accesskit_node().description().unwrap_or_default())
}

fn put() -> String {
    format!("PUT /servers/{HOME}/listing")
}

/// How often `line` was sent.
fn count(sent: &Sent, line: &str) -> usize {
    sent.lock().iter().filter(|(l, _)| l == line).count()
}

/// The last body of `line`.
fn last(sent: &Sent, line: &str) -> Value {
    let sent = sent.lock();
    let (_, body) = sent.iter().rfind(|(l, _)| l == line).expect("sent");
    serde_json::from_str(body).expect("json")
}

fn sent_to(sent: &Sent, line: &str) -> Option<String> {
    sent.lock()
        .iter()
        .find(|(l, _)| l == line)
        .map(|(_, b)| b.clone())
}

/// A link to "Verzeichnis" waits for the instance's answer instead of
/// leading to another page (GEL-912).
#[test]
fn a_link_to_the_directory_waits_for_its_answer() {
    let _config = TempConfig::new("directory-late");
    let mut stand = owner(settings(true, "Gemütlich.", json!("de"), false));
    let held = Arc::new(AtomicBool::new(true));
    stand.held = Arc::clone(&held);
    let api = api(stand, Sent::default());
    let mut harness = launcher(&api, &at("verzeichnis"));
    wait_for(&mut harness, "the list of pages", |h| {
        h.query_by_role_and_label(Role::Link, "Auftritt").is_some()
    });
    // Past the time a page without a name in the address takes to choose.
    harness.run_steps(120);
    let app = harness.state_mut().app().expect("app");
    let fragment = &app.nav().location().fragment;
    assert_eq!(Page::of_fragment(fragment), Some(Page::Directory));
    held.store(false, Ordering::SeqCst);
    wait_for(&mut harness, "the page", |h| {
        h.query_by_role_and_label(Role::Heading, "Verzeichnis")
            .is_some()
    });
}

/// An 18+ server cannot be listed, and the page says why (GEL-264).
#[test]
fn an_18_server_is_not_listed() {
    let _config = TempConfig::new("directory-adult");
    let mut stand = owner(settings(false, "Gemütlich.", json!("de"), false));
    stand.approval = json!({"adult": true, "adult_notice": false});
    let api = api(stand, Sent::default());
    let harness = page(&api, "verzeichnis");
    let listed = harness
        .query_all_by_role_and_label(Role::Switch, LISTED)
        .next()
        .expect("the switch");
    assert!(listed.accesskit_node().is_disabled());
    assert_eq!(
        listed.accesskit_node().description().as_deref(),
        Some("18+-Server stehen nicht im Verzeichnis.")
    );
}

/// A listed server marked 18+ leaves the directory, and unmarked again
/// it stays out (GEL-264): the next choice does not list it again, also
/// when someone else did both and the page hears of them at once.
#[test]
fn a_server_marked_18_and_unmarked_stays_unlisted() {
    for elsewhere in [false, true] {
        let _config = TempConfig::new("directory-remark");
        let sent = Sent::default();
        let log = Arc::clone(&sent);
        // Whether it is 18+, and whether it is listed.
        let held = Arc::new(Mutex::new((false, true)));
        let server = Arc::clone(&held);
        let api = FakeApi::start(true, move |method, path, body| {
            let base = format!("/servers/{HOME}");
            let mut held = server.lock();
            match (method, path) {
                ("GET", "/directory") => {
                    let languages = json!([{"code": "de", "name": "Deutsch", "listings": 1}]);
                    Some(Reply::json(
                        json!({"enabled": true, "languages": languages, "topics": []}),
                    ))
                }
                ("GET", p) if p == format!("{base}/join-requests") => Some(Reply::json(json!([]))),
                ("GET", p) if p == format!("{base}/listing") => {
                    let answer = settings(held.1, "Gemütlich.", json!("de"), false);
                    Some(Reply::json(answer))
                }
                ("PUT", p) if p == format!("{base}/listing") => {
                    log.lock().push((format!("{method} {path}"), body.into()));
                    let sent: serde_json::Map<String, Value> = serde_json::from_str(body).ok()?;
                    let mut saved = settings(held.1, "Gemütlich.", json!("de"), false);
                    saved.as_object_mut()?.extend(sent);
                    Some(Reply::json(saved))
                }
                ("PATCH", p) if p == base => {
                    let adult = serde_json::from_str::<Value>(body).ok()?["adult"] == true;
                    *held = (adult, held.1 && !adult);
                    let mut server = workspace("GET", "/servers")?.body[0].clone();
                    server["adult"] = json!(adult);
                    Some(Reply::json(server))
                }
                _ => {
                    let mut reply = workspace(method, path)?;
                    if path == "/servers" {
                        reply.body[0]["adult"] = json!(held.0);
                    } else if path == base {
                        reply.body["adult"] = json!(held.0);
                    }
                    Some(reply)
                }
            }
        });
        let mut harness = page(&api, "verzeichnis");
        assert_eq!(toggled(&harness, LISTED), Some(true));
        if elsewhere {
            *held.lock() = (false, false);
            let app = harness.state_mut().app().expect("the app");
            app.client().refresh_server(HOME.parse().unwrap());
            wait_for(&mut harness, "the listing read again", |h| {
                toggled(h, LISTED) == Some(false)
            });
        } else {
            for adult in [true, false] {
                click_role(&mut harness, Role::Link, "Schutz");
                wait_until_idle(&mut harness);
                flip(&mut harness, "18+-Server");
                assert_eq!(toggled(&harness, "18+-Server"), Some(adult));
                click_role(&mut harness, Role::Link, "Verzeichnis");
                wait_until_idle(&mut harness);
                assert_eq!(toggled(&harness, LISTED), Some(false), "18+: {adult}");
            }
        }
        assert_eq!(count(&sent, &put()), 0);
        assert_eq!(*held.lock(), (false, false));
    }
}

/// The owner lists the server: the switch unfolds the row others see and the
/// choices, and each applies at once.
#[test]
fn the_owner_lists_the_server() {
    let _config = TempConfig::new("directory-owner");
    let sent = Sent::default();
    let stand = owner(settings(false, "Gemütliche Abende.", json!("de"), false));
    let api = api(stand, Arc::clone(&sent));
    let mut harness = page(&api, "verzeichnis");
    assert!(harness.query_by_label("Beitritt").is_none());
    flip(&mut harness, LISTED);
    assert_eq!(count(&sent, &put()), 1);
    let body = last(&sent, &put());
    assert_eq!(body["listed"], true, "{body}");
    assert_eq!(body["description"], "Gemütliche Abende.", "{body}");
    assert_eq!(
        (&body["language"], &body["topic"]),
        (&json!("de"), &json!("art"))
    );
    // The preview's button is drawn but takes no click, and screen
    // readers skip it (`inert`).
    let preview = harness.get_by_role_and_label(Role::Button, "Beitritt anfragen");
    assert!(preview.accesskit_node().is_disabled());
    assert!(preview.accesskit_node().is_hidden());
    // An open server offers Beitreten there.
    mode(&mut harness, "Offen");
    harness.get_by_role_and_label(Role::Button, "Beitreten");
    assert_eq!(last(&sent, &put())["join_mode"], "open");
    assert!(!unsaved(&harness));
}

/// GEL-150: a server that takes requests asks a question, saved with the
/// page's bar, and requires a message; one that is open does neither.
#[test]
fn a_server_that_takes_requests_asks_a_question() {
    const PROMPT: &str = "Frage an Anfragende";
    let _config = TempConfig::new("directory-prompt");
    let listed = settings(true, "Gemütlich.", json!("de"), false);
    let sent = Sent::default();
    let api = api(owner(listed), Arc::clone(&sent));
    let mut harness = page(&api, "verzeichnis");
    let field = |h: &Harness| description(h, Role::TextInput, PROMPT);
    mode(&mut harness, "Offen");
    assert_eq!(field(&harness), None);
    mode(&mut harness, "Auf Anfrage");
    let before = count(&sent, &put());
    write(&mut harness, PROMPT, "Was baust du?");
    assert!(unsaved(&harness));
    assert_eq!(count(&sent, &put()), before, "it waits for the bar");
    click_role(&mut harness, Role::Button, "Speichern");
    wait_for(&mut harness, "the save", |_| count(&sent, &put()) > before);
    wait_until_idle(&mut harness);
    assert_eq!(last(&sent, &put())["request_prompt"], "Was baust du?");

    let before = count(&sent, &put());
    write(&mut harness, PROMPT, &"x".repeat(200));
    click_role(&mut harness, Role::Button, "Speichern");
    wait_until_idle(&mut harness);
    assert!(field(&harness).unwrap().contains("Die Frage ist zu lang."));
    assert_eq!(count(&sent, &put()), before);
}

/// GEL-153: where new members need approval the listing takes only
/// requests, says so instead of offering "Offen", and leaves the stored
/// choice and the question alone.
#[test]
fn a_server_that_needs_approval_lists_on_request() {
    let _config = TempConfig::new("directory-approval");
    let mut unlisted = settings(false, "Gemütlich.", json!("de"), false);
    unlisted["join_mode"] = json!("open");
    unlisted["request_prompt"] = json!("Woher?");
    let sent = Sent::default();
    let mut stand = owner(unlisted);
    stand.approval = json!({"join_approval": true, "join_request_prompt": "Woher?",
        "join_message_required": false});
    let api = api(stand, Arc::clone(&sent));
    let mut harness = page(&api, "verzeichnis");
    flip(&mut harness, LISTED);
    let body = last(&sent, &put());
    assert_eq!(body["join_mode"], "open");
    assert!(body.get("request_prompt").is_none(), "{body}");
    harness.get_by_label("Auf Anfrage, siehe Einladungen.");
    for gone in ["Offen", "Auf Anfrage"] {
        let mode = harness.query_by_role_and_label(Role::RadioButton, gone);
        assert!(mode.is_none(), "{gone}");
    }
    assert!(harness.query_by_label("Frage an Anfragende").is_none());
    let preview = harness.get_by_role_and_label(Role::Button, "Beitritt anfragen");
    assert!(preview.accesskit_node().is_hidden());
}

/// GEL-153: a request through a link says whose it is.
#[test]
fn a_request_through_a_link_names_who_invited() {
    let _config = TempConfig::new("directory-via-invite");
    for (by, label) in [
        (
            json!({"id": KAI, "name": "Mia"}),
            "Kai über Einladung von Mia Darf ich mitmachen?",
        ),
        (Value::Null, "Kai über eine Einladung Darf ich mitmachen?"),
    ] {
        let mut stand = owner(settings(false, "", Value::Null, false));
        // The queue works while the directory is off.
        stand.directory = Some(false);
        stand.invite = json!({"code": "abc", "by": by});
        let api = api(stand, Sent::default());
        let mut harness = page(&api, "offen");
        wait_for(&mut harness, label, |h| {
            h.query_by_role_and_label(Role::Button, label).is_some()
        });
    }
}

/// GEL-98: a listed server's owner sets its tag beside the server's name;
/// unlisted there is none to set.
#[test]
fn a_listed_server_has_a_tag() {
    const TAG: &str = "Server-Tag";
    let _config = TempConfig::new("directory-tag");
    let unlisted = settings(false, "Gemütlich.", json!("de"), false);
    let api_of = |settings| {
        let sent = Sent::default();
        (api(owner(settings), Arc::clone(&sent)), sent)
    };
    let (api, _) = api_of(unlisted);
    let harness = page(&api, "auftritt");
    assert_eq!(description(&harness, Role::TextInput, TAG), None);
    drop(harness);

    let mut listed = settings(true, "Gemütlich.", json!("de"), false);
    listed["tag"] = Value::Null;
    listed["tag_emoji"] = Value::Null;
    let (api, sent) = api_of(listed);
    let mut harness = page(&api, "auftritt");
    write(&mut harness, TAG, "F!");
    click_role(&mut harness, Role::Button, "Speichern");
    wait_until_idle(&mut harness);
    let said = description(&harness, Role::TextInput, TAG).unwrap();
    assert!(said.contains("2 bis 4 Buchstaben"), "{said}");
    assert_eq!(count(&sent, &put()), 0);
    harness.get_by_role_and_label(Role::TextInput, TAG).focus();
    harness.step();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    write(&mut harness, TAG, "FILM");
    click_role(&mut harness, Role::Button, "Speichern");
    wait_for(&mut harness, "the save", |_| count(&sent, &put()) == 1);
    let body = last(&sent, &put());
    assert_eq!(
        (&body["tag"], &body["tag_emoji"]),
        (&json!("FILM"), &json!(""))
    );
    assert_eq!(body["listed"], true, "the rest stays: {body}");
    wait_for(&mut harness, "the saved form", |h| !unsaved(h));
}

/// Listed without a description, a language or a topic (GEL-168), nothing
/// is sent: the switch waits with the bar, and each says what is missing.
#[test]
fn a_listing_waits_for_what_it_needs() {
    let _config = TempConfig::new("directory-required");
    let mut missing = settings(false, "", Value::Null, true);
    missing["topic"] = Value::Null;
    let sent = Sent::default();
    let api = api(owner(missing), Arc::clone(&sent));
    let mut harness = page(&api, "verzeichnis");
    // The operator took it out: the note says so, and without a
    // measure no lines follow.
    harness.get_by_label("Der Betreiber hat diesen Server aus dem Verzeichnis genommen.");
    assert!(
        harness
            .query_by_label_contains("Wende dich an den Betreiber")
            .is_none()
    );
    flip(&mut harness, LISTED);
    assert!(unsaved(&harness));
    click_role(&mut harness, Role::Button, "Speichern");
    wait_until_idle(&mut harness);
    assert_eq!(count(&sent, &put()), 0);
    harness.get_by_label("Im Verzeichnis braucht der Server eine Beschreibung.");
    // The first thing that is missing has the focus.
    let first = crate::app::testkit::focused_label(&harness);
    assert_eq!(first.as_deref(), Some("Beschreibung bearbeiten"));
    let error = |h: &Harness, label: &str| description(h, Role::ComboBox, label);
    let topic = "Bitte ein Thema wählen.";
    assert_eq!(error(&harness, "Thema").as_deref(), Some(topic));
    assert_eq!(
        error(&harness, "Sprache").as_deref(),
        Some("Bitte eine Sprache wählen.")
    );
    harness
        .get_by_role_and_label(Role::ComboBox, "Thema")
        .scroll_to_me();
    harness.run_steps(4);
    click_role(&mut harness, Role::ComboBox, "Thema");
    click_role(&mut harness, Role::ListBoxOption, "Musik");
    wait_until_idle(&mut harness);
    assert_ne!(error(&harness, "Thema").as_deref(), Some(topic));
    // Its description is edited with the rest of what others see.
    harness
        .get_by_role_and_label(Role::Button, "Beschreibung bearbeiten")
        .scroll_to_me();
    harness.run_steps(4);
    click_role(&mut harness, Role::Button, "Beschreibung bearbeiten");
    wait_for(&mut harness, "Auftritt", |h| {
        h.query_by_role_and_label(Role::MultilineTextInput, "Beschreibung")
            .is_some()
    });
}

/// Choosing the last thing a listing misses lists the server.
#[test]
fn the_last_choice_lists_the_server() {
    let _config = TempConfig::new("directory-topic");
    let mut unlisted = settings(false, "Gemütlich.", json!("de"), false);
    unlisted["topic"] = Value::Null;
    let sent = Sent::default();
    let api = api(owner(unlisted), Arc::clone(&sent));
    let mut harness = page(&api, "verzeichnis");
    flip(&mut harness, LISTED);
    assert_eq!(count(&sent, &put()), 0);
    click_role(&mut harness, Role::ComboBox, "Thema");
    click_role(&mut harness, Role::ListBoxOption, "Musik");
    wait_for(&mut harness, "the listing", |_| count(&sent, &put()) == 1);
    let body = last(&sent, &put());
    assert_eq!(
        (&body["listed"], &body["topic"]),
        (&json!(true), &json!("music"))
    );
    wait_for(&mut harness, "nothing left to save", |h| !unsaved(h));
}

/// Delisted, `delisting` as the server sends it to whoever may
/// manage the server.
fn delisted(delisting: Value) -> Value {
    let mut settings = settings(true, "Gemütlich.", json!("de"), true);
    settings["delisting"] = delisting;
    settings
}

const REVIEW: &str = "Einspruch: Antworte auf die E-Mail dazu.";

/// The owner reads under the note why, whom to contact and how to ask
/// for a review (GEL-176).
#[test]
fn the_owner_reads_why_the_server_was_delisted() {
    let _config = TempConfig::new("directory-delisting-owner");
    let stand = owner(delisted(json!({"reason": "Werbung für Fremdseiten",
        "until": null, "contact": "mailto:abuse@example.org"})));
    let api = api(stand, Sent::default());
    let mut harness = page(&api, "verzeichnis");
    harness.get_by_label("Der Betreiber hat diesen Server aus dem Verzeichnis genommen.");
    harness.get_by_label("Grund: Werbung für Fremdseiten");
    harness.get_by_label("Wende dich an den Betreiber: abuse@example.org");
    harness.get_by_label(REVIEW);
    assert!(harness.query_by_label_contains("Bis ").is_none());
    let recording = crate::platform::open_testing::Recording::start();
    click_role(&mut harness, Role::Link, "abuse@example.org");
    assert_eq!(recording.opened(), ["mailto:abuse@example.org"]);
}

/// GEL-219: switched off by the operator, Verzeichnis stays for the owner
/// and says so in place of the listing; the requests that wait can still be
/// answered (GEL-146).
#[test]
fn a_switched_off_directory_leaves_the_requests() {
    let _config = TempConfig::new("directory-off");
    let stand = Stand {
        directory: Some(false),
        ..owner(settings(true, "Gemütlich.", json!("de"), false))
    };
    let api = api(stand, Sent::default());
    let mut harness = page(&api, "verzeichnis");
    wait_for_label(
        &mut harness,
        "Das Verzeichnis ist auf dieser Instanz ausgeschaltet.",
    );
    assert!(harness.query_all_by_label(LISTED).next().is_none());
    assert!(!api.saw(&format!("GET /servers/{HOME}/listing")));
    click_role(&mut harness, Role::Link, "Offen");
    wait_for_label(&mut harness, "Annehmen");
}

/// Someone who may moderate members answers the requests but has no
/// listing form; the page list counts the open requests.
#[test]
fn a_moderator_accepts_a_request() {
    let _config = TempConfig::new("directory-moderator");
    let sent = Sent::default();
    let stand = Stand {
        role: "member",
        permissions: json!(["moderate_members"]),
        directory: Some(true),
        settings: settings(true, "Gemütlich.", json!("de"), false),
        approval: json!({}),
        invite: Value::Null,
        held: Arc::default(),
    };
    let api = api(stand, Arc::clone(&sent));
    let mut harness = page(&api, "offen");
    let link = harness.get_by_role_and_label(Role::Link, "Offen");
    let waiting = link.accesskit_node().description().unwrap_or_default();
    assert!(waiting.starts_with('1'), "{waiting}");
    let directory = harness.query_by_role_and_label(Role::Link, "Verzeichnis");
    assert!(directory.is_none());
    assert!(!api.saw(&format!("GET /servers/{HOME}/listing")));
    click_role(&mut harness, Role::Button, "Annehmen");
    let accept = format!("POST /servers/{HOME}/join-requests/{KAI}/accept");
    wait_for(&mut harness, "the answer", |_| api.saw(&accept));
    wait_for(&mut harness, "the row to go", |h| {
        h.query_by_label("Annehmen").is_none()
    });
    assert!(sent_to(&sent, &accept).is_some());
}

/// "Sperren" on a request asks the member ban's question and bans the
/// account, which leaves the queue; the ban list is read again
/// (GEL-121).
#[test]
fn a_moderator_bans_the_account_of_a_request() {
    let _config = TempConfig::new("directory-ban");
    let sent = Sent::default();
    let stand = Stand {
        role: "member",
        permissions: json!(["moderate_members"]),
        directory: Some(true),
        settings: settings(true, "Gemütlich.", json!("de"), false),
        approval: json!({}),
        invite: Value::Null,
        held: Arc::default(),
    };
    let api = api(stand, Arc::clone(&sent));
    let mut harness = page(&api, "offen");
    let bans = format!("GET /servers/{HOME}/bans");
    let asked = |api: &FakeApi| api.seen.lock().iter().filter(|r| **r == bans).count();
    let before = asked(&api);
    click_role(&mut harness, Role::Button, "Weitere Aktionen für Kai");
    click_role(&mut harness, Role::Button, "Sperren");
    crate::app::testkit::wait_for_label(&mut harness, "Kai sperren?");
    harness.get_by_label("Nachrichten löschen");
    click_last(&mut harness, Role::Button, "Sperren");
    let ban = format!("POST /servers/{HOME}/ban");
    wait_for(&mut harness, "the ban", |_| api.saw(&ban));
    let body: Value = serde_json::from_str(&sent_to(&sent, &ban).unwrap()).unwrap();
    assert_eq!(body, json!({"user_id": KAI, "delete_messages_seconds": 0}));
    wait_for(&mut harness, "the row to go", |h| {
        h.query_by_label("Annehmen").is_none()
    });
    wait_for(&mut harness, "the ban list again", |_| asked(&api) > before);
}

/// Without the right, or while the status is not known (its check
/// failed), there is no page; switched off, see
/// `a_switched_off_directory_leaves_the_requests`.
#[test]
fn the_page_is_for_the_owner_once_answered() {
    let _config = TempConfig::new("directory-gated");
    for stand in [
        Stand {
            role: "member",
            permissions: json!([]),
            directory: Some(true),
            settings: settings(false, "", Value::Null, false),
            approval: json!({}),
            invite: Value::Null,
            held: Arc::default(),
        },
        Stand {
            directory: None,
            ..owner(settings(false, "", Value::Null, false))
        },
    ] {
        let directory = stand.directory;
        let api = api(stand, Sent::default());
        let mut harness = page(&api, "mitglieder");
        wait_for(&mut harness, "the status", |_| api.saw("GET /directory"));
        wait_until_idle(&mut harness);
        assert!(
            harness
                .query_by_role_and_label(Role::Link, "Verzeichnis")
                .is_none(),
            "directory {directory:?}"
        );
    }
}
