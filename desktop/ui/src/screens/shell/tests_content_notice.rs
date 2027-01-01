//! The notice before a marked channel or an 18+ server (GEL-264), what says
//! so, and what stays hidden until it is confirmed.

use std::sync::Arc;

use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_client::OpState;
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_last, click_role, gone, launcher, press_at,
    wait_for, wait_for_label, wait_for_path, wait_until, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{painted, wait_for_painted};

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
const MIA: &str = "00000000-0000-4000-8000-00000000007d";
const SPOILER: &str = "Dieser Kanal enthält Spoiler";
const ADULT: &str = "Nur für Erwachsene";
const SHOW: &str = "Kanal anzeigen";
const OF_AGE: &str = "Ich bin 18 oder älter";
const HIDDEN: &str = "Wird erst angezeigt, wenn du den Kanal öffnest.";
const WARNING: &str = "Inhaltswarnung";
const SECRET: &str = "Der Mörder ist der Gärtner";

/// Wohnzimmer as the API holds it: what its channels warn of, whether it is
/// an 18+ server, what Lena has not confirmed, and the writes.
struct Held {
    warnings: Vec<(&'static str, &'static str)>,
    adult: bool,
    adult_notice: bool,
    notices: Vec<&'static str>,
    sent: Vec<(String, Value)>,
}

impl Held {
    /// `channel` marked with `warning`, not confirmed yet.
    fn marked(channel: &'static str, warning: &'static str) -> Self {
        Self {
            warnings: vec![(channel, warning)],
            notices: vec![channel],
            ..Self::plain()
        }
    }

    fn plain() -> Self {
        Self {
            warnings: Vec::new(),
            adult: false,
            adult_notice: false,
            notices: Vec::new(),
            sent: Vec::new(),
        }
    }

    fn adult() -> Self {
        Self {
            adult: true,
            adult_notice: true,
            ..Self::plain()
        }
    }

    fn fill(&self, server: &mut Value) {
        server["adult"] = json!(self.adult);
        server["adult_notice"] = json!(self.adult_notice);
        let Some(channels) = server.get_mut("channels").and_then(Value::as_array_mut) else {
            return;
        };
        for channel in channels {
            let warning = self.warnings.iter().find(|(id, _)| channel["id"] == *id);
            channel["content_warning"] = json!(warning.map(|(_, warning)| warning));
        }
        server["channel_notices"] = json!(self.notices);
    }

    fn acknowledge(&mut self, path: &str, body: &Value) -> Reply {
        let channel = path
            .strip_prefix("/channels/")
            .and_then(|rest| rest.strip_suffix("/acknowledge"));
        let Some(channel) = channel else {
            self.adult_notice = false;
            return Reply::status(204, Value::Null);
        };
        let current = self.warnings.iter().find(|(id, _)| *id == channel);
        if current.is_none_or(|(_, warning)| body["content_warning"] != *warning) {
            return Reply::status(
                422,
                json!({
                    "error": "validation_failed", "message": "x",
                    "fields": {"content_warning": "outdated"},
                }),
            );
        }
        self.notices.retain(|id| *id != channel);
        Reply::status(204, Value::Null)
    }

    fn answer(&mut self, method: &str, path: &str, body: &str) -> Option<Reply> {
        let home = format!("/servers/{HOME}");
        if method != "GET" && !path.ends_with("/read") {
            let body = serde_json::from_str(body).unwrap_or_default();
            if path.ends_with("/acknowledge") {
                let reply = self.acknowledge(path, &body);
                self.sent.push((format!("{method} {path}"), body));
                return Some(reply);
            }
            let adult = body["adult"].as_bool();
            self.sent.push((format!("{method} {path}"), body));
            if let Some(adult) = adult {
                self.adult = adult;
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                self.fill(&mut server);
                return Some(Reply::json(server));
            }
            return workspace(method, path);
        }
        if path == format!("/channels/{ALLGEMEIN}/messages") {
            return Some(Reply::json(
                json!({"messages": [secret()], "has_more": false}),
            ));
        }
        if path.starts_with(&format!("{home}/whiteboard")) {
            return Some(Reply::json(json!({
                "revision": 0, "floor": 0, "more": false, "limit": 5000,
                "elements": [], "removed": [],
            })));
        }
        match path {
            "/messages/unread" => {
                return Some(Reply::json(json!([{
                    "channel_id": ALLGEMEIN, "server_id": HOME, "read_message_id": null,
                    "read_at": null, "read_order": 0, "membership_at": "2026-01-01T00:00:00Z",
                    "suppress_everyone": false, "latest_order": 1, "unread_count": 1,
                    "mention_count": 0, "content_hidden": self.notices.contains(&ALLGEMEIN),
                }])));
            }
            "/me/mentions" => {
                return Some(Reply::json(json!({"mentions": [{
                    "message": secret(), "server_id": HOME, "server_name": "Wohnzimmer",
                    "channel_name": "allgemein", "channel_kind": "text",
                }], "has_more": false})));
            }
            "/me/bookmarks/marks" => return Some(Reply::json(json!({"marks": []}))),
            "/me/bookmarks" => {
                return Some(Reply::json(json!({"bookmarks": [{
                    "message_id": secret()["id"], "remind_at": null, "due": false,
                    "created_at": "2026-12-19T08:00:00Z",
                    "saved": {
                        "message": secret(), "server_id": HOME, "server_name": "Wohnzimmer",
                        "channel_name": "allgemein", "channel_kind": "text", "peer": null,
                    },
                }]})));
            }
            _ if path == format!("{home}/messages/search") => {
                return Some(Reply::json(json!({
                    "messages": [secret()], "has_more": false, "total": 1, "matched": ["gärtner"],
                })));
            }
            _ if path == format!("{home}/attachments") => {
                let mut file = secret()["attachments"][0].clone();
                file["filename"] = json!("beweis.pdf");
                for field in ["channel_id", "author", "created_at"] {
                    file[field] = secret()[field].clone();
                }
                // An older message than the one in the card, which has its own.
                file["message_id"] = json!("00000000-0000-4000-8000-000000000100");
                return Some(Reply::json(json!([file])));
            }
            _ => {}
        }
        let mut reply = workspace(method, path)?;
        if path == "/servers" {
            self.fill(&mut reply.body[0]);
        } else if path == home {
            self.fill(&mut reply.body);
        }
        Some(reply)
    }
}

/// What Mia wrote in #allgemein, with a file.
fn secret() -> Value {
    json!({
        "id": "00000000-0000-4000-8000-000000000101", "channel_id": ALLGEMEIN,
        "author": {"id": MIA, "name": "Mia", "avatar_url": null},
        "content": SECRET, "created_at": "2026-12-20T16:00:00Z", "edited_at": null,
        "revision": 0, "created_order": 1,
        "attachments": [{
            "id": "00000000-0000-4000-8000-0000000000f7", "filename": "gaertner.pdf",
            "content_type": "application/pdf", "size": 2048,
            "url": "/attachments/00000000-0000-4000-8000-0000000000f7",
        }],
    })
}

fn open(held: Held, path: &str) -> (Harness, FakeApi, Arc<Mutex<Held>>) {
    let held = Arc::new(Mutex::new(held));
    let server = held.clone();
    let api = FakeApi::with_gateway(true, move |method, path, body| {
        server.lock().answer(method, path, body)
    });
    let mut h = launcher(&api, path);
    h.set_size(egui::vec2(1280.0, 900.0));
    wait_until(&mut h, "the server and the unread rows", |h| {
        let app = h.state_mut().app();
        app.is_some_and(|app| {
            app.client()
                .with_state(|s| s.server(HOME.parse().unwrap()).is_some() && !s.read.is_empty())
        })
    });
    (h, api, held)
}

fn channel(id: &str) -> String {
    format!("/s/{HOME}/c/{id}")
}

fn has_button(h: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> bool {
    h.query_by_role_and_label(Role::Button, label).is_some()
}

/// Nothing of the channel is asked for before "Kanal anzeigen", which the
/// server keeps; then the chat opens.
#[test]
fn a_spoiler_channel_opens_after_its_notice() {
    let _config = TempConfig::new("notice-spoiler");
    let (mut h, api, held) = open(Held::marked(ALLGEMEIN, "spoiler"), &channel(ALLGEMEIN));
    wait_for_label(&mut h, SPOILER);
    wait_until_idle(&mut h);
    assert!(painted(&h, "allgemein"));
    assert!(!has_button(&h, "Zurück"));
    let messages = format!("GET /channels/{ALLGEMEIN}/messages");
    assert!(!api.saw(&messages));

    click_role(&mut h, Role::Button, SHOW);
    wait_for_painted(&mut h, SECRET);
    assert!(h.query_by_label(SPOILER).is_none());
    assert_eq!(
        held.lock().sent[0],
        (
            format!("POST /channels/{ALLGEMEIN}/acknowledge"),
            json!({"content_warning": "spoiler"})
        )
    );
}

/// The notice stands in the middle of what is left of the page, whole and
/// with its buttons in reach, however small the window.
#[test]
fn the_notice_fits_the_smallest_window() {
    let _config = TempConfig::new("notice-small");
    let (mut h, _api, _) = open(Held::marked(ALLGEMEIN, "adult"), &channel(ALLGEMEIN));
    for size in [
        (1280.0, 720.0),
        (640.0, 480.0),
        (480.0, 360.0),
        (320.0, 300.0),
    ] {
        h.set_size(egui::vec2(size.0, size.1));
        wait_until_idle(&mut h);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
        let title = h.get_by_label(ADULT).rect();
        let confirm = h.get_by_role_and_label(Role::Button, OF_AGE).rect();
        let back = h.get_by_role_and_label(Role::Button, "Zurück").rect();
        for rect in [title, confirm, back] {
            assert!(window.contains_rect(rect), "{size:?}: {rect:?}");
        }
        assert!(!confirm.intersects(back), "{size:?}");
        assert!(title.bottom() < confirm.top(), "{size:?}");
    }
    click_role(&mut h, Role::Button, "Zurück");
    wait_for_path(&mut h, &format!("/s/{HOME}"));
}

/// "Zurück" confirms nothing and leads out of what the notice stands before.
#[test]
fn an_18_channel_and_server_ask_for_the_age() {
    let _config = TempConfig::new("notice-adult");
    let (mut h, _api, held) = open(Held::marked(ALLGEMEIN, "adult"), &channel(ALLGEMEIN));
    wait_for_label(&mut h, ADULT);
    click_role(&mut h, Role::Button, "Zurück");
    wait_for_path(&mut h, &format!("/s/{HOME}"));
    gone(&mut h, ADULT);
    assert!(held.lock().sent.is_empty());

    let (mut h, api, held) = open(Held::adult(), &channel(ALLGEMEIN));
    wait_for_label(&mut h, ADULT);
    wait_until_idle(&mut h);
    assert!(!api.saw(&format!("GET /channels/{ALLGEMEIN}/messages")));
    click_role(&mut h, Role::Button, OF_AGE);
    wait_for_painted(&mut h, SECRET);
    assert_eq!(
        held.lock().sent[0].0,
        format!("POST /servers/{HOME}/acknowledge")
    );

    let (mut h, _api, held) = open(Held::adult(), &format!("/s/{HOME}"));
    wait_for_label(&mut h, ADULT);
    click_role(&mut h, Role::Button, "Zurück");
    wait_for_path(&mut h, "/d");
    assert!(held.lock().sent.is_empty());
}

/// The whiteboard of an 18+ server (GEL-284) is not read before the notice
/// either.
#[test]
fn an_18_servers_whiteboard_waits_for_the_notice() {
    let _config = TempConfig::new("notice-whiteboard");
    let board = format!("/s/{HOME}/whiteboard");
    let (mut h, api, _held) = open(Held::adult(), &board);
    wait_for_label(&mut h, ADULT);
    wait_until_idle(&mut h);
    let read = format!("GET /servers/{HOME}/whiteboard");
    assert!(!api.saw(&read));
    click_role(&mut h, Role::Button, OF_AGE);
    wait_for_label(&mut h, "Whiteboard, 0 Elemente");
    assert!(api.saw(&read));
}

/// The channel turned from Spoiler to 18+ while its notice was open: what
/// the person did not see is not confirmed, and the newer notice shows.
#[test]
fn a_notice_that_changed_meanwhile_is_shown_anew() {
    let _config = TempConfig::new("notice-outdated");
    let (mut h, _api, held) = open(Held::marked(ALLGEMEIN, "spoiler"), &channel(ALLGEMEIN));
    wait_for_label(&mut h, SHOW);
    wait_until_idle(&mut h);
    held.lock().warnings[0].1 = "adult";
    click_role(&mut h, Role::Button, SHOW);
    wait_for_label(&mut h, ADULT);
    wait_for_painted(&mut h, "Bestätigung nicht gespeichert.");
    click_role(&mut h, Role::Button, OF_AGE);
    wait_for_painted(&mut h, SECRET);
}

/// Confirmed on another device, the notice goes here too.
#[test]
fn a_confirmation_elsewhere_lifts_the_notice() {
    let _config = TempConfig::new("notice-frame");
    let (mut h, api, held) = open(Held::marked(ALLGEMEIN, "spoiler"), &channel(ALLGEMEIN));
    wait_for_label(&mut h, SPOILER);
    wait_for(&mut h, "the socket", |_| api.gateway.subscribed(HOME, None));
    // The server holds it before it tells the devices: a list read again
    // afterwards must not bring the notice back.
    held.lock().notices.clear();
    api.gateway
        .push(json!({"op": "ca", "s": HOME, "c": ALLGEMEIN}));
    wait_for_painted(&mut h, SECRET);

    let (mut h, api, held) = open(Held::adult(), &format!("/s/{HOME}"));
    wait_for_label(&mut h, ADULT);
    wait_for(&mut h, "the socket", |_| api.gateway.subscribed(HOME, None));
    held.lock().adult_notice = false;
    api.gateway.push(json!({"op": "ca", "s": HOME}));
    gone(&mut h, ADULT);
}

/// A join from the channel list asks what the page would have asked. Turned
/// down it neither confirms nor joins.
#[test]
fn a_join_asks_for_the_confirmation_first() {
    let _config = TempConfig::new("notice-join");
    for confirms in [false, true] {
        let (mut h, _api, held) = open(Held::marked(LOUNGE, "adult"), &channel(ALLGEMEIN));
        wait_until_idle(&mut h);
        let call = h.state_mut().app().expect("the app").call().clone();
        call.count_joins_only();
        let link = super::channel_sidebar::row_link_id(LOUNGE.parse().unwrap());
        let row = h.ctx.read_response(link).expect("the row").rect;
        press_at(&mut h, row.center());
        press_at(&mut h, row.center());
        wait_for(&mut h, "the question", |h| has_button(h, "Abbrechen"));
        if confirms {
            click_last(&mut h, Role::Button, OF_AGE);
            wait_until(&mut h, "the join", |_| call.join_attempts() == 1);
            let path = format!("POST /channels/{LOUNGE}/acknowledge");
            assert_eq!(held.lock().sent[0].0, path);
        } else {
            click_role(&mut h, Role::Button, "Abbrechen");
            wait_for(&mut h, "it to close", |h| !has_button(h, "Abbrechen"));
            wait_until_idle(&mut h);
            assert_eq!(call.join_attempts(), 0);
            assert!(held.lock().sent.is_empty());
        }
    }
}

/// Before the confirmation the overview, the search, the inbox and the saved
/// messages say only where something is; after it they show it.
#[test]
fn previews_stay_hidden_until_the_notice_is_confirmed() {
    let _config = TempConfig::new("notice-previews");
    for hidden in [true, false] {
        let mut held = Held::marked(ALLGEMEIN, "spoiler");
        if !hidden {
            held.notices.clear();
        }
        let (mut h, api, _) = open(held, &format!("/s/{HOME}"));
        let expected = if hidden { HIDDEN } else { SECRET };
        let check = |h: &mut Harness, what: &str| {
            wait_for_painted(h, expected);
            wait_until_idle(h);
            assert_eq!(painted(h, SECRET), !hidden, "{what}");
            assert!(!hidden || !painted(h, "Mia"), "{what}");
        };
        check(&mut h, "the overview's card");
        assert_eq!(painted(&h, "beweis.pdf"), !hidden, "the shared files");
        let messages = format!("GET /channels/{ALLGEMEIN}/messages");
        assert_eq!(api.saw(&messages), !hidden);

        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
        wait_for_label(&mut h, "Erwähnungen");
        check(&mut h, "the inbox");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
        gone(&mut h, "Erwähnungen");
    }
}

#[test]
fn a_saved_message_says_only_where_it_is() {
    let _config = TempConfig::new("notice-saved");
    let (mut h, _api, _) = open(Held::marked(ALLGEMEIN, "spoiler"), &channel(MUSIK));
    wait_until_idle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
    wait_for_label(&mut h, "Gespeichert");
    click_role(&mut h, Role::Tab, "Gespeichert");
    wait_for_painted(&mut h, HIDDEN);
    assert!(!painted(&h, SECRET) && !painted(&h, "Mia"));
}

/// The hit leads to the channel, and so to its notice.
#[test]
fn a_search_hit_says_only_where_it_is() {
    let _config = TempConfig::new("notice-hit");
    let (mut h, _api, _) = open(Held::marked(ALLGEMEIN, "spoiler"), &channel(MUSIK));
    wait_until_idle(&mut h);
    click(&mut h, "Suche");
    wait_for(&mut h, "the field", |h| {
        h.query_by_role_and_label(Role::TextInput, "Suchen")
            .is_some()
    });
    h.get_by_role_and_label(Role::TextInput, "Suchen")
        .type_text("Gärtner");
    let hit = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
        h.query_all_by_role(Role::Button)
            .filter_map(|n| n.accesskit_node().label())
            .find(|l| l.starts_with("#allgemein,") && l.ends_with(HIDDEN))
    };
    wait_for(&mut h, "the hit", |h| hit(h).is_some());
    assert!(!painted(&h, SECRET) && !painted(&h, "Mia"));
    let label = hit(&h).unwrap();
    click_role(&mut h, Role::Button, &label);
    wait_for_label(&mut h, SPOILER);
}

/// A message arriving in a marked channel pops up without its author and
/// text.
#[test]
fn a_popup_says_only_the_channel() {
    let _config = TempConfig::new("notice-popup");
    let (mut h, api, _) = open(Held::marked(ALLGEMEIN, "spoiler"), "/d");
    wait_for(&mut h, "the socket", |_| {
        api.gateway.subscribed(HOME, Some(ALLGEMEIN)) || api.gateway.subscribed(HOME, None)
    });
    let mut message = secret();
    message["id"] = json!("00000000-0000-4000-8000-000000000102");
    message["created_order"] = json!(2);
    message["mentions"] = json!([LENA]);
    api.gateway.push(json!({
        "op": "e", "t": "c", "s": HOME, "c": ALLGEMEIN, "n": 1,
        "ep": "00000000-0000-4000-8000-0000000000ee", "d": message,
    }));
    wait_for_painted(&mut h, "Neue Nachricht");
    assert!(!painted(&h, SECRET) && !painted(&h, "Mia"));
}

fn dialog(h: &mut Harness) {
    let client = h.state_mut().app().expect("the app").client().clone();
    let home: Uuid = HOME.parse().unwrap();
    let detail = client.with_state(|s| s.detail(home).cloned()).unwrap();
    let id: Uuid = ALLGEMEIN.parse().unwrap();
    let channel = detail.channels.iter().find(|c| c.id == id);
    super::dialogs::open_channel(&h.ctx.clone(), home, channel, None);
    wait_for_label(h, "Zugriff");
}

fn choose(h: &mut Harness, warning: &str) {
    click_role(h, Role::ComboBox, WARNING);
    h.run_steps(4);
    click_role(h, Role::ListBoxOption, warning);
    h.run_steps(4);
}

/// Enter in "Name" saves the dialog; what it sent, as the `count`th write.
fn saved(h: &mut Harness, held: &Mutex<Held>, count: usize) -> Value {
    h.get_by_role_and_label(Role::TextInput, "Name").focus();
    h.step();
    h.key_press(egui::Key::Enter);
    wait_for(h, "the write", |_| held.lock().sent.len() == count);
    held.lock().sent[count - 1].1.clone()
}

/// The dialog sends a warning that changed, "" for none.
#[test]
fn the_channel_dialog_sets_the_warning() {
    let _config = TempConfig::new("notice-dialog");
    let mut marked = Held::marked(ALLGEMEIN, "spoiler");
    marked.notices.clear();
    let (mut h, _api, held) = open(marked, &channel(ALLGEMEIN));
    wait_until_idle(&mut h);
    dialog(&mut h);
    wait_for_painted(&mut h, "Spoiler");
    assert_eq!(saved(&mut h, &held, 1).get("content_warning"), None);

    dialog(&mut h);
    choose(&mut h, "18+");
    assert_eq!(saved(&mut h, &held, 2)["content_warning"], "adult");

    dialog(&mut h);
    choose(&mut h, "Keine");
    assert_eq!(saved(&mut h, &held, 3)["content_warning"], "");
}

/// The row says what its channel warns of, confirmed or not.
#[test]
fn the_channel_list_marks_the_channel() {
    let _config = TempConfig::new("notice-row");
    let mut held = Held::marked(ALLGEMEIN, "adult");
    held.notices.clear();
    let (mut h, _api, _) = open(held, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "18+");
    let mark = h.get_by_label("18+").rect();
    let marked = h
        .query_all_by_role(Role::Link)
        .filter(|n| n.rect().contains(mark.center()))
        .filter_map(|n| n.accesskit_node().label())
        .any(|label| label.starts_with("allgemein"));
    assert!(marked, "{mark:?}");
}

/// The switch in the settings.
#[test]
fn the_settings_make_an_18_server() {
    const SWITCH: &str = "18+-Server";
    let _config = TempConfig::new("notice-settings");
    let on = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
        h.query_all_by_role_and_label(Role::Switch, SWITCH)
            .any(|n| n.accesskit_node().toggled() == Some(Toggled::True))
    };
    let settings = format!("/s/{HOME}/settings#server-settings-schutz");
    let held = Arc::new(Mutex::new(Held::plain()));
    let server = held.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        server.lock().answer(method, path, body)
    });
    let mut h = launcher(&api, &settings);
    wait_for(&mut h, "the switch", |h| {
        h.query_all_by_role_and_label(Role::Switch, SWITCH).count() > 0
    });
    wait_until_idle(&mut h);
    assert!(!on(&h));
    click_last(&mut h, Role::Switch, SWITCH);
    wait_for(&mut h, "it on", on);
    wait_until(&mut h, "it saved", |h| {
        let app = h.state_mut().app().expect("the app");
        app.client()
            .with_state(|s| s.op(&format!("adult:{HOME}")) == Some(&OpState::Done))
    });
    assert!(on(&h));
    assert_eq!(
        held.lock().sent,
        [(format!("PATCH /servers/{HOME}"), json!({"adult": true}))]
    );
}
