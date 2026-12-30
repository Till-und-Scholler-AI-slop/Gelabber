//! The pages "Sicherheit" and "Geräte", drawn against a server.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use egui::accesskit::Role as A11y;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use crate::Launcher;
use crate::app::testkit::{
    FakeApi, HOME, Reply, click_role, launcher, wait_for, wait_for_label, workspace,
};
use crate::screens::auth::tests::painted;

const OTHER: &str = "00000000-0000-4000-8000-0000000000d2";

fn ago(days: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::days(days)).to_rfc3339()
}

/// Lena's devices as the parity scene has them.
fn sessions(revoked: bool) -> Value {
    let mut list = vec![json!({
        "id": "00000000-0000-4000-8000-0000000000d1", "client": "desktop", "os": "linux",
        "version": "0.22", "created_at": ago(0), "last_used_at": ago(0), "current": true,
        "new": true
    })];
    if !revoked {
        list.push(json!({
            "id": OTHER, "client": "firefox", "os": "windows",
            "version": "133", "created_at": ago(3), "last_used_at": ago(1), "current": false,
            "new": true
        }));
    }
    list.push(json!({
        "id": "00000000-0000-4000-8000-0000000000d3", "client": "desktop", "os": "windows",
        "created_at": ago(20), "last_used_at": ago(12), "current": false,
        "new": false
    }));
    json!({ "sessions": list })
}

/// The hint of another device signed in `days` ago.
fn line(days: i64, active: &str) -> String {
    let day = crate::rules::format_day(chrono::Utc::now() - chrono::Duration::days(days));
    format!("Zuletzt aktiv: {active}, angemeldet am {day}")
}

fn no_export() -> Value {
    json!({"export": null, "mail": false, "max_bytes": 10_737_418_240_u64})
}

fn export(state: &str) -> Value {
    let ready = state == "ready";
    json!({"export": {
        "state": state,
        "requested_at": "2036-11-11T10:00:00Z",
        "finished_at": ready.then_some("2036-11-11T10:05:00Z"),
        "expires_at": ready.then_some("2036-11-18T10:05:00Z"),
        "size_bytes": ready.then_some(48_234_496),
        "options": {"account": true, "messages": true, "files": true, "servers": true},
        "failure": null,
        "can_request_at": ready.then(|| ago(1))
    }, "mail": false, "max_bytes": 10_737_418_240_u64})
}

/// The page's own reads; `None` for the rest.
fn page(method: &str, path: &str) -> Option<Reply> {
    match (method, path) {
        ("GET", "/auth/sessions") => Some(Reply::json(sessions(false))),
        ("GET", "/auth/methods") => Some(Reply::json(crate::app::testkit::password_only())),
        ("GET", "/me/export") => Some(Reply::json(no_export())),
        ("GET", "/me/upload-quota") => Some(Reply::json(quota())),
        _ => None,
    }
}

/// 320 MB of 1 GB, reset at the next UTC midnight.
fn quota() -> Value {
    json!({"used": 320 * 1024 * 1024, "limit": 1024 * 1024 * 1024,
           "resets_at": "2036-11-12T00:00:00Z",
           "file_max": 100 * 1024 * 1024, "message_max": 100 * 1024 * 1024})
}

/// Scrolls the area to its end, where "Konto löschen" is, once the page's
/// answers are in: one that comes later makes the page longer, and its
/// end lies below the window again (GEL-681).
fn to_the_end(h: &mut Harness<'_, Launcher>) {
    crate::app::testkit::wait_until_idle(h);
    h.event(egui::Event::PointerMoved(egui::pos2(800.0, 400.0)));
    for _ in 0..10 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(10);
}

fn button<'h>(h: &'h Harness<'_, Launcher>, label: &'h str) -> Vec<egui_kittest::Node<'h>> {
    h.query_all_by_label(label)
        .filter(|n| n.accesskit_node().role() == A11y::Button)
        .collect()
}

/// Clicks the `nth` button labelled `label` (testkit::click_node).
fn press(h: &mut Harness<'_, Launcher>, label: &str, nth: usize) {
    crate::app::testkit::click_node(h, label, |h| {
        button(h, label)
            .get(nth)
            .copied()
            .map(crate::app::testkit::id_of)
    });
}

/// Clicks the last button labelled `label`.
fn press_last(h: &mut Harness<'_, Launcher>, label: &str) {
    crate::app::testkit::click_node(h, label, |h| {
        button(h, label)
            .last()
            .copied()
            .map(crate::app::testkit::id_of)
    });
}

fn href(h: &mut Harness<'_, Launcher>) -> String {
    h.state_mut().app().expect("app").nav().location().href()
}

fn input<'h>(h: &'h Harness<'_, Launcher>, label: &'h str) -> Option<egui_kittest::Node<'h>> {
    h.query_all_by_label(label).find(|n| {
        matches!(
            n.accesskit_node().role(),
            A11y::TextInput | A11y::PasswordInput
        )
    })
}

fn type_into(h: &mut Harness<'_, Launcher>, label: &str, text: &str) {
    wait_for(h, label, |h| input(h, label).is_some());
    input(h, label).expect("input").focus();
    h.step();
    input(h, label).expect("input").type_text(text);
    h.step();
}

/// This device first and without a button, then the others, each with
/// "Abmelden", and all of them at once. "Abmelden" on another device asks
/// for the password, ends it and reads the list again.
#[test]
fn the_devices_and_another_one_signed_out() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-devices");
    let revoked = Arc::new(AtomicBool::new(false));
    let gone = revoked.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/auth/sessions") => Some(Reply::json(sessions(gone.load(Ordering::SeqCst)))),
        ("DELETE", p)
            if p == format!("/auth/sessions/{OTHER}")
                && body.contains(r#""current_password":"geheim""#) =>
        {
            gone.store(true, Ordering::SeqCst);
            Some(Reply::json(json!({})))
        }
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/devices");
    wait_for_label(&mut h, "Gelabber 0.22 für Linux");
    let today = crate::rules::format_day(chrono::Utc::now());
    for label in [
        "Dieses Gerät",
        &format!("Angemeldet am {today}"),
        "Andere Geräte",
        "Unbekanntes Gerät? Abmelden und Passwort ändern.",
        "Firefox 133 unter Windows",
        &line(3, "gestern"),
        "Gelabber für Windows",
        &line(20, "vor 12 Tagen"),
        "Alle anderen Geräte",
    ] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // Firefox is new. So is this device, which is the one in use.
    assert_eq!(h.query_all_by_label("Neu").count(), 1);
    // Firefox, Gelabber für Windows, all of them; none on this device.
    assert_eq!(button(&h, "Abmelden").len(), 3);
    press(&mut h, "Abmelden", 0);
    wait_for_label(&mut h, "Firefox 133 unter Windows abmelden?");
    assert!(!api.saw(&format!("DELETE /auth/sessions/{OTHER}")));
    type_into(&mut h, "Aktuelles Passwort", "geheim");
    press_last(&mut h, "Abmelden");
    wait_for(&mut h, "the device gone", |h| {
        h.query_by_label("Firefox 133 unter Windows").is_none()
    });
    assert!(api.saw(&format!("DELETE /auth/sessions/{OTHER}")));
    assert!(h.query_by_label("Gelabber für Windows").is_some());
    assert_eq!(href(&mut h), "/settings/devices");
}

/// "Alle anderen Geräte": with the password every other device ends and
/// this one stays, and so does the page.
#[test]
fn all_other_devices_signed_out_this_one_stays() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-others");
    let revoked = Arc::new(AtomicBool::new(false));
    let gone = revoked.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/auth/sessions") if gone.load(Ordering::SeqCst) => {
            let only_here = json!({"sessions": [sessions(true)["sessions"][0].clone()]});
            Some(Reply::json(only_here))
        }
        ("POST", "/auth/sessions/revoke-others")
            if body.contains(r#""current_password":"geheim""#) =>
        {
            gone.store(true, Ordering::SeqCst);
            Some(Reply::json(json!({})))
        }
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/devices");
    wait_for_label(&mut h, "Gelabber 0.22 für Linux");
    press_last(&mut h, "Abmelden");
    wait_for_label(&mut h, "Alle anderen Geräte abmelden?");
    // Nothing typed: the field says so and nothing is sent.
    press_last(&mut h, "Abmelden");
    h.run_steps(2);
    assert!(!api.saw("POST /auth/sessions/revoke-others"));
    type_into(&mut h, "Aktuelles Passwort", "geheim");
    press_last(&mut h, "Abmelden");
    wait_for(&mut h, "the others gone", |h| {
        h.query_by_label("Firefox 133 unter Windows").is_none()
            && h.query_by_label("Gelabber für Windows").is_none()
    });
    assert!(api.saw("POST /auth/sessions/revoke-others"));
    assert!(h.query_by_label("Gelabber 0.22 für Linux").is_some());
    // Alone now: the row is gone too.
    assert!(h.query_by_label("Alle anderen Geräte").is_none());
    assert_eq!(href(&mut h), "/settings/devices");
    assert!(!api.saw("POST /auth/logout"));
}

/// "Hochgeladene Dateien" above the export: today's uploads against
/// the limit and when it resets, and that deleting files gives nothing
/// back; a failed read says so and "Erneut versuchen" reads again
/// (GEL-227).
#[test]
fn todays_uploads_against_the_limit() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-quota");
    let down = Arc::new(AtomicBool::new(true));
    let failing = down.clone();
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", "/me/upload-quota") if failing.load(Ordering::SeqCst) => {
            Some(Reply::error(500, "internal"))
        }
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    let failed = "Tageslimit nicht geladen.";
    wait_for_label(&mut h, failed);
    assert_eq!(button(&h, "Erneut versuchen").len(), 1);
    down.store(false, Ordering::SeqCst);
    press(&mut h, "Erneut versuchen", 0);
    let time = crate::screens::chat::time::format_clock("2036-11-12T00:00:00Z".parse().unwrap());
    let line = format!("Heute 320 MB von 1 GB, neu ab {time}");
    wait_for_label(&mut h, &line);
    assert!(h.query_by_label(failed).is_none());
    let y = |label: &str| h.get_by_label(label).rect().top();
    assert!(y("Deine Daten") < y("Hochgeladene Dateien"));
    assert!(y("Hochgeladene Dateien") < y("Daten exportieren"));
}

/// A wrong password stays in the dialog; a failure of the request says
/// on the row that the other devices are still signed in, and "Erneut
/// versuchen" sends the same password again.
#[test]
fn a_failed_sign_out_says_so_on_the_row_and_is_retried() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-others-failed");
    let down = Arc::new(AtomicBool::new(true));
    let failing = down.clone();
    let bodies: Arc<parking_lot::Mutex<Vec<String>>> = Arc::default();
    let sent = bodies.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("POST", "/auth/sessions/revoke-others") => {
            sent.lock().push(body.to_owned());
            if !body.contains(r#""current_password":"geheim""#) {
                Some(Reply::status(
                    422,
                    json!({"error": "validation_failed", "message": "x",
                           "fields": {"current_password": "wrong"}}),
                ))
            } else if failing.load(Ordering::SeqCst) {
                Some(Reply::error(500, "internal"))
            } else {
                Some(Reply::json(json!({})))
            }
        }
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/devices");
    wait_for_label(&mut h, "Gelabber 0.22 für Linux");
    press_last(&mut h, "Abmelden");
    type_into(&mut h, "Aktuelles Passwort", "falsch");
    press_last(&mut h, "Abmelden");
    // The field's description says why.
    wait_for(&mut h, "the wrong password", |h| {
        input(h, "Aktuelles Passwort").is_some_and(|n| {
            n.accesskit_node().description().as_deref() == Some("Das Passwort stimmt nicht.")
        })
    });
    let failed = "Noch angemeldet. Versuche es noch einmal.";
    assert!(h.query_by_label(failed).is_none());
    // Still the dialog: the field, typed into afresh.
    input(&h, "Aktuelles Passwort").expect("input").focus();
    h.step();
    for _ in 0.."falsch".len() {
        h.key_press(egui::Key::Backspace);
    }
    h.step();
    input(&h, "Aktuelles Passwort")
        .expect("input")
        .type_text("geheim");
    h.step();
    press_last(&mut h, "Abmelden");
    wait_for_label(&mut h, failed);
    assert!(
        input(&h, "Aktuelles Passwort").is_none(),
        "the dialog closed"
    );
    assert_eq!(button(&h, "Erneut versuchen").len(), 1);
    assert_eq!(href(&mut h), "/settings/devices");
    down.store(false, Ordering::SeqCst);
    press(&mut h, "Erneut versuchen", 0);
    wait_for(&mut h, "the failure gone", |h| {
        h.query_by_label(failed).is_none()
    });
    let bodies = bodies.lock().clone();
    assert_eq!(bodies.len(), 3, "{bodies:?}");
    assert_eq!(bodies[1], bodies[2], "the retry sends the same password");
    assert_eq!(href(&mut h), "/settings/devices");
}

/// "Exportieren" asks what the archive contains, everything at
/// first, and turns the row into "Wird erstellt …"; a request within a
/// day of the last says when the next one can be.
#[test]
fn requesting_the_export() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-export");
    let sent = Arc::new(parking_lot::Mutex::new(None::<Value>));
    let log = sent.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/me/export") if log.lock().is_some() => Some(Reply::json(export("pending"))),
        ("POST", "/me/export") => {
            *log.lock() = serde_json::from_str(body).ok();
            Some(Reply::status(202, export("pending")))
        }
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    wait_for_label(&mut h, "Exportieren");
    // "Deine Daten" lies below the window.
    to_the_end(&mut h);
    press(&mut h, "Exportieren", 0);
    wait_for_label(&mut h, "Konto und Profil");
    const PARTS: [&str; 4] = [
        "Konto und Profil",
        "Nachrichten",
        "Gesendete Dateien",
        "Eigene Server",
    ];
    for part in PARTS {
        click_role(&mut h, A11y::CheckBox, part);
    }
    // Nothing chosen: nothing to ask for.
    h.run_steps(2);
    let submit = |h: &Harness<'_, Launcher>| {
        button(h, "Daten exportieren")
            .last()
            .is_some_and(|b| !b.accesskit_node().is_disabled())
    };
    assert!(!submit(&h));
    for part in ["Konto und Profil", "Nachrichten", "Eigene Server"] {
        click_role(&mut h, A11y::CheckBox, part);
    }
    wait_for(&mut h, "the button", submit);
    press_last(&mut h, "Daten exportieren");
    wait_for_label(&mut h, "Wird erstellt. Das kann eine Weile dauern.");
    assert_eq!(
        *sent.lock(),
        Some(json!({"account": true, "messages": true, "files": false, "servers": true}))
    );
    assert!(h.query_by_label("Konto und Profil").is_none());
    let building = button(&h, "Wird erstellt …");
    assert_eq!(building.len(), 1);
    assert!(building[0].accesskit_node().is_disabled());

    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("POST", "/me/export") => {
            Some(Reply::error(429, "rate_limited").header("retry-after", "17990"))
        }
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    wait_for_label(&mut h, "Exportieren");
    // "Deine Daten" lies below the window.
    to_the_end(&mut h);
    press(&mut h, "Exportieren", 0);
    wait_for_label(&mut h, "Konto und Profil");
    press_last(&mut h, "Daten exportieren");
    crate::app::testkit::wait_for_text(&mut h, "Wieder möglich in 5 Stunden");
}

/// A day after its request a ready export has both buttons; the dialog
/// of a new one says that the old archive goes.
#[test]
fn a_new_export_beside_the_ready_one() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-export-new");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/me/export") => Some(Reply::json(export("ready"))),
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    wait_for_label(&mut h, "Neu exportieren");
    // "Deine Daten" lies below the window.
    to_the_end(&mut h);
    assert_eq!(button(&h, "Herunterladen").len(), 1);
    press(&mut h, "Neu exportieren", 0);
    wait_for_label(&mut h, "Das bisherige Archiv wird dabei gelöscht.");
    assert!(!api.saw("GET /me/export/download"));
}

/// A ready export: "Herunterladen" streams it into the file the save
/// dialog chose (here the Downloads folder), named for its day.
#[test]
fn downloading_the_ready_export() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-download");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/me/export") => Some(Reply::json(export("ready"))),
        ("GET", "/me/export/download") => Some(Reply::json(json!({"zip": true}))),
        _ => page(method, path),
    });
    let dir = std::env::temp_dir().join(format!("gelabber-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let mut h = launcher(&api, "/settings/security");
    crate::platform::files::set_choosers(
        &h.ctx,
        crate::platform::files::Choosers {
            bus: None,
            portal: false,
            native: false,
            osascript: String::new(),
            zenity: String::new(),
            kdialog: String::new(),
            downloads: Some(dir.clone()),
            start: None,
        },
    );
    wait_for_label(&mut h, "Bereit bis 18. November 2036, 46,0 MB.");
    // "Deine Daten" lies below the window.
    to_the_end(&mut h);
    press(&mut h, "Herunterladen", 0);
    let saved = dir.join("gelabber-export-2036-11-11.zip");
    crate::app::testkit::wait_for_text(&mut h, "Gespeichert unter");
    assert_eq!(std::fs::read(&saved).expect("saved"), br#"{"zip":true}"#);
    assert!(api.saw("GET /me/export/download"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file this device cannot write is "not saved", with the reason,
/// not a lost connection; and the toast comes although the person
/// went on to another area meanwhile.
#[test]
fn an_export_that_cannot_be_written_is_not_saved() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-download-io");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/me/export") => Some(Reply::json(export("ready"))),
        ("GET", "/me/export/download") => Some(Reply::json(json!({"zip": true}))),
        _ => page(method, path),
    });
    let dir = std::env::temp_dir()
        .join(format!("gelabber-export-io-{}", std::process::id()))
        .join("not-there");
    let mut h = launcher(&api, "/settings/security");
    crate::platform::files::set_choosers(
        &h.ctx,
        crate::platform::files::Choosers {
            bus: None,
            portal: false,
            native: false,
            osascript: String::new(),
            zenity: String::new(),
            kdialog: String::new(),
            downloads: Some(dir.clone()),
            start: None,
        },
    );
    wait_for_label(&mut h, "Bereit bis 18. November 2036, 46,0 MB.");
    // "Deine Daten" lies below the window.
    to_the_end(&mut h);
    press(&mut h, "Herunterladen", 0);
    wait_for(&mut h, "the download", |_| {
        api.saw("GET /me/export/download")
    });
    h.state_mut()
        .app()
        .expect("app")
        .navigate("/settings/profile");
    crate::app::testkit::wait_for_text(&mut h, "Datei nicht gespeichert.");
    assert!(h.query_by_label_contains("nicht heruntergeladen").is_none());
    assert!(!dir.exists());
}

/// Wohnzimmer with Jonas beside Lena, for a transfer; the bodies of
/// transfer requests go into `sent`.
fn with_jonas(method: &str, path: &str) -> Option<Reply> {
    let mut reply = workspace(method, path)?;
    if path == format!("/servers/{HOME}") {
        reply.body["members"].as_array_mut()?.push(json!({
            "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
            "avatar_url": null,
            "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
            "accent_color": null, "avatar_decoration": null, "role": "member",
            "role_ids": []
        }));
    }
    Some(reply)
}

const JONAS: &str = "00000000-0000-4000-8000-000000000038";

/// Opens the dialog of "Konto löschen" on the settings page once the servers are in.
fn open_deletion(h: &mut Harness<'_, Launcher>, api: &FakeApi) {
    wait_for(h, "the page", |h| !button(h, "Löschen").is_empty());
    // The list of servers is in before the dialog decides.
    wait_for(h, "the servers", |_| api.saw("GET /servers"));
    h.run_steps(3);
    to_the_end(h);
    press(h, "Löschen", 0);
}

/// GEL-291: owning a server, the deletion dialog names it with its
/// members and hands it on in place: "Übergeben …" asks for the new
/// owner as the server's settings do, and with no server left the
/// dialog goes on to the confirmation without being opened again.
#[test]
fn deleting_while_owning_a_server_hands_it_on() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-delete-transfer");
    let sent = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let seen = sent.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("POST", p) if p == format!("/servers/{HOME}/transfer") => {
            seen.lock().push(body.to_owned());
            let mut row = workspace("GET", "/servers")?.body[0].clone();
            row["role"] = json!("member");
            Some(Reply::json(row))
        }
        _ => page(method, path).or_else(|| with_jonas(method, path)),
    });
    let mut h = launcher(&api, "/settings/security");
    open_deletion(&mut h, &api);
    wait_for_label(&mut h, "2 Mitglieder");
    // Its row, beside the rail's tile.
    assert!(h.query_all_by_label("Wohnzimmer").count() >= 2);
    assert!(h.query_by_label("Konto endgültig löschen?").is_none());
    assert!(h.query_by_label("Servereinstellungen").is_none());
    wait_for(&mut h, "the transfer to be ready", |h| {
        button(h, "Übergeben …")
            .first()
            .is_some_and(|b| !b.accesskit_node().is_disabled())
    });
    press(&mut h, "Übergeben …", 0);
    wait_for_label(&mut h, "Neuer Inhaber");
    crate::app::testkit::click_role(&mut h, A11y::ListBoxOption, "Jonas");
    type_into(&mut h, NAME, "Wohnzimmer");
    press_last(&mut h, "Übergeben");
    wait_for_label(&mut h, "Konto endgültig löschen?");
    let body: Value = serde_json::from_str(&sent.lock()[0]).expect("json body");
    assert_eq!(body, json!({ "user_id": JONAS }));
    assert!(!api.saw("DELETE /me"));
}

/// The field that confirms with the server's name (GEL-134).
const NAME: &str = "Name des Servers zur Bestätigung";

/// GEL-291: "Server löschen" in the deletion dialog waits for the
/// server's name; then it deletes the server, and the dialog goes on to
/// the confirmation.
#[test]
fn deleting_while_owning_a_server_deletes_it_by_its_name() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-delete-server");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("DELETE", p) if p == format!("/servers/{HOME}") => Some(Reply::status(204, Value::Null)),
        _ => page(method, path).or_else(|| workspace(method, path)),
    });
    let mut h = launcher(&api, "/settings/security");
    open_deletion(&mut h, &api);
    wait_for_label(&mut h, "1 Mitglied");
    // Alone on it, there is nobody to hand it to.
    wait_for(&mut h, "the server's members", |_| {
        api.saw(&format!("GET /servers/{HOME}"))
    });
    h.run_steps(3);
    assert!(button(&h, "Übergeben …")[0].accesskit_node().is_disabled());
    press(&mut h, "Server löschen", 0);
    wait_for_label(&mut h, "Server „Wohnzimmer“ endgültig löschen?");
    type_into(&mut h, NAME, "Wohn");
    h.step();
    let waits = button(&h, "Server löschen")
        .last()
        .is_some_and(|b| b.accesskit_node().is_disabled());
    assert!(waits, "part of the name does not do");
    type_into(&mut h, NAME, "zimmer");
    press_last(&mut h, "Server löschen");
    wait_for_label(&mut h, "Konto endgültig löschen?");
    assert!(api.saw(&format!("DELETE /servers/{HOME}")));
    assert!(!api.saw("DELETE /me"));
}

/// No server of one's own: the password, then `202` leaves for
/// /login?reason=deleted, which says so. A `409 owns_servers` on the
/// way shows the servers instead.
#[test]
fn deleting_the_account_with_the_password() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-delete");
    let deleted = Arc::new(AtomicBool::new(false));
    let flag = deleted.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("DELETE", "/me") if body.contains(r#""password":"geheim","keep_messages":false"#) => {
            flag.store(true, Ordering::SeqCst);
            Some(Reply::status(202, json!({"csrf_token": "n"})))
        }
        ("DELETE", "/me") => Some(Reply::status(
            409,
            json!({"error": "owns_servers", "message": "x", "servers": [
                {"id": HOME, "name": "Wohnzimmer", "member_count": 5}
            ]}),
        )),
        ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
            json!({"user": null, "csrf_token": "n", "operator": false}),
        )),
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    open_deletion(&mut h, &api);
    wait_for_label(&mut h, "Konto endgültig löschen?");
    // Empty: nothing is sent.
    press_last(&mut h, "Löschen");
    h.run_steps(4);
    assert!(!api.saw("DELETE /me"));
    // The API knows of a server the list did not.
    type_into(&mut h, "Passwort", "anders");
    press_last(&mut h, "Löschen");
    wait_for_label(&mut h, "5 Mitglieder");
    press_last(&mut h, "Schließen");
    h.run_steps(4);
    // Once more, now with nothing in the way. This server has no grace
    // period (`GET /me/deletion` is unknown): everything goes, and
    // there is nothing to choose.
    press(&mut h, "Löschen", 0);
    wait_for_label(&mut h, "Konto endgültig löschen?");
    // Said once that answer is in, after the dialog shows.
    wait_for(&mut h, "what is deleted", |h| {
        painted(h, "Löscht Nachrichten, Dateien und Mitgliedschaften.")
    });
    assert!(h.query_by_label("Meine Nachrichten auch löschen").is_none());
    type_into(&mut h, "Passwort", "geheim");
    press_last(&mut h, "Löschen");
    wait_for_label(&mut h, "Dein Konto wurde gelöscht.");
    assert_eq!(href(&mut h), "/login?reason=deleted");
    assert!(deleted.load(Ordering::SeqCst));
}

/// GEL-291: the confirmation says until when the account only waits
/// and that signing in restores it, and offers to keep the messages
/// for the others (the default) or delete them; the choice goes with
/// the deletion, and the login page names the day. An instance that
/// deletes at once says so.
#[test]
fn a_deletion_names_its_grace_period_and_the_messages_choice() {
    let due = chrono::DateTime::parse_from_rfc3339("2036-12-01T10:00:00Z")
        .unwrap()
        .to_utc();
    let day = crate::rules::format_day(due);
    for (grace, delete_messages) in [(14, true), (0, false)] {
        let _config = crate::platform::paths::testing::TempConfig::new("security-delete-grace");
        let deleted = Arc::new(parking_lot::Mutex::new(None::<Value>));
        let seen = deleted.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/me/deletion") => Some(Reply::json(json!({
                "grace_days": grace,
                "due_at": (grace > 0).then_some("2036-12-01T10:00:00Z")
            }))),
            ("DELETE", "/me") => {
                *seen.lock() = serde_json::from_str(body).ok();
                Some(Reply::status(202, json!({"csrf_token": "n"})))
            }
            ("GET", "/auth/session") if seen.lock().is_some() => Some(Reply::json(
                json!({"user": null, "csrf_token": "n", "operator": false}),
            )),
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        open_deletion(&mut h, &api);
        wait_for_label(&mut h, "Konto endgültig löschen?");
        let keep = "Nachrichten ohne meinen Namen behalten";
        wait_for_label(&mut h, keep);
        if grace > 0 {
            assert!(painted(
                &h,
                &format!("Bis zum {day} kannst du dich wieder anmelden.")
            ));
        } else {
            assert!(painted(&h, "Mitgliedschaften sofort."));
        }
        let chosen = |h: &Harness<'_, Launcher>, label: &str| {
            h.get_by_role_and_label(A11y::RadioButton, label)
                .accesskit_node()
                .toggled()
                == Some(egui::accesskit::Toggled::True)
        };
        assert!(chosen(&h, keep));
        if delete_messages {
            click_role(&mut h, A11y::RadioButton, "Meine Nachrichten auch löschen");
            h.run_steps(2);
            assert!(chosen(&h, "Meine Nachrichten auch löschen"));
        }
        type_into(&mut h, "Passwort", "geheim");
        press_last(&mut h, "Löschen");
        if grace > 0 {
            wait_for_label(
                &mut h,
                &format!("Dein Konto wird am {day} gelöscht. Melde dich an, um es zu behalten."),
            );
            assert_eq!(
                href(&mut h),
                "/login?reason=deleted&until=2036-12-01T10%3A00%3A00%2B00%3A00"
            );
        } else {
            wait_for_label(&mut h, "Dein Konto wurde gelöscht.");
            assert_eq!(href(&mut h), "/login?reason=deleted");
        }
        assert_eq!(
            deleted.lock().clone(),
            Some(json!({"password": "geheim", "keep_messages": !delete_messages}))
        );
    }
}

/// GEL-287: "Konto deaktivieren" sits above "Löschen" and,
/// while the account owns a server, names it with the deactivation's
/// own lead instead of asking for the password.
#[test]
fn deactivating_while_owning_a_server_leads_to_it() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-deactivate-owned");
    let api = FakeApi::start(true, |method, path, _| {
        page(method, path).or_else(|| workspace(method, path))
    });
    let mut h = launcher(&api, "/settings/security");
    wait_for(&mut h, "the page", |h| {
        !button(h, "Deaktivieren").is_empty()
    });
    wait_for(&mut h, "the servers", |_| api.saw("GET /servers"));
    h.run_steps(3);
    to_the_end(&mut h);
    let row = |h: &Harness<'_, Launcher>, label: &str| {
        button(h, label)[0]
            .accesskit_node()
            .bounding_box()
            .unwrap()
            .y0
    };
    assert!(row(&h, "Deaktivieren") < row(&h, "Löschen"));
    press(&mut h, "Deaktivieren", 0);
    wait_for_label(&mut h, "1 Mitglied");
    assert!(painted(&h, "Übergib oder lösche zuerst diese Server:"));
    assert!(h.query_by_label("Konto deaktivieren?").is_none());
    assert!(!api.saw("POST /me/deactivate"));
    // Unchanged by GEL-291: the row leads to the server's Gefahrenzone.
    assert!(h.query_by_label("Übergeben …").is_none());
    press(&mut h, "Servereinstellungen", 0);
    wait_for(&mut h, "server settings", |h| {
        h.query_by_label("Servereinstellungen").is_none()
    });
    let location = h.state_mut().app().expect("app").nav().location().clone();
    assert_eq!(location.path, format!("/s/{HOME}/settings"));
    assert_eq!(location.fragment, "server-settings-gefahrenzone");
}

/// GEL-287: with the password, a wrong one is said at its field and a
/// `409 owns_servers` on the way shows the servers; then the
/// deactivation leaves for /login?reason=deactivated, which says how to
/// restore the account.
#[test]
fn deactivating_the_account_with_the_password() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-deactivate");
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("POST", "/me/deactivate") if body.contains(r#""password":"geheim""#) => {
            flag.store(true, Ordering::SeqCst);
            Some(Reply::json(json!({"csrf_token": "n"})))
        }
        ("POST", "/me/deactivate") if body.contains(r#""password":"falsch""#) => {
            Some(Reply::status(
                422,
                json!({"error": "validation_failed", "message": "x",
                       "fields": {"password": "wrong"}}),
            ))
        }
        ("POST", "/me/deactivate") => Some(Reply::status(
            409,
            json!({"error": "owns_servers", "message": "x", "servers": [
                {"id": HOME, "name": "Wohnzimmer", "member_count": 5}
            ]}),
        )),
        ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
            json!({"user": null, "csrf_token": "n", "operator": false}),
        )),
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    wait_for(&mut h, "the page", |h| {
        !button(h, "Deaktivieren").is_empty()
    });
    wait_for(&mut h, "the servers", |_| api.saw("GET /servers"));
    h.run_steps(3);
    to_the_end(&mut h);
    press(&mut h, "Deaktivieren", 0);
    wait_for_label(&mut h, "Konto deaktivieren?");
    // Empty: nothing is sent.
    press_last(&mut h, "Deaktivieren");
    h.run_steps(4);
    assert!(!api.saw("POST /me/deactivate"));
    type_into(&mut h, "Passwort", "falsch");
    press_last(&mut h, "Deaktivieren");
    // The field's description says why.
    wait_for(&mut h, "the wrong password", |h| {
        input(h, "Passwort").is_some_and(|n| {
            n.accesskit_node().description().as_deref() == Some("Das Passwort stimmt nicht.")
        })
    });
    assert!(!done.load(Ordering::SeqCst));
    press_last(&mut h, "Abbrechen");
    h.run_steps(4);
    // The API knows of a server the list did not.
    press(&mut h, "Deaktivieren", 0);
    type_into(&mut h, "Passwort", "anders");
    press_last(&mut h, "Deaktivieren");
    wait_for_label(&mut h, "5 Mitglieder");
    press_last(&mut h, "Schließen");
    h.run_steps(4);
    press(&mut h, "Deaktivieren", 0);
    wait_for_label(&mut h, "Konto deaktivieren?");
    type_into(&mut h, "Passwort", "geheim");
    press_last(&mut h, "Deaktivieren");
    wait_for_label(&mut h, "Konto deaktiviert. Anmelden stellt es wieder her.");
    assert_eq!(href(&mut h), "/login?reason=deactivated");
    assert!(done.load(Ordering::SeqCst));
}

/// GEL-287: an account without a password confirms with its address,
/// and with two-factor sign-in the code goes along.
#[test]
fn deactivating_without_a_password_takes_the_address_and_the_code() {
    let _config = crate::platform::paths::testing::TempConfig::new("security-deactivate-email");
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/auth/methods") => Some(Reply::json(json!({
            "password": false,
            "providers": [],
            "passkeys": {"available": false, "registered": []},
            "two_factor": {"available": true, "since": "2036-01-01T00:00:00Z",
                           "recovery_codes_left": 10}
        }))),
        ("POST", "/me/deactivate")
            if body.contains(r#""email":"lena@example.test""#)
                && body.contains(r#""code":"123456""#) =>
        {
            flag.store(true, Ordering::SeqCst);
            Some(Reply::json(json!({"csrf_token": "n"})))
        }
        ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
            json!({"user": null, "csrf_token": "n", "operator": false}),
        )),
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    wait_for(&mut h, "the page", |h| {
        !button(h, "Deaktivieren").is_empty()
    });
    wait_for(&mut h, "the methods", |_| api.saw("GET /auth/methods"));
    wait_for(&mut h, "the servers", |_| api.saw("GET /servers"));
    h.run_steps(3);
    to_the_end(&mut h);
    press(&mut h, "Deaktivieren", 0);
    wait_for_label(&mut h, "Konto deaktivieren?");
    type_into(&mut h, "E-Mail-Adresse", " lena@example.test ");
    type_into(&mut h, "Code aus der Authenticator-App", "123456");
    press_last(&mut h, "Deaktivieren");
    wait_for_label(&mut h, "Konto deaktiviert. Anmelden stellt es wieder her.");
    assert_eq!(href(&mut h), "/login?reason=deactivated");
    assert!(done.load(Ordering::SeqCst));
}

/// Who is blocked, and since when.
#[test]
fn the_blocked_people_say_since_when() {
    let _config = crate::platform::paths::testing::TempConfig::new("privacy-blocks");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/users/me/blocks") => Some(Reply::json(json!([{
            "id": OTHER, "name": "Troll", "avatar_url": null,
            "created_at": "2026-11-01T12:00:00Z",
        }]))),
        _ => page(method, path),
    });
    let mut h = launcher(&api, "/settings/privacy");
    wait_for(&mut h, "the person", |h| {
        painted(h, "Seit 1. November 2026")
    });
}

/// `/login?reason=deleted` on its own.
#[test]
fn the_sign_in_page_says_the_account_is_gone() {
    let _config = crate::platform::paths::testing::TempConfig::new("login-deleted");
    let api = FakeApi::start(false, |_, _, _| None);
    let mut h = launcher(&api, "/login?reason=deleted");
    wait_for_label(&mut h, "Dein Konto wurde gelöscht.");
    assert!(
        h.query_by_label("Sitzung abgelaufen. Melde dich noch einmal an.")
            .is_none()
    );
}

/// An account that signs in with Google: a change an old sign-in may not
/// make asks for a fresh one in its dialog. One that fails says so there and
/// can be repeated; one that went through takes the question away.
#[test]
fn a_fresh_sign_in_answers_the_question_in_every_dialog() {
    const ASKS: &str = "Mit Google bestätigen";
    let failed = crate::rules::error_message("internal");
    let _config = crate::platform::paths::testing::TempConfig::new("security-reauth");
    let refuse = Arc::new(AtomicBool::new(true));
    let refused = refuse.clone();
    let done = Arc::new(AtomicUsize::new(0));
    let count = done.clone();
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/auth/methods") => Some(Reply::json(json!({
            "password": false,
            "providers": [{"id": "google", "name": "Google", "configured": true,
                           "connected": {"since": ago(9), "email": "lena@example.test"}}],
            "passkeys": {"available": true, "registered": [
                {"id": OTHER, "name": "MacBook", "created_at": ago(9), "last_used_at": null}]},
            "two_factor": {"available": true, "since": null, "recovery_codes_left": 0}
        }))),
        ("POST", "/auth/password" | "/auth/email" | "/auth/totp/setup" | "/me/deactivate")
        | ("DELETE", _) => Some(Reply::error(403, "reauth_required")),
        ("POST", "/auth/oidc/google/start") => Some(crate::screens::auth::tests::back_to_the_app(
            body,
            &"c".repeat(64),
        )),
        ("POST", "/auth/oidc/desktop/exchange") if refused.load(Ordering::SeqCst) => {
            Some(Reply::error(500, "internal"))
        }
        ("POST", "/auth/oidc/desktop/exchange") => {
            count.fetch_add(1, Ordering::SeqCst);
            Some(Reply::json(json!({
                "result": "signed_in", "user": crate::app::testkit::lena(), "csrf_token": "c2",
                "operator": false
            })))
        }
        _ => page(method, path),
    });
    // The row's button, a field to fill, the dialog's button.
    let dialogs = [
        (
            "security",
            "Festlegen",
            Some("Neues Passwort"),
            "Passwort festlegen",
        ),
        (
            "security",
            "Ändern",
            Some("Neue E-Mail-Adresse"),
            "Bestätigungslink senden",
        ),
        ("security", "Entfernen", None, "Entfernen"),
        ("security", "Einrichten", None, "Weiter"),
        ("devices", "Abmelden", None, "Abmelden"),
        (
            "security",
            "Deaktivieren",
            Some("E-Mail-Adresse"),
            "Deaktivieren",
        ),
    ];
    for (page, open, field, submit) in dialogs {
        refuse.store(true, Ordering::SeqCst);
        let mut h = launcher(&api, &format!("/settings/{page}"));
        let _opened = crate::screens::auth::tests::browser(&h, true);
        wait_for(&mut h, open, |h| !button(h, open).is_empty());
        crate::app::testkit::wait_until_idle(&mut h);
        if open == "Deaktivieren" {
            to_the_end(&mut h);
        }
        press(&mut h, open, 0);
        if let Some(field) = field {
            type_into(&mut h, field, "neu@example.test");
        }
        press_last(&mut h, submit);
        wait_for_label(&mut h, ASKS);
        press_last(&mut h, ASKS);
        wait_for(&mut h, "the failure", |h| painted(h, failed));
        assert!(!button(&h, ASKS).is_empty(), "{open}");
        refuse.store(false, Ordering::SeqCst);
        let before = done.load(Ordering::SeqCst);
        press_last(&mut h, ASKS);
        wait_for(&mut h, open, |_| done.load(Ordering::SeqCst) > before);
        crate::app::testkit::wait_until_idle(&mut h);
        assert!(button(&h, ASKS).is_empty(), "{open}");
        assert!(!painted(&h, failed), "{open}");
        assert!(!button(&h, submit).is_empty(), "{open}: the dialog stays");
    }
}
