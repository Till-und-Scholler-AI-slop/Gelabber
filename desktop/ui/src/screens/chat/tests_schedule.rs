//! Scheduled messages (GEL-96) in the running app, against the stand-in
//! API: from the composer, the line above it, and their list.

use std::sync::Arc;

use chrono::{DateTime, Duration, SubsecRound as _, Utc};
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use gelabber_client::OutgoingFile;
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::composer::Replying;
use super::small_row::testing;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_last, click_role_now, focused_label,
    launcher, open_account, painted_texts, wait_for, wait_for_label, wait_for_path,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type App = egui_kittest::Harness<'static, crate::setup::Launcher>;

const SHOW: &str = "Anzeigen";
const TITLE: &str = "Geplante Nachrichten";
/// Every row of a channel's messages in the list.
const ROW: &str = "#allgemein, Wohnzimmer, ";
const FIRST: &str = "00000000-0000-4000-8000-0000000000e1";
const SECOND: &str = "00000000-0000-4000-8000-0000000000e2";

/// What the stand-in keeps and was asked for.
#[derive(Default)]
struct Kept {
    list: Mutex<Vec<Value>>,
    /// The answer to every change, instead of making it.
    refuses: Mutex<Option<(u16, &'static str)>>,
    changes: Mutex<Vec<(String, Value)>>,
    read_only: bool,
    /// So many people are in the server beside Lena, who may use `@everyone`.
    crowd: u64,
    /// The server has an emoji of its own, `:party:` with the id `SECOND`.
    emoji: bool,
    /// Held, it lets no upload finish.
    uploads: Mutex<()>,
}

impl Kept {
    fn with(list: Vec<Value>) -> Arc<Self> {
        Arc::new(Self {
            list: Mutex::new(list),
            ..Self::default()
        })
    }

    /// The body of the one change asked for with `request`.
    fn asked(&self, request: &str) -> Value {
        let changes = self.changes.lock();
        let mut of = changes.iter().filter(|(asked, _)| asked == request);
        let body = of.next().map(|(_, body)| body.clone());
        assert!(of.next().is_none(), "asked twice: {request}");
        body.unwrap_or_else(|| panic!("no {request} in {changes:?}"))
    }

    fn was_asked(&self, request: &str) -> bool {
        self.changes
            .lock()
            .iter()
            .any(|(asked, _)| asked == request)
    }
}

/// "Bis später" to #allgemein, in two days, with `changed` on top.
fn scheduled(id: &str, changed: Value) -> Value {
    let mut message = json!({
        "id": id, "channel_id": ALLGEMEIN,
        "target": {"kind": "channel", "server_id": HOME, "server_name": "Wohnzimmer",
                   "channel_name": "allgemein"},
        "content": "Bis später", "attachments": [], "reply_to": null,
        "send_at": Utc::now() + Duration::days(2),
        "created_at": "2026-01-01T00:00:00Z", "failure": null,
    });
    for (key, value) in changed.as_object().expect("fields") {
        message[key] = value.clone();
    }
    message
}

/// Wohnzimmer with the scheduled messages of `kept`.
fn api(kept: &Arc<Kept>) -> FakeApi {
    let kept = kept.clone();
    FakeApi::with_gateway(true, move |method, path, body| {
        let body = serde_json::from_str::<Value>(body).unwrap_or_default();
        if method == "PUT" && path.starts_with("/upload/") {
            let _held = kept.uploads.lock();
            return Some(Reply::json(Value::Null));
        }
        if method == "POST" && path == format!("/channels/{ALLGEMEIN}/attachments") {
            return Some(Reply::json(json!({
                "id": SECOND, "upload_url": "/upload/1", "headers": {}, "expires_in": 900,
                "attachment": {"id": SECOND, "filename": body["filename"],
                               "content_type": body["content_type"], "size": body["size"]},
            })));
        }
        if let Some(rest) = path.strip_prefix("/me/scheduled") {
            let mut list = kept.list.lock();
            if method == "GET" {
                return Some(Reply::json(json!({"messages": *list, "max": 25})));
            }
            kept.changes
                .lock()
                .push((format!("{method} {rest}"), body.clone()));
            if let Some((status, code)) = *kept.refuses.lock() {
                return Some(Reply::error(status, code));
            }
            let Some(id) = rest.strip_prefix('/') else {
                let new = scheduled(
                    FIRST,
                    json!({"content": body["content"], "send_at": body["send_at"]}),
                );
                list.push(new.clone());
                return Some(Reply::status(201, new));
            };
            let id = id.trim_end_matches("/send");
            let at = list.iter().position(|m| m["id"] == id)?;
            if method == "PATCH" {
                for (key, value) in body.as_object()? {
                    list[at][key] = value.clone();
                }
                if body["send_at"].is_string() {
                    list[at]["failure"] = Value::Null;
                }
                return Some(Reply::json(list[at].clone()));
            }
            let gone = list.remove(at);
            return Some(match method {
                "DELETE" => Reply::status(204, Value::Null),
                _ => Reply::status(
                    201,
                    json!({
                        "id": SECOND, "channel_id": ALLGEMEIN, "content": gone["content"],
                        "author": {"id": LENA, "name": "Lena", "avatar_url": null,
                                   "deleted": false},
                        "created_at": "2026-01-01T00:00:00Z", "edited_at": null,
                        "attachments": [], "reactions": [], "pinned": false, "mentions": []
                    }),
                ),
            });
        }
        let mut reply = workspace(method, path)?;
        if !kept.read_only
            && let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(Value::as_array_mut)
        {
            list.extend([json!("send_messages"), json!("send_files")]);
            if kept.crowd > 0 {
                list.push(json!("mention_everyone"));
            }
        }
        if kept.emoji && reply.body.get("members").is_some() {
            reply.body["emoji"] = json!([{
                "id": SECOND, "name": "party", "url": "/api/server-emoji/1",
                "uploader_id": null, "created_at": "2026-01-01T00:00:00Z",
            }]);
        }
        if let Some(members) = reply.body.get_mut("members").and_then(Value::as_array_mut) {
            for n in 0..kept.crowd {
                let mut member = members[0].clone();
                member["user_id"] = json!(format!("00000000-0000-4000-8000-0000000010{n:02}"));
                member["name"] = json!(format!("Person {n}"));
                member["role"] = json!("member");
                members.push(member);
            }
        }
        Some(reply)
    })
}

fn open(api: &FakeApi) -> App {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the composer", |h| {
        h.query_by_label("Nachricht an #allgemein").is_some()
            || h.query_by_label("Du kannst hier nicht schreiben.")
                .is_some()
    });
    wait_for(&mut harness, "the scheduled messages", |_| {
        api.saw("GET /me/scheduled")
    });
    wait_until_idle(&mut harness);
    harness
}

/// A right click on "Senden" opens the times to choose from.
fn open_times(harness: &mut App) {
    harness.get_by_label("Senden").click_secondary();
    wait_for_label(harness, "In 1 Std.");
    harness.run_steps(2);
}

fn composer<R>(harness: &App, f: impl FnOnce(&mut super::ComposerState) -> R) -> R {
    let state = super::chat_state(&harness.ctx);
    let mut chat = state.lock();
    let channel = ALLGEMEIN.parse().expect("an id");
    f(chat.composers.entry(channel).or_default())
}

/// A reply with a file and an emoji code in the composer.
fn write(harness: &mut App) -> Replying {
    let reply = Replying {
        id: uuid::Uuid::from_u128(9),
        author_id: uuid::Uuid::from_u128(0x7c),
        author_name: "Jonas".into(),
        notify: false,
    };
    composer(harness, |c| {
        c.draft = "Guten Morgen @Lena :wave:".into();
        c.reply = Some(reply.clone());
        c.files = vec![OutgoingFile {
            filename: "plan.pdf".into(),
            content_type: "application/pdf".into(),
            data: Arc::new(vec![1; 2048]),
            description: None,
            voice: None,
            spoiler: false,
        }];
    });
    harness.run_steps(2);
    reply
}

fn time_of(value: &Value) -> DateTime<Utc> {
    value
        .as_str()
        .and_then(|at| at.parse().ok())
        .unwrap_or_else(|| panic!("no time: {value}"))
}

/// "In 1 Std." sends what "Senden" would have sent, and the message goes
/// from the composer into the line above it, not into the conversation.
#[test]
fn a_message_is_scheduled_from_the_composer() {
    let _config = TempConfig::new("schedule-send");
    let kept = Kept::with(Vec::new());
    let api = api(&kept);
    let mut harness = open(&api);
    let reply = write(&mut harness);
    let asked_at = Utc::now();
    open_times(&mut harness);
    click(&mut harness, "In 1 Std.");
    wait_for_label(&mut harness, "1 Nachricht geplant");

    let body = kept.asked("POST ");
    assert_eq!(body["channel_id"], ALLGEMEIN);
    assert_eq!(
        body["content"],
        format!("Guten Morgen <@{LENA}> \u{1f44b}").as_str()
    );
    assert_eq!(body["attachment_ids"], json!([SECOND]));
    assert_eq!(body["reply_to"], json!(reply.id));
    assert_eq!(body["reply_mention"], json!(false));
    let ahead = time_of(&body["send_at"]) - asked_at.trunc_subsecs(0);
    assert!((59..=61).contains(&ahead.num_minutes()), "{ahead}");
    composer(&harness, |c| {
        assert_eq!((c.draft.as_str(), c.files.len()), ("", 0));
        assert_eq!(c.reply, None);
    });
    assert!(harness.query_by_label_contains("Guten Morgen").is_none());
}

/// The question before `@everyone` in a large server comes when the message
/// is scheduled: nobody is there to answer once it goes out.
#[test]
fn scheduling_everyone_asks_first() {
    let _config = TempConfig::new("schedule-everyone");
    let kept = Arc::new(Kept {
        crowd: 25,
        ..Kept::default()
    });
    let api = api(&kept);
    let mut harness = open(&api);
    let text = "Essen um 12 @here";
    composer(&harness, |c| c.draft = text.into());
    harness.run_steps(2);
    // Who will be online then is not known.
    let question = "Das benachrichtigt bis zu 25 Personen.";
    open_times(&mut harness);
    click(&mut harness, "In 1 Std.");
    wait_for_label(&mut harness, question);
    harness.run_steps(2);
    assert_eq!(focused_label(&harness).as_deref(), Some("Planen"));
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label(question).is_none());
    composer(&harness, |c| assert_eq!(c.draft, text));
    assert!(!kept.was_asked("POST "));

    open_times(&mut harness);
    click(&mut harness, "In 1 Std.");
    wait_for_label(&mut harness, question);
    harness.run_steps(2);
    let asked_at = Utc::now();
    harness.key_press(egui::Key::Enter);
    wait_for_label(&mut harness, "1 Nachricht geplant");
    let body = kept.asked("POST ");
    assert_eq!(body["content"], text);
    let ahead = time_of(&body["send_at"]) - asked_at;
    assert!((58..=61).contains(&ahead.num_minutes()), "{ahead}");
    assert!(harness.query_by_label(question).is_none());
    composer(&harness, |c| assert_eq!(c.draft, ""));
}

/// Refused, nothing typed is lost and the composer says why; it can go
/// again.
#[test]
fn a_refused_message_stays_in_the_composer() {
    let _config = TempConfig::new("schedule-refused");
    let kept = Kept::with(Vec::new());
    *kept.refuses.lock() = Some((409, "scheduled_full"));
    let api = api(&kept);
    let mut harness = open(&api);
    let reply = write(&mut harness);
    open_times(&mut harness);
    click(&mut harness, "In 1 Std.");
    wait_for_label(
        &mut harness,
        "Höchstens 25 geplant. Sende oder lösche zuerst eine.",
    );
    composer(&harness, |c| {
        assert_eq!(c.draft, "Guten Morgen @Lena :wave:");
        assert_eq!(c.files.len(), 1);
        assert_eq!(c.reply, Some(reply.clone()));
    });

    *kept.refuses.lock() = None;
    open_times(&mut harness);
    click(&mut harness, "In 1 Std.");
    wait_for_label(&mut harness, "1 Nachricht geplant");
}

fn send_is_off(harness: &egui_kittest::Harness<'_, crate::setup::Launcher>) -> bool {
    let send = harness.get_by_label("Senden");
    send.accesskit_node().is_disabled()
}

/// While the files go up the composer cannot send; "Abbrechen" stops it,
/// with everything still there.
#[test]
fn an_upload_to_schedule_is_cancelled() {
    let _config = TempConfig::new("schedule-cancel");
    let kept = Kept::with(Vec::new());
    let api = api(&kept);
    let mut harness = open(&api);
    write(&mut harness);
    let held = kept.uploads.lock();
    open_times(&mut harness);
    click_role_now(&mut harness, Role::MenuItem, "In 1 Std.");
    wait_for(&mut harness, "the upload", |h| {
        h.query_by_label_contains("Wird hochgeladen").is_some()
    });
    assert!(send_is_off(&harness));
    click_role_now(&mut harness, Role::Link, "Abbrechen");
    wait_for(&mut harness, "the upload to stop", |h| {
        h.query_by_label_contains("Wird hochgeladen").is_none() && !send_is_off(h)
    });
    composer(&harness, |c| {
        assert_eq!(c.draft, "Guten Morgen @Lena :wave:");
        assert_eq!(c.files.len(), 1);
        assert!(c.reply.is_some());
    });
    drop(held);
    wait_until_idle(&mut harness);
    assert!(kept.changes.lock().is_empty());
}

/// The paperclip's entry needs something to schedule, and with a GIF it
/// says why not.
#[test]
fn the_paperclip_plans_a_message_but_no_gif() {
    let _config = TempConfig::new("schedule-gif");
    let api = api(&Kept::with(Vec::new()));
    let mut harness = open(&api);
    let mut off = |draft: &str| {
        composer(&harness, |c| c.draft = draft.into());
        harness.run_steps(2);
        click(&mut harness, "Anhängen");
        wait_for_label(&mut harness, "Planen …");
        let entry = harness.get_by_role_and_label(Role::MenuItem, "Planen …");
        let off = entry.accesskit_node().is_disabled();
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label("Planen …").is_none()
        });
        off
    };
    assert!(off(""));
    assert!(!off("Hallo"));
    // "/msg" opens a conversation, "/me" writes a message.
    assert!(off("/msg Jonas"));
    assert!(!off("/me winkt"));

    click(&mut harness, "Anhängen");
    wait_for_label(&mut harness, "Planen …");
    click(&mut harness, "Planen …");
    wait_for_label(&mut harness, "In 1 Std.");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);

    composer(&harness, |c| c.gif = Some(super::gif::tests::picked()));
    harness.run_steps(2);
    click(&mut harness, "Anhängen");
    wait_for_label(&mut harness, "Planen …");
    let shown = painted_texts(&harness);
    let why = "Ein GIF lässt sich nicht planen.";
    assert!(shown.iter().any(|(text, _)| text == why), "{shown:?}");
}

/// "In 1 Std." names another minute once this one is over, also when nobody
/// moves the pointer (the test kit's `asleep` looks at the page a test ends
/// on).
#[test]
fn the_times_stay_open_and_count_on() {
    let _config = TempConfig::new("schedule-open");
    let kept = Kept::with(Vec::new());
    let api = api(&kept);
    let mut harness = open(&api);
    composer(&harness, |c| c.draft = "Hallo".into());
    harness.run_steps(2);
    open_times(&mut harness);
    wait_until_idle(&mut harness);
}

/// Held down, "Senden" opens the times as a right click does, and letting
/// go sends nothing.
#[test]
fn a_long_press_on_send_opens_the_times() {
    let _config = TempConfig::new("schedule-long-press");
    let kept = Kept::with(Vec::new());
    let api = api(&kept);
    let mut harness = open(&api);
    composer(&harness, |c| c.draft = "Hallo".into());
    harness.run_steps(2);
    let at = harness.get_by_label("Senden").rect().center();
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    harness.event(egui::Event::PointerMoved(at));
    harness.event(button(true));
    harness.step();
    assert!(harness.query_by_label("In 1 Std.").is_none());
    wait_for_label(&mut harness, "In 1 Std.");
    harness.event(button(false));
    harness.run_steps(3);
    assert!(harness.query_by_label("In 1 Std.").is_some());
    composer(&harness, |c| assert_eq!(c.draft, "Hallo"));
}

/// A right click on "Senden" opens the menu, which Esc closes; its last
/// entry opens the dialog, where the keyboard picks day and time.
#[test]
fn any_day_and_time_is_picked_with_the_keyboard() {
    let _config = TempConfig::new("schedule-pick");
    let kept = Kept::with(Vec::new());
    let api = api(&kept);
    let mut harness = open(&api);
    composer(&harness, |c| c.draft = "Hallo".into());
    harness.run_steps(2);
    let pick = "Datum und Uhrzeit wählen …";
    harness.get_by_label("Senden").click_secondary();
    wait_for_label(&mut harness, pick);
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| {
        h.query_by_label(pick).is_none()
    });

    harness.get_by_label("Senden").click_secondary();
    wait_for_label(&mut harness, pick);
    click(&mut harness, pick);
    wait_for_label(&mut harness, "Uhrzeit");
    harness
        .get_all_by_role(Role::Button)
        .find(|n| {
            let node = n.accesskit_node();
            // "Samstag, 19. Dezember 2026"
            let is_day = node.label().is_some_and(|label| label.contains(". "));
            is_day && node.toggled() == Some(Toggled::True)
        })
        .expect("a picked day")
        .focus();
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowRight);
    harness.run_steps(2);

    let field = |h: &App| {
        let field = h.get_by_role_and_label(Role::TextInput, "Uhrzeit");
        field.accesskit_node().description()
    };
    let type_time = |h: &mut App, time: &str| {
        h.get_by_role_and_label(Role::TextInput, "Uhrzeit").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.event(egui::Event::Text(time.into()));
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
    };
    type_time(&mut harness, "25:00");
    harness.run_steps(2);
    assert_eq!(
        field(&harness).as_deref(),
        Some("Schreib die Uhrzeit wie 20:00.")
    );
    type_time(&mut harness, "9:30");
    wait_for_label(&mut harness, "1 Nachricht geplant");

    let at = time_of(&kept.asked("POST ")["send_at"]).with_timezone(&chrono::Local);
    assert_eq!(at.format("%H:%M").to_string(), "09:30");
    let first = (Utc::now() + Duration::hours(2)).with_timezone(&chrono::Local);
    let days = (at.date_naive() - first.date_naive()).num_days();
    assert!((7..=8).contains(&days), "{days}");
}

/// Where Lena may not write the line still counts what is scheduled and
/// what failed, and follows the gateway; its link opens the list, failed
/// ones first.
#[test]
fn the_line_counts_and_opens_the_list() {
    let _config = TempConfig::new("schedule-line");
    let elsewhere = json!({
        "channel_id": null, "target": {"kind": "dm", "peer": null}, "content": "An dich"
    });
    let kept = Arc::new(Kept {
        list: Mutex::new(vec![
            scheduled(
                FIRST,
                json!({"content": "Hallo <@00000000-0000-4000-8000-000000000037>"}),
            ),
            scheduled(SECOND, elsewhere),
        ]),
        read_only: true,
        ..Kept::default()
    });
    let api = api(&kept);
    let mut harness = open(&api);
    wait_for_label(&mut harness, "1 Nachricht geplant");

    kept.list.lock().push(scheduled(
        "00000000-0000-4000-8000-0000000000e3",
        json!({"content": "Zu spät", "failure": "no_permission",
               "attachments": [{"id": SECOND, "filename": "plan.pdf",
                                "content_type": "application/pdf", "size": 12}]}),
    ));
    api.gateway.push(json!({"op": "sc"}));
    wait_for_label(
        &mut harness,
        "1 geplante Nachricht nicht gesendet, 1 Nachricht geplant",
    );
    click(&mut harness, SHOW);
    wait_for(&mut harness, "the list", |h| row(h, "Zu spät").is_some());
    let failed = "Zu spät Nicht gesendet: Du durftest dort nicht schreiben.";
    let top = |words: &str| row(&harness, words).expect(words).rect().top();
    assert!(top(failed) < top("Hallo @Lena"));
    // Nothing is sent into a conversation that is gone.
    let offers = |h: &App, action| h.query_by_role_and_label(Role::Button, action).is_some();
    testing::point(&mut harness, "Gelöschte Unterhaltung");
    assert!(offers(&harness, "Löschen") && !offers(&harness, "Jetzt senden"));
    testing::point(&mut harness, "Hallo @Lena");
    assert!(offers(&harness, "Löschen") && offers(&harness, "Jetzt senden"));

    testing::press(&mut harness, "Hallo @Lena");
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the list to close", |h| {
        row(h, "Zu spät").is_none()
    });
}

/// The row of the list whose name contains `words`.
fn row<'a>(
    h: &'a egui_kittest::Harness<'_, crate::setup::Launcher>,
    words: &'a str,
) -> Option<egui_kittest::Node<'a>> {
    h.query_all_by_role(Role::Button).find(|n| {
        n.accesskit_node()
            .label()
            .is_some_and(|l| l.contains(words))
    })
}

fn open_list(api: &FakeApi) -> App {
    let mut harness = open(api);
    open_account(&mut harness, "Lena");
    click(&mut harness, TITLE);
    wait_for(&mut harness, "the list", |h| row(h, ROW).is_some());
    harness
}

/// From the account menu: the text and the time change, and a failed
/// message waits again with its new time.
#[test]
fn the_list_edits_and_moves_a_message() {
    let _config = TempConfig::new("schedule-edit");
    let kept = Kept::with(vec![scheduled(FIRST, json!({"failure": "files"}))]);
    let api = api(&kept);
    let mut harness = open_list(&api);
    let change = format!("PATCH /{FIRST}");

    testing::act(&mut harness, ROW, "Bearbeiten");
    let label = "Nachricht bearbeiten";
    wait_for_label(&mut harness, label);
    harness.run_steps(2);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.event(egui::Event::Text("Bis morgen, @Lena".into()));
    harness.run_steps(2);
    // The arrow passes the mention as one.
    harness.key_press(egui::Key::ArrowLeft);
    harness.run_steps(2);
    harness.event(egui::Event::Text("du ".into()));
    harness.run_steps(2);
    click_last(&mut harness, Role::Button, "Speichern");
    wait_for(&mut harness, "the new text", |h| {
        row(h, "Bis morgen, du @Lena").is_some()
    });
    assert_eq!(
        kept.asked(&change),
        json!({"content": format!("Bis morgen, du <@{LENA}>")})
    );

    // Esc leaves the field, not the list.
    testing::act(&mut harness, ROW, "Bearbeiten");
    wait_for_label(&mut harness, label);
    harness.run_steps(2);
    harness.key_press(egui::Key::Escape);
    let failed = "Nicht gesendet: Eine Datei fehlt oder ist nicht erlaubt.";
    wait_for(&mut harness, "the row", |h| row(h, failed).is_some());
    kept.changes.lock().clear();
    testing::act(&mut harness, ROW, "Verschieben");
    wait_for_label(&mut harness, "In 1 Std.");
    click(&mut harness, "Datum und Uhrzeit wählen …");
    wait_for_label(&mut harness, "Nachricht verschieben");
    let before = time_of(&kept.list.lock()[0]["send_at"]);
    click_last(&mut harness, Role::Button, "Verschieben");
    wait_for(&mut harness, "the message to wait again", |h| {
        row(h, ROW).is_some() && row(h, failed).is_none()
    });
    // The dialog starts at the message's own time, to the minute.
    let moved = time_of(&kept.asked(&change)["send_at"]);
    assert!((before - moved).num_seconds() < 60, "{before} {moved}");
}

/// GEL-349: the server's own emoji reads and is edited as `:name:`, and goes
/// back as its token.
#[test]
fn the_list_edits_a_servers_emoji() {
    let _config = TempConfig::new("schedule-emoji");
    let token = format!("<:party:{SECOND}>");
    let kept = Arc::new(Kept {
        list: Mutex::new(vec![scheduled(
            FIRST,
            json!({"content": format!("Los {token}")}),
        )]),
        emoji: true,
        ..Kept::default()
    });
    let api = api(&kept);
    let mut harness = open_list(&api);
    wait_for(&mut harness, "the text", |h| {
        row(h, "Los :party:").is_some()
    });

    testing::act(&mut harness, ROW, "Bearbeiten");
    wait_for_label(&mut harness, "Nachricht bearbeiten");
    harness.run_steps(2);
    harness.event(egui::Event::Text(" :par".into()));
    harness.run_steps(2);
    harness.key_press(egui::Key::Tab);
    harness.run_steps(2);
    click_last(&mut harness, Role::Button, "Speichern");
    wait_for(&mut harness, "the new text", |h| {
        row(h, "Los :party: :party:").is_some()
    });
    let sent = kept.asked(&format!("PATCH /{FIRST}"));
    let content = sent["content"].as_str().expect("a text").trim_end();
    assert_eq!(content, format!("Los {token} {token}"));
}

/// "Jetzt senden" keeps a refused message with the reason; "Löschen" asks
/// first.
#[test]
fn the_list_sends_and_deletes_a_message() {
    let _config = TempConfig::new("schedule-act");
    let kept = Kept::with(vec![scheduled(FIRST, json!({}))]);
    *kept.refuses.lock() = Some((429, "rate_limited"));
    let api = api(&kept);
    let mut harness = open_list(&api);
    testing::act(&mut harness, ROW, "Jetzt senden");
    wait_for(&mut harness, "the reason", |h| {
        row(h, "Bis später Zu viele").is_some()
    });

    *kept.refuses.lock() = None;
    testing::act(&mut harness, ROW, "Löschen");
    wait_for_label(&mut harness, "Geplante Nachricht löschen?");
    let delete = format!("DELETE /{FIRST}");
    assert!(!kept.was_asked(&delete));
    click_last(&mut harness, Role::Button, "Löschen");
    wait_for_label(&mut harness, "Keine geplanten Nachrichten.");
    assert!(kept.was_asked(&delete));

    kept.list.lock().push(scheduled(SECOND, json!({})));
    api.gateway.push(json!({"op": "sc"}));
    testing::act(&mut harness, ROW, "Jetzt senden");
    wait_for_label(&mut harness, "Keine geplanten Nachrichten.");
    assert!(kept.was_asked(&format!("POST /{SECOND}/send")));
}

/// Sent by the server or deleted elsewhere meanwhile: the list says so
/// and drops it.
#[test]
fn a_message_that_is_gone_leaves_the_list() {
    let _config = TempConfig::new("schedule-gone");
    let kept = Kept::with(vec![scheduled(FIRST, json!({}))]);
    let api = api(&kept);
    let mut harness = open_list(&api);
    kept.list.lock().clear();
    testing::act(&mut harness, ROW, "Jetzt senden");
    wait_for_label(
        &mut harness,
        "Die Nachricht wurde inzwischen gesendet oder gelöscht.",
    );
    wait_for_label(&mut harness, "Keine geplanten Nachrichten.");
}
