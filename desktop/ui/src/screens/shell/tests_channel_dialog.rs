//! The dialogs of a channel and of a category (GEL-912): what creating asks
//! for, the tabs of "Kanal bearbeiten", the access table and what each of
//! them sends.

use std::sync::Arc;

use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_client::{Category, Channel};
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use super::dialogs::{open_category, open_channel};
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, MODERATION, Reply, SPIELE, STAMMGAESTE, click, click_role, launcher,
    lena, wait_for, wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
type Log = Arc<Mutex<Vec<(String, String)>>>;

const TEXTKANAELE: &str = "00000000-0000-4000-8000-0000000000b1";
const PLAUDERN: &str = "00000000-0000-4000-8000-0000000000b3";
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
const JONAS: &str = "00000000-0000-4000-8000-000000000038";
const ADA: &str = "00000000-0000-4000-8000-000000000039";

/// [`workspace`] on a server of this version, its detail changed by
/// `adapt`; every write and every read of the detail is kept.
fn server(adapt: impl Fn(&mut Value) + Send + Sync + 'static) -> (FakeApi, Log) {
    let sent = Log::default();
    let log = sent.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path) == ("GET", "/auth/session") {
            return Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": env!("CARGO_PKG_VERSION")
            })));
        }
        let detail = format!("/servers/{HOME}");
        if method != "GET" || path == detail {
            log.lock()
                .push((format!("{method} {path}"), body.to_owned()));
        }
        if path.ends_with("/apply-access") {
            return Some(Reply::status(204, Value::Null));
        }
        if method == "PATCH" && path.starts_with("/categories/") {
            return Some(Reply::json(json!({
                "id": PLAUDERN, "server_id": HOME, "name": "Plaudern",
                "created_at": "2026-01-01T00:00:00Z"
            })));
        }
        let mut reply = workspace(method, path)?;
        if (method, path) == ("GET", detail.as_str()) {
            adapt(&mut reply.body);
        }
        Some(reply)
    });
    (api, sent)
}

fn body_of(sent: &Log, request: &str) -> Value {
    let sent = sent.lock();
    let (_, body) = sent.iter().rfind(|(r, _)| r == request).expect("sent");
    serde_json::from_str(body).expect("json")
}

fn count(sent: &Log, request: &str) -> usize {
    sent.lock().iter().filter(|(r, _)| r == request).count()
}

fn home() -> Uuid {
    HOME.parse().expect("id")
}

fn open(api: &FakeApi) -> Harness {
    let mut h = launcher(api, &format!("/s/{HOME}/c/{SPIELE}"));
    wait_for_label(&mut h, "musik");
    h
}

/// "spiele" for both roles, with `more` fields.
fn spiele(more: Value) -> Channel {
    let mut channel = json!({
        "id": SPIELE, "server_id": HOME, "category_id": null, "name": "spiele",
        "kind": "text", "created_at": "2026-01-01T00:00:00Z",
        "limited": true, "role_ids": [MODERATION, STAMMGAESTE], "member_ids": [],
    });
    for (key, value) in more.as_object().expect("fields") {
        channel[key] = value.clone();
    }
    serde_json::from_value(channel).expect("channel")
}

fn lounge(more: Value) -> Channel {
    let mut channel = json!({
        "id": LOUNGE, "server_id": HOME, "category_id": null, "name": "Lounge",
        "kind": "voice", "created_at": "2026-01-01T00:00:00Z",
        "limited": false, "role_ids": [], "user_limit": null, "audio_quality": "standard",
    });
    for (key, value) in more.as_object().expect("fields") {
        channel[key] = value.clone();
    }
    serde_json::from_value(channel).expect("channel")
}

fn edit(h: &mut Harness, channel: &Channel) {
    open_channel(&h.ctx.clone(), home(), Some(channel), None);
    wait_for(h, "the dialog", |h| {
        h.query_by_role_and_label(Role::Tab, "Übersicht").is_some()
    });
}

/// The tab "Zugriff" of the open dialog.
fn access(h: &mut Harness) {
    click_role(h, Role::Tab, "Zugriff");
    wait_for(h, "the table", |h| {
        h.query_by_label("Alle Mitglieder: sieht").is_some()
    });
}

fn create(h: &mut Harness, category: Option<&str>) {
    let category = category.map(|id| id.parse().expect("id"));
    open_channel(&h.ctx.clone(), home(), None, category);
    wait_for(h, "the dialog", |h| {
        h.query_by_role_and_label(Role::RadioButton, "Sprache")
            .is_some()
    });
}

fn checked(h: &Harness, cell: &str) -> bool {
    h.get_by_role_and_label(Role::CheckBox, cell)
        .accesskit_node()
        .toggled()
        == Some(Toggled::True)
}

fn fixed(h: &Harness, cell: &str) -> bool {
    h.get_by_role_and_label(Role::CheckBox, cell)
        .accesskit_node()
        .is_disabled()
}

fn check(h: &mut Harness, cell: &str) {
    click_role(h, Role::CheckBox, cell);
    h.run_steps(2);
}

fn flip(h: &mut Harness, label: &str) {
    let row = h.query_all_by_role_and_label(Role::Switch, label).next();
    row.expect(label).scroll_to_me();
    h.run_steps(4);
    crate::app::testkit::click_node(h, label, |h| {
        h.query_all_by_role_and_label(Role::Switch, label)
            .next()
            .map(crate::app::testkit::id_of)
    });
}

/// Replaces the text of the field `field`.
fn fill(h: &mut Harness, field: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, field).focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.step();
    if text.is_empty() {
        h.key_press(egui::Key::Backspace);
    } else {
        h.get_by_role_and_label(Role::TextInput, field)
            .type_text(text);
    }
    h.run_steps(2);
}

fn choose(h: &mut Harness, select: &str, option: &str) {
    click_role(h, Role::ComboBox, select);
    click_role(h, Role::ListBoxOption, option);
    h.run_steps(2);
}

/// Presses `button` of the dialog's footer and waits for `request`.
fn send(h: &mut Harness, sent: &Log, button: &str, request: &str) -> Value {
    let before = count(sent, request);
    click_role(h, Role::Button, button);
    wait_for(h, request, |_| count(sent, request) > before);
    wait_until_idle(h);
    body_of(sent, request)
}

fn described(h: &Harness, role: Role, label: &str) -> String {
    h.get_by_role_and_label(role, label)
        .accesskit_node()
        .description()
        .unwrap_or_default()
}

/// Sees and talks: the columns of the table follow the roles, and only the
/// list that changed is sent (GEL-92).
#[test]
fn the_access_table_sends_the_list_that_changed() {
    let _config = TempConfig::new("channel-access");
    let (api, sent) = server(|_| {});
    let mut h = open(&api);
    let patch = format!("PATCH /channels/{SPIELE}");

    edit(&mut h, &spiele(json!({})));
    access(&mut h);
    assert!(!checked(&h, "Alle Mitglieder: sieht"));
    assert!(checked(&h, "Inhaber: sieht") && fixed(&h, "Inhaber: sieht"));
    assert!(checked(&h, "Moderation: sieht"));
    // All who see it write: a role's box says so and is not to be changed.
    assert!(checked(&h, "Alle Mitglieder: schreibt"));
    assert!(checked(&h, "Stammgäste: schreibt") && fixed(&h, "Stammgäste: schreibt"));
    check(&mut h, "Stammgäste: sieht");
    assert!(checked(&h, "Moderation: sieht"));
    assert!(!checked(&h, "Stammgäste: sieht"));
    let body = send(&mut h, &sent, "Speichern", &patch);
    assert_eq!(body["role_ids"], json!([MODERATION]));
    assert!(body.get("send_role_ids").is_none(), "{body}");

    // Only Moderation writes; opened to all who see it.
    let only = json!({"send_limited": true, "send_role_ids": [MODERATION]});
    edit(&mut h, &spiele(only));
    access(&mut h);
    assert!(!checked(&h, "Alle Mitglieder: schreibt"));
    assert!(checked(&h, "Moderation: schreibt"));
    assert!(!checked(&h, "Stammgäste: schreibt"));
    check(&mut h, "Alle Mitglieder: schreibt");
    let body = send(&mut h, &sent, "Speichern", &patch);
    assert_eq!(body["send_limited"], false, "{body}");
    assert_eq!(body["send_role_ids"], json!([]), "{body}");
    assert!(body.get("role_ids").is_none(), "{body}");
    assert!(body.get("limited").is_none(), "{body}");
}

/// "Kanal erstellen" asks for the name and the kind; "Privat" unfolds who
/// sees the channel, which starts with nobody.
#[test]
fn a_new_channel_asks_for_name_kind_and_who_sees_it() {
    let _config = TempConfig::new("channel-create");
    let (api, sent) = server(|_| {});
    let mut h = open(&api);
    let post = format!("POST /servers/{HOME}/channels");

    create(&mut h, None);
    for gone in ["Kategorie", "Thema", "Inhaltshinweis"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    fill(&mut h, "Name", "offen");
    let body = send(&mut h, &sent, "Erstellen", &post);
    assert_eq!(body["kind"], "text");
    assert_eq!(body["limited"], false, "{body}");
    assert_eq!(body["role_ids"], json!([]), "{body}");

    create(&mut h, Some(PLAUDERN));
    let title = "Kanal in „Plaudern“ erstellen";
    assert!(h.query_all_by_label(title).next().is_some());
    fill(&mut h, "Name", "Bühne");
    click_role(&mut h, Role::RadioButton, "Sprache");
    assert!(h.query_by_label("Moderation: sieht").is_none());
    flip(&mut h, "Privat");
    wait_for_label(&mut h, "1 Person sieht den Kanal");
    assert!(h.query_by_label("Moderation: spricht").is_none());
    check(&mut h, "Moderation: sieht");
    let body = send(&mut h, &sent, "Erstellen", &post);
    assert_eq!(body["name"], "Bühne");
    assert_eq!(body["kind"], "voice");
    assert_eq!(body["category_id"], PLAUDERN);
    assert_eq!(body["limited"], true, "{body}");
    assert_eq!(body["role_ids"], json!([MODERATION]), "{body}");
}

/// The arrow keys go through the kinds, which are one Tab stop.
#[test]
fn the_arrow_keys_choose_the_kind() {
    let _config = TempConfig::new("channel-kinds");
    let (api, _) = server(|_| {});
    let mut h = open(&api);
    create(&mut h, None);
    let on = |h: &Harness, kind: &str| {
        h.get_by_role_and_label(Role::RadioButton, kind)
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    };
    assert!(on(&h, "Text"));
    h.get_by_role_and_label(Role::RadioButton, "Text").focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    assert!(on(&h, "Sprache"));
    h.key_press(egui::Key::ArrowLeft);
    h.key_press(egui::Key::ArrowLeft);
    h.run_steps(2);
    assert!(on(&h, "Medien"));
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    let focused = h.get_by(|n| n.is_focused());
    let role = focused.accesskit_node().role();
    assert_ne!(role, Role::RadioButton, "one Tab stop");
}

/// The channel list shows the channel where it will be, as it is typed.
#[test]
fn the_list_shows_the_channel_that_is_being_made() {
    let _config = TempConfig::new("channel-draft");
    let (api, _) = server(|_| {});
    let mut h = open(&api);
    fn row(h: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> Option<egui::Rect> {
        const LIST: f32 = 300.0;
        h.query_all_by_role_and_label(Role::Label, label)
            .map(|n| n.rect())
            .find(|r| r.right() < LIST)
    }
    create(&mut h, Some(TEXTKANAELE));
    fill(&mut h, "Name", "Neue Spiele");
    wait_until_idle(&mut h);
    let draft = row(&h, "neue-spiele").expect("the draft's row");
    let above = h
        .get_by_role_and_label(Role::Link, "allgemein")
        .rect()
        .bottom();
    let below = h
        .get_by_role_and_label(Role::Button, "Sprachkanäle")
        .rect()
        .top();
    assert!(above <= draft.top() && draft.bottom() <= below, "{draft:?}");
    // Nothing is left of it once the dialog closes.
    click_role(&mut h, Role::Button, "Abbrechen");
    wait_for(&mut h, "the row to go", |h| row(h, "neue-spiele").is_none());
}

/// GEL-158: an edited voice channel has "Benutzerlimit" and
/// "Audioqualität"; only what changed is sent, and a limit outside 1 to
/// 99 is refused.
#[test]
fn a_voice_channel_takes_a_limit_and_a_quality() {
    const INVALID: &str = "Gib eine Zahl von 1 bis 99 ein oder lass das Feld leer.";
    let _config = TempConfig::new("channel-voice-settings");
    let (api, sent) = server(|_| {});
    let mut h = open(&api);
    let patch = format!("PATCH /channels/{LOUNGE}");
    edit(&mut h, &lounge(json!({})));
    fill(&mut h, "Benutzerlimit", "100");
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(described(&h, Role::TextInput, "Benutzerlimit"), INVALID);
    assert_eq!(count(&sent, &patch), 0);
    // The refusal is seen from another tab too.
    access(&mut h);
    click_role(&mut h, Role::Button, "Speichern");
    wait_for(&mut h, "the refused field", |h| {
        h.query_by_role_and_label(Role::TextInput, "Benutzerlimit")
            .is_some()
    });
    fill(&mut h, "Benutzerlimit", "5");
    assert_ne!(described(&h, Role::TextInput, "Benutzerlimit"), INVALID);
    choose(&mut h, "Audioqualität", "Musik, 256 kbit/s");
    let body = send(&mut h, &sent, "Speichern", &patch);
    assert_eq!(body["user_limit"], 5, "{body}");
    assert_eq!(body["audio_quality"], "music", "{body}");

    // A blank field lifts the limit; the quality did not change.
    let limited = json!({"audio_quality": "music", "user_limit": 5});
    edit(&mut h, &lounge(limited));
    fill(&mut h, "Benutzerlimit", "");
    let body = send(&mut h, &sent, "Speichern", &patch);
    assert_eq!(body["user_limit"], 0, "{body}");
    assert!(body.get("audio_quality").is_none(), "{body}");
}

/// GEL-198: a voice channel becomes the one idle members are moved to, with
/// the time; the server keeps one, so the switch names the one it replaces.
#[test]
fn a_voice_channel_becomes_the_afk_channel() {
    let _config = TempConfig::new("channel-afk");
    let (api, sent) = server(|_| {});
    let mut h = open(&api);
    let patch = format!("PATCH /servers/{HOME}");
    edit(&mut h, &lounge(json!({})));
    assert!(h.query_by_label("Verschieben nach").is_none());
    flip(&mut h, "Als AFK-Kanal nutzen");
    choose(&mut h, "Verschieben nach", "5 Minuten");
    assert_eq!(count(&sent, &patch), 0, "saved with the dialog");
    click_role(&mut h, Role::Button, "Speichern");
    wait_for(&mut h, "both saves", |_| count(&sent, &patch) == 2);
    // Two fields, two requests side by side: either may arrive first.
    let mut bodies: Vec<Value> = sent
        .lock()
        .iter()
        .filter(|(r, _)| *r == patch)
        .map(|(_, body)| serde_json::from_str(body).expect("json"))
        .collect();
    bodies.sort_by_key(|body| body.get("afk_channel_id").is_none());
    assert_eq!(
        bodies,
        [
            json!({"afk_channel_id": LOUNGE}),
            json!({"afk_timeout_s": 300})
        ]
    );
}

#[test]
fn the_afk_switch_names_the_channel_it_replaces_and_takes_it_back() {
    let _config = TempConfig::new("channel-afk-replaces");
    let (api, sent) = server(|detail| {
        detail["afk_channel_id"] = json!(LOUNGE);
        let mut stage = detail["channels"][1].clone();
        stage["id"] = json!(MUSIK);
        stage["name"] = json!("Bühne");
        detail["channels"][3] = stage;
    });
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut h, "Bühne");
    edit(&mut h, &lounge(json!({"id": MUSIK, "name": "Bühne"})));
    flip(&mut h, "Als AFK-Kanal nutzen");
    wait_for(&mut h, "the replaced channel", |h| {
        h.query_all_by_role_and_label(Role::Switch, "Als AFK-Kanal nutzen")
            .any(|n| {
                n.accesskit_node()
                    .description()
                    .is_some_and(|d| d.contains("Wohnzimmer"))
            })
    });
    flip(&mut h, "Als AFK-Kanal nutzen");
    click_role(&mut h, Role::Button, "Abbrechen");
    wait_until_idle(&mut h);

    edit(&mut h, &lounge(json!({})));
    flip(&mut h, "Als AFK-Kanal nutzen");
    let patch = format!("PATCH /servers/{HOME}");
    let body = send(&mut h, &sent, "Speichern", &patch);
    assert_eq!(count(&sent, &patch), 1);
    assert!(body.get("afk_timeout_s").is_none(), "{body}");
    assert!(body.get("afk_channel_id").is_some(), "{body}");
}

/// GEL-95: a new category asks for its name and who sees it; an edited one
/// has the access table and offers to apply it to exactly the category's
/// channels that differ, unchecked. Only a check sends those ids, after the
/// category's patch.
#[test]
fn the_category_dialog_sends_its_lists_and_applies_them_when_checked() {
    let _config = TempConfig::new("category-lists");
    let (api, sent) = server(|_| {});
    let mut h = open(&api);
    open_category(&h.ctx.clone(), home(), None);
    wait_for(&mut h, "the dialog", |h| {
        h.query_by_role_and_label(Role::TextInput, "Name").is_some()
    });
    fill(&mut h, "Name", "Bühne");
    flip(&mut h, "Privat");
    check(&mut h, "Moderation: sieht");
    let post = format!("POST /servers/{HOME}/categories");
    assert_eq!(
        send(&mut h, &sent, "Erstellen", &post),
        json!({"name": "Bühne", "limited": true, "role_ids": [MODERATION]})
    );

    // Plaudern is open; spiele in it is limited, musik is not.
    let plaudern: Category = serde_json::from_value(json!({
        "id": PLAUDERN, "server_id": HOME, "name": "Plaudern",
        "created_at": "2026-01-01T00:00:00Z"
    }))
    .expect("category");
    let patch = format!("PATCH /categories/{PLAUDERN}");
    let apply = format!("POST /categories/{PLAUDERN}/apply-access");
    let reload = format!("GET /servers/{HOME}");
    for applies in [false, true] {
        open_category(&h.ctx.clone(), home(), Some(&plaudern));
        access(&mut h);
        wait_for_label(&mut h, "Auch auf 1 Kanal übertragen");
        assert!(h.query_by_label("#spiele").is_some());
        check(&mut h, "Alle Mitglieder: sieht");
        check(&mut h, "Moderation: sieht");
        const BOTH: &str = "Auch auf 2 Kanäle übertragen";
        wait_for_label(&mut h, BOTH);
        assert!(h.query_by_label("#spiele, #musik").is_some());
        assert!(!checked(&h, BOTH));
        if applies {
            check(&mut h, BOTH);
            assert!(checked(&h, BOTH));
        }
        let before = sent.lock().len();
        click_role(&mut h, Role::Button, "Speichern");
        // The detail is read again once the save is through.
        wait_for(&mut h, "the save", |_| {
            sent.lock()[before..].iter().any(|(r, _)| *r == reload)
        });
        wait_until_idle(&mut h);
        let requests: Vec<String> = sent.lock()[before..]
            .iter()
            .map(|(r, _)| r.clone())
            .collect();
        assert_eq!(
            body_of(&sent, &patch),
            json!({"limited": true, "role_ids": [MODERATION]})
        );
        assert_eq!(requests[0], patch, "{requests:?}");
        if applies {
            assert_eq!(requests[1], apply, "{requests:?}");
            assert_eq!(
                body_of(&sent, &apply),
                json!({"channel_ids": [SPIELE, MUSIK]})
            );
        } else {
            assert!(!requests.contains(&apply), "{requests:?}");
        }
    }
}

/// GEL-95: a new channel shows and sends its category's lists until the
/// user edits them. Editing a channel, moving it included, keeps its own
/// lists and sends none.
#[test]
fn a_new_channel_takes_the_lists_of_its_category() {
    let _config = TempConfig::new("category-prefill");
    // Plaudern: Moderation see, Stammgäste write; Textkanäle is open.
    let (api, sent) = server(|detail| {
        let plaudern = &mut detail["categories"][2];
        plaudern["limited"] = json!(true);
        plaudern["role_ids"] = json!([MODERATION]);
        plaudern["send_limited"] = json!(true);
        plaudern["send_role_ids"] = json!([STAMMGAESTE]);
    });
    let mut h = open(&api);
    let post = format!("POST /servers/{HOME}/channels");
    create(&mut h, Some(PLAUDERN));
    wait_for(&mut h, "the category's roles", |h| {
        h.query_by_label("Moderation: sieht").is_some()
    });
    assert!(checked(&h, "Moderation: sieht"));
    assert!(!checked(&h, "Stammgäste: sieht"));
    fill(&mut h, "Name", "neu");
    let body = send(&mut h, &sent, "Erstellen", &post);
    assert_eq!(body["category_id"], PLAUDERN);
    assert_eq!(body["limited"], true, "{body}");
    assert_eq!(body["role_ids"], json!([MODERATION]), "{body}");
    assert_eq!(body["member_ids"], json!([]), "{body}");
    assert_eq!(body["send_role_ids"], json!([STAMMGAESTE]), "{body}");

    // Opened to everyone in the dialog: sent as `limited: false`.
    create(&mut h, Some(PLAUDERN));
    flip(&mut h, "Privat");
    fill(&mut h, "Name", "offen");
    let body = send(&mut h, &sent, "Erstellen", &post);
    assert_eq!(body["limited"], false, "{body}");
    assert_eq!(body["role_ids"], json!([]), "{body}");
    assert_eq!(body["send_role_ids"], json!([STAMMGAESTE]), "{body}");

    // musik, open, in Plaudern: its own lists; moved, it sends none.
    let musik = spiele(json!({
        "id": MUSIK, "name": "musik", "category_id": PLAUDERN,
        "limited": false, "role_ids": [],
    }));
    edit(&mut h, &musik);
    choose(&mut h, "Kategorie", "Textkanäle");
    access(&mut h);
    assert!(checked(&h, "Alle Mitglieder: sieht"));
    assert_eq!(
        send(
            &mut h,
            &sent,
            "Speichern",
            &format!("PATCH /channels/{MUSIK}")
        ),
        json!({"name": "musik", "category_id": TEXTKANAELE})
    );
}

/// GEL-99: unchecking the last role leaves the owner; single members are
/// found by name and added; the count follows the unsaved choice. The link
/// leads to Server settings > Rollen.
#[test]
fn a_channel_opens_to_single_members() {
    let _config = TempConfig::new("channel-members");
    let (api, sent) = server(|detail| {
        let members = detail["members"].as_array_mut().expect("members");
        for (user, name, roles) in [
            (JONAS, "Jonas", json!([MODERATION])),
            (ADA, "Ada", json!([])),
        ] {
            members.push(json!({
                "user_id": user, "name": name, "username": name.to_lowercase(),
                "deactivated": false, "bot": false, "avatar_url": null,
                "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                "accent_color": null, "avatar_decoration": null, "role": "member",
                "role_ids": roles
            }));
        }
    });
    let mut h = open(&api);
    edit(&mut h, &spiele(json!({})));
    access(&mut h);
    const TWO: &str = "2 Personen sehen den Kanal";
    wait_for_label(&mut h, TWO);
    assert_eq!(described(&h, Role::Label, TWO), "Jonas, Lena");
    check(&mut h, "Moderation: sieht");
    check(&mut h, "Stammgäste: sieht");
    wait_for_label(&mut h, "1 Person sieht den Kanal");
    assert!(!checked(&h, "Alle Mitglieder: sieht"));

    click_role(&mut h, Role::Button, "Mitglied hinzufügen");
    wait_for(&mut h, "the search", |h| {
        h.query_by_role_and_label(Role::TextInput, "Mitglieder suchen")
            .is_some()
    });
    fill(&mut h, "Mitglieder suchen", "ad");
    assert!(h.query_by_label("Jonas hinzufügen").is_none());
    click_role(&mut h, Role::Button, "Ada hinzufügen");
    wait_for_label(&mut h, TWO);
    assert_eq!(described(&h, Role::Label, TWO), "Ada, Lena");
    // She is offered no more; Esc closes the search, not the dialog.
    assert!(h.query_by_label("Ada hinzufügen").is_none());
    h.key_press(egui::Key::Escape);
    wait_for(&mut h, "the closed search", |h| {
        h.query_by_label("Mitglieder suchen").is_none()
    });
    assert!(checked(&h, "Ada: sieht"));
    let patch = format!("PATCH /channels/{SPIELE}");
    let body = send(&mut h, &sent, "Speichern", &patch);
    assert_eq!(body["limited"], true, "{body}");
    assert_eq!(body["role_ids"], json!([]), "{body}");
    assert_eq!(body["member_ids"], json!([ADA]), "{body}");
    assert!(body.get("send_limited").is_none(), "{body}");

    edit(&mut h, &spiele(json!({})));
    access(&mut h);
    click_role(&mut h, Role::Link, "Rollen verwalten");
    wait_for(&mut h, "server settings", |h| {
        h.query_by_role_and_label(Role::Tab, "Übersicht").is_none()
    });
    let location = h.state_mut().app().expect("app").nav().location().clone();
    assert_eq!(location.path, format!("/s/{HOME}/settings"));
    assert_eq!(location.fragment, "server-settings-rollen");
}

/// The server takes 200 single members: the dialog says so and offers
/// nobody more until one of them goes.
#[test]
fn the_dialog_says_when_no_more_single_members_fit() {
    const MAX: &str = "Höchstens 200 einzelne Mitglieder.";
    let _config = TempConfig::new("channel-members-max");
    let user = |n: u128| Uuid::from_u128(0x5000 + n);
    let (api, _) = server(move |detail| {
        let members = detail["members"].as_array_mut().expect("members");
        members.push(json!({
            "user_id": user(0), "name": "Ada", "username": "ada", "deactivated": false,
            "bot": false, "avatar_url": null, "joined_at": "2026-01-01T00:00:00Z",
            "status_text": null, "accent_color": null, "avatar_decoration": null,
            "role": "member", "role_ids": []
        }));
    });
    let mut h = open(&api);
    let all: Vec<Uuid> = (0..200).map(user).collect();
    edit(&mut h, &spiele(json!({"role_ids": [], "member_ids": all})));
    access(&mut h);
    wait_for_label(&mut h, MAX);
    let full = |h: &Harness| {
        h.get_by_role_and_label(Role::Button, "Mitglied hinzufügen")
            .accesskit_node()
            .is_disabled()
    };
    assert!(full(&h));
    check(&mut h, "Ada: sieht");
    assert!(h.query_by_label(MAX).is_none());
    assert!(!full(&h));
}

/// In a small window the fields scroll and the buttons stay in it.
#[test]
fn the_dialogs_can_be_used_in_a_small_window() {
    let _config = TempConfig::new("channel-small");
    let (api, sent) = server(|_| {});
    let mut h = open(&api);
    for (width, height) in [(640.0, 480.0), (480.0, 360.0)] {
        h.set_size(egui::vec2(width, height));
        h.run_steps(4);
        create(&mut h, None);
        fill(&mut h, "Name", "klein");
        // `click` fails for what lies outside the window or under another.
        click_role(&mut h, Role::RadioButton, "Medien");
        flip(&mut h, "Privat");
        wait_until_idle(&mut h);
        let post = format!("POST /servers/{HOME}/channels");
        let body = send(&mut h, &sent, "Erstellen", &post);
        assert_eq!(
            (&body["kind"], &body["limited"]),
            (&json!("media"), &json!(true))
        );

        edit(&mut h, &lounge(json!({})));
        for tab in ["Zugriff", "Übersicht"] {
            click_role(&mut h, Role::Tab, tab);
        }
        let delete = h.get_by_role_and_label(Role::Button, "Kanal löschen…");
        delete.scroll_to_me();
        h.run_steps(2);
        wait_until_idle(&mut h);
        click(&mut h, "Kanal löschen…");
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Button, "Abbrechen");
        wait_until_idle(&mut h);
    }
}
