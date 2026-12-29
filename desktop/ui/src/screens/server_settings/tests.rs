//! The pages as a whole: who sees which, what is saved how, and the
//! question before something unsaved is left; the pages of the server
//! itself and of its invites.

use std::sync::Arc;

use egui_kittest::Harness;
use gelabber_client::{Invite, Server};
use parking_lot::Mutex;
use uuid::Uuid;

use super::dates::expiry;
use super::invites::invite_line;
use super::pages::{self, Page};
use super::state;
use super::testing::{JONAS, Log, at, logged, with_jonas};
use crate::Launcher;
use crate::app::testkit::{click, click_node, click_role, id_of};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::controls;

fn jonas_link() -> Invite {
    serde_json::from_value(serde_json::json!({
        "code": "abcdefghjkmn", "server_id": Uuid::nil(), "created_by": Uuid::nil(),
        "created_at": "2026-12-01T12:00:00Z", "expires_at": null,
        "max_uses": null, "uses": 2,
        "creator_name": "Jonas", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
    }))
    .expect("invite")
}

#[test]
fn an_invite_row_says_how_often_and_how_long() {
    let now = 1_000_000_000_000.0;
    let mut link = jonas_link();
    assert_eq!(invite_line(&link, now), "2-mal benutzt, läuft nie ab");
    link.max_uses = Some(5);
    assert_eq!(invite_line(&link, now), "2 von 5 benutzt, läuft nie ab");
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    assert_eq!(invite_line(&link, now), "2 of 5 used, never expires");
}

/// GEL-127: a link's roles, in the list's order; a deleted one is gone.
#[test]
fn an_invite_row_shows_the_roles_the_link_gives() {
    use crate::app::testkit::{
        FakeApi, HOME, MODERATION, Reply, STAMMGAESTE, launcher, wait_for_label, workspace,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("invite-row-roles");
    let api = FakeApi::start(true, |method, path, _| {
        if (method, path) != ("GET", format!("/servers/{HOME}/invites").as_str()) {
            return workspace(method, path);
        }
        let link = |code: &str, roles: serde_json::Value| {
            let mut link = serde_json::to_value(jonas_link()).expect("link");
            link["code"] = code.into();
            link["role_ids"] = roles;
            link
        };
        Some(Reply::json(serde_json::json!([
            link(
                "mitrollenabc",
                serde_json::json!([STAMMGAESTE, MODERATION, Uuid::nil()])
            ),
            link("ohnerollenab", serde_json::json!([])),
        ])))
    });
    let mut h = launcher(&api, &at("einladungen"));
    wait_for_label(&mut h, "Neuen Link erstellen");
    wait_for_label(&mut h, "Stammgäste");
    let chips = |h: &Harness<'_, Launcher>, name: &str| {
        let top = h.get_by_label("Neuen Link erstellen").rect().bottom();
        h.query_all_by_label(name)
            .filter(|n| n.accesskit_node().role() == A11y::Label)
            .map(|n| n.rect())
            .filter(|r| r.top() > top)
            .collect::<Vec<_>>()
    };
    let (moderation, regulars) = (chips(&h, "Moderation"), chips(&h, "Stammgäste"));
    assert_eq!((moderation.len(), regulars.len()), (1, 1));
    assert!(moderation[0].right() < regulars[0].left());
}

#[test]
fn invite_expiry_words_in_english() {
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let now = 1_000_000_000_000.0;
    let at = |ms: f64| chrono::DateTime::from_timestamp_millis((now + ms) as i64).unwrap();
    assert_eq!(expiry(None, now), "never expires");
    assert_eq!(expiry(Some(&at(-1.0)), now), "expired");
    assert_eq!(
        expiry(Some(&at(6.0 * 86_400_000.0)), now),
        "expires in 6 days"
    );
    assert_eq!(expiry(Some(&at(3_600_000.0)), now), "expires in 1 hour");
}

#[test]
fn invite_expiry_words() {
    let now = 1_000_000_000_000.0;
    let at = |ms: f64| chrono::DateTime::from_timestamp_millis((now + ms) as i64).unwrap();
    assert_eq!(expiry(None, now), "läuft nie ab");
    assert_eq!(expiry(Some(&at(-1.0)), now), "abgelaufen");
    assert_eq!(
        expiry(Some(&at(6.0 * 86_400_000.0)), now),
        "läuft in 6 Tagen ab"
    );
    assert_eq!(
        expiry(Some(&at(30.0 * 60_000.0)), now),
        "läuft in 30 Minuten ab"
    );
    assert_eq!(expiry(Some(&at(3_600_000.0)), now), "läuft in 1 Stunde ab");
}

/// "Server erstellen" over a server's settings: two name fields in one
/// frame (debug builds panicked; release ones typed into both).
#[test]
fn the_add_server_dialog_over_the_settings_has_its_own_name_field() {
    use crate::app::testkit::{FakeApi, launcher, wait_for_label, workspace};
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("server-name-twice");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, &at("auftritt"));
    wait_for_label(&mut harness, "Servername");
    // The rail's placeholders give way to the server list and the button
    // moves up; the click waits for that.
    click_role(
        &mut harness,
        egui::accesskit::Role::Button,
        "Server hinzufügen",
    );
    wait_for_label(&mut harness, "Server erstellen");
    click(&mut harness, "Server erstellen");
    harness.run_steps(6);
    assert_eq!(harness.query_all_by_label("Name").count(), 1);
    harness.get_by_label("Servername");
}

/// Back on the page, the invites are fetched again.
#[test]
fn a_new_visit_loads_the_lists_again() {
    use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label};
    use std::sync::atomic::Ordering;
    let _config = TempConfig::new("server-settings-visit");
    let invites = Arc::<std::sync::atomic::AtomicUsize>::default();
    let api = FakeApi::start(true, with_jonas(Arc::default(), invites.clone()));
    let page = at("auftritt");
    let mut harness = launcher(&api, &page);
    wait_for_label(&mut harness, "Servername");
    wait_for(&mut harness, "the invites", |_| {
        invites.load(Ordering::SeqCst) == 1
    });
    let app = harness.state_mut().app().expect("app");
    app.navigate(&format!("/s/{HOME}"));
    harness.run_steps(4);
    let app = harness.state_mut().app().expect("app");
    app.navigate(&page);
    wait_for(&mut harness, "the invites again", |_| {
        invites.load(Ordering::SeqCst) == 2
    });
}

/// "Neuen Link erstellen" opens the shell's invite dialog: it asks for
/// the own links first and revokes the unused link it made on closing.
#[test]
fn the_settings_open_the_shared_invite_dialog() {
    use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, wait_for_label};
    use serde_json::{Value, json};
    let _config = TempConfig::new("settings-invite");
    let inner = with_jonas(Arc::default(), Arc::default());
    let api = FakeApi::start(true, move |method, path, body| {
        let base = format!("/servers/{HOME}/invites");
        if method == "GET" && path == format!("{base}/mine") {
            return Some(Reply::json(json!([])));
        }
        if method == "POST" && path == base {
            return Some(Reply::json(json!({
                "code": "ausdemmenue2", "server_id": HOME, "created_by": HOME,
                "created_at": "2026-01-01T00:00:00Z",
                "expires_at": "2026-01-08T00:00:00Z",
                "max_uses": null, "uses": 0,
                "creator_name": "Lena", "creator_avatar_url": null, "role_ids": [], "admits_directly": false
            })));
        }
        if method == "DELETE" && path.starts_with("/invites/") {
            return Some(Reply::json(Value::Null));
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("einladungen"));
    wait_for_label(&mut harness, "Neuen Link erstellen");
    click(&mut harness, "Neuen Link erstellen");
    wait_for(&mut harness, "the lookup and the new link", |_| {
        api.saw(&format!("GET /servers/{HOME}/invites/mine"))
            && api.saw(&format!("POST /servers/{HOME}/invites"))
    });
    crate::app::testkit::wait_until_idle(&mut harness);
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the revoke", |_| {
        api.saw("DELETE /invites/ausdemmenue2")
    });
}

/// Schutz (GEL-154): Mitglieder marks the member whose name holds a
/// blocked word, and Enter in the limit sends it with the words the server
/// holds.
#[test]
fn the_safety_page_marks_and_saves() {
    use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("server-settings-safety");
    let log = Log::default();
    let seen = log.clone();
    let inner = with_jonas(Arc::default(), Arc::default());
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path) == ("GET", "/auth/session") {
            return Some(Reply::json(serde_json::json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                "operator": false, "server_version": env!("CARGO_PKG_VERSION")
            })));
        }
        if path == format!("/servers/{HOME}/safety") {
            seen.lock().push((method.into(), path.into(), body.into()));
            return Some(Reply::json(serde_json::json!({
                "mention_limit": null, "blocked_name_words": ["spam"],
                "flagged_members": [JONAS]
            })));
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Name enthält ein gesperrtes Wort");
    click_role(&mut harness, A11y::Link, "Schutz");
    wait_for_label(&mut harness, "Gesperrte Wörter in Namen");
    let field = |h: &Harness<'_, Launcher>| {
        h.query_all_by_label("Erwähnungen pro Nachricht")
            .find(|n| n.accesskit_node().role() == A11y::TextInput)
            .map(id_of)
    };
    click_node(&mut harness, "the mention limit", field);
    harness
        .query_all_by_label("Erwähnungen pro Nachricht")
        .find(|n| n.accesskit_node().role() == A11y::TextInput)
        .expect("the field")
        .type_text("20");
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    let path = format!("/servers/{HOME}/safety");
    wait_for(&mut harness, "the save", |_| {
        !logged(&log, "PUT", &path).is_empty()
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PUT", &path)[0]).unwrap();
    assert_eq!(
        sent,
        serde_json::json!({
            "mention_limit": 20, "blocked_name_words": ["spam"],
            "wait_minutes": null, "min_account_age_days": null
        })
    );
}

/// GEL-841: what is typed while the safety form saves stays as an
/// unsaved change once the answer comes.
#[test]
fn a_draft_typed_during_a_safety_save_stays() {
    use crate::app::testkit::{FakeApi, HOME, Reply, click_node, launcher, wait_for};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("server-settings-draft");
    let log = Log::default();
    let seen = log.clone();
    let (answer, held) = std::sync::mpsc::channel::<()>();
    let held = parking_lot::Mutex::new(held);
    let inner = with_jonas(Arc::default(), Arc::default());
    let api = FakeApi::start(true, move |method, path, body| {
        if path == format!("/servers/{HOME}/safety") {
            seen.lock().push((method.into(), path.into(), body.into()));
            let limit = (method == "PUT").then(|| {
                held.lock().recv().expect("the test lets it go");
                20
            });
            return Some(Reply::json(serde_json::json!({
                "mention_limit": limit, "blocked_name_words": [],
                "flagged_members": [], "wait_minutes": null,
                "min_account_age_days": null, "joins_pause": null
            })));
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("schutz"));
    let limit = "Erwähnungen pro Nachricht";
    click_node(&mut harness, limit, |h| {
        h.query_by_role_and_label(A11y::TextInput, limit).map(id_of)
    });
    harness
        .get_by_role_and_label(A11y::TextInput, limit)
        .type_text("20");
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    let path = format!("/servers/{HOME}/safety");
    wait_for(&mut harness, "the save on its way", |_| {
        !logged(&log, "PUT", &path).is_empty()
    });

    let words = |h: &Harness<'_, Launcher>| {
        h.get_by_role_and_label(A11y::MultilineTextInput, "Gesperrte Wörter in Namen")
            .accesskit_node()
            .value()
            .unwrap_or_default()
    };
    let field =
        harness.get_by_role_and_label(A11y::MultilineTextInput, "Gesperrte Wörter in Namen");
    field.focus();
    harness.run_steps(2);
    harness.event(egui::Event::Text("werbung".into()));
    harness.run_steps(2);
    assert_eq!(words(&harness), "werbung");
    answer.send(()).expect("the answer waits");
    wait_for(&mut harness, "the answer", |h| {
        !state(&h.ctx).lock().safety.saving()
    });
    harness.run_steps(2);
    assert_eq!(words(&harness), "werbung");
    assert!(state(&harness.ctx).lock().safety.unsaved());
}

/// GEL-328: a server image picked in the chooser opens the crop
/// dialog first; "Anwenden" uploads it at 256×256.
#[test]
fn a_picked_server_image_uploads_once_cropped() {
    use crate::app::testkit::{FakeApi, HOME, Reply, launcher, raw_body, wait_for, workspace};
    use crate::platform::files::{Choosers, set_choosers};
    use egui_kittest::kittest::Queryable;
    let config = TempConfig::new("server-image-crop");
    let file = config.dir.join("icon.png");
    image::RgbaImage::from_pixel(300, 200, image::Rgba([200, 120, 40, 255]))
        .save(&file)
        .expect("png");
    let uploads: Arc<parking_lot::Mutex<Vec<Vec<u8>>>> = Default::default();
    let kept = uploads.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if (method, path) == ("PUT", format!("/servers/{HOME}/icon").as_str()) {
            kept.lock().push(raw_body());
            let mut server = workspace("GET", "/servers")?.body[0].clone();
            server["icon_url"] = "/api/server-icons/neu.jpg".into();
            return Some(Reply::json(server));
        }
        workspace(method, path)
    });
    let mut harness = launcher(&api, &at("auftritt"));
    // No chooser here: the window's own path field asks.
    set_choosers(
        &harness.ctx,
        Choosers {
            bus: None,
            portal: false,
            native: false,
            osascript: "gelabber-test-no-osascript".into(),
            zenity: "gelabber-test-no-zenity".into(),
            kdialog: "gelabber-test-no-kdialog".into(),
            downloads: None,
            start: Some(config.dir.clone()),
        },
    );
    click(&mut harness, "Bild hinzufügen");
    wait_for(&mut harness, "the path field", |h| {
        h.query_by_label("Dateipfad").is_some()
    });
    crate::screens::auth::tests::type_into(&mut harness, "Dateipfad", &file.display().to_string());
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the crop dialog", |h| {
        h.query_by_label("Bild zuschneiden").is_some()
    });
    crate::app::testkit::wait_until_idle(&mut harness);
    assert!(uploads.lock().is_empty());
    click(&mut harness, "Anwenden");
    wait_for(&mut harness, "the upload", |_| !uploads.lock().is_empty());
    let picture = image::load_from_memory(&uploads.lock()[0]).expect("an image");
    assert_eq!((picture.width(), picture.height()), (256, 256));
}

/// What was written, and with which body (of a picture its size).
type Writes = Arc<Mutex<Vec<(String, String)>>>;

/// Wohnzimmer with "Filme." and no banner, until written; or it is
/// `refused` to go without a description.
fn described_api(refused: bool) -> (crate::app::testkit::FakeApi, Writes) {
    use crate::app::testkit::{FakeApi, HOME, Reply, raw_body, workspace};
    let log = Writes::default();
    let kept = log.clone();
    let own = Mutex::new((serde_json::Value::Null, serde_json::json!("Filme.")));
    let api = FakeApi::start(true, move |method, path, body| {
        let base = format!("/servers/{HOME}");
        let banner = format!("{base}/banner");
        let mut own = own.lock();
        let fill = |server: &mut serde_json::Value,
                    own: &(serde_json::Value, serde_json::Value)| {
            server["banner_url"] = own.0.clone();
            server["description"] = own.1.clone();
        };
        if method == "PUT" && path == banner {
            let picture = image::load_from_memory(&raw_body()).expect("an image");
            let size = format!("{}x{}", picture.width(), picture.height());
            kept.lock().push(("PUT banner".into(), size));
            own.0 = "/api/server-banners/neu".into();
        } else if method == "DELETE" && path == banner {
            kept.lock().push(("DELETE banner".into(), String::new()));
            own.0 = serde_json::Value::Null;
        } else if method == "PATCH" && path == base {
            kept.lock().push(("PATCH".into(), body.to_owned()));
            if refused {
                let mut reply = Reply::error(422, "validation_failed");
                reply.body["fields"] = serde_json::json!({"description": "required"});
                return Some(reply);
            }
            let sent: serde_json::Value = serde_json::from_str(body).ok()?;
            own.1 = sent["description"].clone();
        } else {
            let mut reply = workspace(method, path)?;
            match path {
                "/servers" => fill(&mut reply.body[0], &own),
                p if p == base => fill(&mut reply.body, &own),
                _ => {}
            }
            return Some(reply);
        }
        let mut server = workspace("GET", "/servers")?.body[0].clone();
        fill(&mut server, &own);
        Some(Reply::json(server))
    });
    (api, log)
}

fn described(harness: &Harness<'_, Launcher>) -> (String, String) {
    use egui_kittest::kittest::{NodeT, Queryable};
    let field =
        harness.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Beschreibung");
    let node = field.accesskit_node();
    (
        node.value().unwrap_or_default(),
        node.description().unwrap_or_default(),
    )
}

fn describe(harness: &mut Harness<'_, Launcher>, text: &str) {
    use egui_kittest::kittest::Queryable;
    let role = egui::accesskit::Role::MultilineTextInput;
    harness.get_by_role_and_label(role, "Beschreibung").focus();
    harness.step();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.step();
    if text.is_empty() {
        harness.key_press(egui::Key::Backspace);
    } else {
        harness
            .get_by_role_and_label(role, "Beschreibung")
            .type_text(text);
    }
    harness.step();
}

/// GEL-130: a banner uploads at 960×320 once cropped, and goes again.
#[test]
fn a_banner_uploads_once_cropped_and_goes_again() {
    use crate::app::testkit::{wait_for, wait_until_idle};
    use egui_kittest::kittest::Queryable;
    let config = TempConfig::new("server-banner");
    let file = config.dir.join("wide.png");
    image::RgbaImage::from_pixel(400, 300, image::Rgba([40, 160, 40, 255]))
        .save(&file)
        .expect("png");
    let (api, log) = described_api(false);
    let mut harness = unsaved_page(&api);
    assert!(harness.query_by_label("Banner entfernen").is_none());
    let ctx = harness.ctx.clone();
    let file = controls::ImageFile::Path(file);
    let flow = controls::ImageFlow::open(&ctx, file, crate::widgets::crop::CropTarget::BANNER);
    state(&ctx).lock().profile.banner.image = Some(flow);
    wait_for(&mut harness, "the crop dialog", |h| {
        h.query_by_label("Bild zuschneiden").is_some()
    });
    wait_until_idle(&mut harness);
    assert!(log.lock().is_empty());
    click(&mut harness, "Anwenden");
    wait_for(&mut harness, "the banner", |h| {
        h.query_by_label("Banner entfernen").is_some()
    });
    click(&mut harness, "Banner entfernen");
    wait_for(&mut harness, "no banner", |h| {
        h.query_by_label("Banner entfernen").is_none() && log.lock().len() > 1
    });
    let expected = [("PUT banner", "960x320"), ("DELETE banner", "")];
    assert_eq!(*log.lock(), expected.map(|(a, b)| (a.into(), b.into())));
}

/// GEL-130: the description saves without the name, and is unsaved
/// until then: "Verwerfen" brings it back.
#[test]
fn the_description_saves_alone_and_resets() {
    use crate::app::testkit::{click_role, click_save, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("server-description");
    let (api, log) = described_api(false);
    let mut harness = unsaved_page(&api);
    assert_eq!(described(&harness).0, "Filme.");
    describe(&mut harness, "Spiele.");
    wait_for_label(&mut harness, "Verwerfen");
    click_role(&mut harness, A11y::Button, "Verwerfen");
    wait_for(&mut harness, "the reset", |h| described(h).0 == "Filme.");

    describe(&mut harness, "Spiele und Filme.");
    click_save(&mut harness);
    wait_for(&mut harness, "the save", |h| {
        h.query_by_label("Verwerfen").is_none()
    });
    assert_eq!(described(&harness).0, "Spiele und Filme.");
    let sent = r#"{"description":"Spiele und Filme."}"#;
    assert_eq!(*log.lock(), [("PATCH".to_owned(), sent.to_owned())]);
}

/// GEL-130: while the server is in the directory its description cannot
/// go, and the field says why.
#[test]
fn a_listed_server_keeps_its_description() {
    use crate::app::testkit::{click_save, wait_for};
    let _config = TempConfig::new("server-listed-text");
    let (api, _log) = described_api(true);
    let mut harness = unsaved_page(&api);
    describe(&mut harness, "");
    click_save(&mut harness);
    wait_for(&mut harness, "the reason", |h| {
        described(h)
            .1
            .contains("Im Verzeichnis braucht der Server eine Beschreibung.")
    });
}

/// GEL-203: the member list's "…" holds the server's default notification
/// level, saved as it is picked and shown as the server answered.
#[test]
fn the_default_notification_level_is_saved_as_picked() {
    use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, workspace};
    use egui::accesskit::{Role as A11y, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("server-settings-notify");
    let log = Log::default();
    let seen = log.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path) == ("PATCH", format!("/servers/{HOME}").as_str()) {
            seen.lock().push((method.into(), path.into(), body.into()));
            let mut server = workspace("GET", "/servers")?.body[0].clone();
            server["default_notify_level"] = "mentions".into();
            return Some(Reply::json(server));
        }
        workspace(method, path)
    });
    let mut harness = launcher(&api, &at("mitglieder"));
    click_role(&mut harness, A11y::Button, "Weitere Aktionen");
    click_role(&mut harness, A11y::Button, "Standard für neue Mitglieder");
    let toggled = |h: &Harness<'_, Launcher>, label: &str| {
        h.query_by_label(label)
            .and_then(|n| n.accesskit_node().toggled())
    };
    wait_for(&mut harness, "the default level", |h| {
        toggled(h, "Alle Nachrichten") == Some(Toggled::True)
    });
    assert_eq!(toggled(&harness, "Nur @Erwähnungen"), Some(Toggled::False));
    click(&mut harness, "Nur @Erwähnungen");
    let path = format!("/servers/{HOME}");
    wait_for(&mut harness, "the answer", |h| {
        toggled(h, "Nur @Erwähnungen") == Some(Toggled::True)
            && !logged(&log, "PATCH", &path).is_empty()
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PATCH", &path)[0]).unwrap();
    assert_eq!(
        sent,
        serde_json::json!({"default_notify_level": "mentions"})
    );
    assert_eq!(toggled(&harness, "Alle Nachrichten"), Some(Toggled::False));
}

/// Regeln und Begrüßung of a server whose settings hold `welcome`, the writes to
/// the server going to the log.
fn welcome_page(
    log: &Log,
    welcome: serde_json::Value,
) -> (
    crate::app::testkit::FakeApi,
    egui_kittest::Harness<'static, crate::setup::Launcher>,
) {
    use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for_label, workspace};
    let seen = log.clone();
    let held = parking_lot::Mutex::new(welcome);
    let put = |server: &mut serde_json::Value, held: &serde_json::Value| {
        for (field, value) in held.as_object().unwrap() {
            server[field] = value.clone();
        }
    };
    let api = FakeApi::start(true, move |method, path, body| {
        let home = format!("/servers/{HOME}");
        if (method, path) == ("PATCH", home.as_str()) {
            seen.lock().push((method.into(), path.into(), body.into()));
            let mut patch: serde_json::Value = serde_json::from_str(body).unwrap();
            if patch["system_channel_id"] == "" {
                patch["system_channel_id"] = serde_json::Value::Null;
            }
            put(&mut held.lock(), &patch);
            let mut server = workspace("GET", "/servers")?.body[0].clone();
            put(&mut server, &held.lock());
            return Some(Reply::json(server));
        }
        let mut reply = workspace(method, path)?;
        if path == "/servers" {
            put(&mut reply.body[0], &held.lock());
        } else if path == home {
            put(&mut reply.body, &held.lock());
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &at("regeln"));
    wait_for_label(&mut harness, "Willkommenstext");
    (api, harness)
}

/// GEL-138: switched on, the lines go to the first channel that new
/// members see; one limited to roles can be chosen and says so.
#[test]
fn the_welcome_messages_switch_on_and_off_and_take_a_channel() {
    use crate::app::testkit::{ALLGEMEIN, HOME, SPIELE, wait_for};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    const CHANNEL: &str = "Kanal für Willkommensnachrichten";
    const LINES: &str = "Willkommensnachrichten";
    const NOTE: &str = "Neue Mitglieder sehen diesen Kanal nicht.";
    let _config = TempConfig::new("server-settings-welcome");
    let log = Log::default();
    let off = serde_json::json!({"system_channel_id": null});
    let (_api, mut harness) = welcome_page(&log, off);
    let path = format!("/servers/{HOME}");
    let saved = |h: &mut Harness<'_, Launcher>, n: usize| {
        wait_for(h, "the save", |_| logged(&log, "PATCH", &path).len() == n);
        crate::app::testkit::wait_until_idle(h);
    };
    // The row and the switch in it share the label.
    let switch = |h: &mut Harness<'_, Launcher>| {
        click_node(h, LINES, |h| h.query_all_by_label(LINES).next().map(id_of));
    };
    assert!(harness.query_by_label(CHANNEL).is_none());
    switch(&mut harness);
    saved(&mut harness, 1);
    assert!(!crate::screens::auth::tests::painted(&harness, NOTE));
    click(&mut harness, CHANNEL);
    click_role(&mut harness, A11y::ListBoxOption, "spiele");
    saved(&mut harness, 2);
    assert!(crate::screens::auth::tests::painted(&harness, NOTE));
    switch(&mut harness);
    saved(&mut harness, 3);
    assert!(harness.query_by_label(CHANNEL).is_none());
    let sent: Vec<serde_json::Value> = logged(&log, "PATCH", &path)
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(
        sent,
        [ALLGEMEIN, SPIELE, ""].map(|id| serde_json::json!({"system_channel_id": id}))
    );
}

/// Raid protection (GEL-157): each wait goes to the server as it is picked,
/// with the other one as it stands. The address is the one links from
/// before v0.34 have.
#[test]
fn the_waits_are_saved_as_picked() {
    use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    let _config = TempConfig::new("server-settings-waits");
    let log = Log::default();
    let seen = log.clone();
    let inner = with_jonas(Arc::default(), Arc::default());
    let held = Mutex::new(serde_json::json!({
        "mention_limit": null, "blocked_name_words": [], "flagged_members": [],
        "wait_minutes": 60, "min_account_age_days": null, "joins_pause": null
    }));
    let api = FakeApi::start(true, move |method, path, body| {
        if path == format!("/servers/{HOME}/safety") {
            let mut held = held.lock();
            if method == "PUT" {
                seen.lock().push((method.into(), path.into(), body.into()));
                let sent: serde_json::Value = serde_json::from_str(body).unwrap();
                for (field, value) in sent.as_object().unwrap() {
                    held[field] = value.clone();
                }
            }
            return Some(Reply::json(held.clone()));
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("sicherheit"));
    wait_for_label(&mut harness, "Konto muss älter sein als");
    let path = format!("/servers/{HOME}/safety");
    let sent = |n: usize| -> serde_json::Value {
        serde_json::from_str(&logged(&log, "PUT", &path)[n]).unwrap()
    };
    click(&mut harness, "Konto muss älter sein als");
    click_role(&mut harness, A11y::ListBoxOption, "7 Tage");
    wait_for(&mut harness, "the age", |_| {
        logged(&log, "PUT", &path).len() == 1
    });
    assert_eq!(
        sent(0),
        serde_json::json!({
            "mention_limit": null, "blocked_name_words": [],
            "wait_minutes": 60, "min_account_age_days": 7
        })
    );
    click(&mut harness, "Wartezeit für neue Mitglieder");
    click_role(&mut harness, A11y::ListBoxOption, "Aus");
    wait_for(&mut harness, "the wait", |_| {
        logged(&log, "PUT", &path).len() == 2
    });
    assert_eq!(
        sent(1),
        serde_json::json!({
            "mention_limit": null, "blocked_name_words": [],
            "wait_minutes": null, "min_account_age_days": 7
        })
    );
}

/// "Auftritt", once everything is read.
fn unsaved_page(api: &crate::app::testkit::FakeApi) -> Harness<'static, Launcher> {
    use crate::app::testkit::{launcher, wait_for_label, wait_until_idle};
    let mut harness = launcher(api, &at("auftritt"));
    wait_for_label(&mut harness, "Servername");
    wait_until_idle(&mut harness);
    harness
}

fn name_value(harness: &Harness<'_, Launcher>) -> Option<String> {
    use egui_kittest::kittest::{NodeT, Queryable};
    harness
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Servername")
        .accesskit_node()
        .value()
}

/// GEL-134: Esc, a link in the sidebar and the window's close button
/// ask before an unsaved name is lost; "Weiter bearbeiten" stays with it,
/// "Verwerfen" goes where the user wanted to.
#[test]
fn an_unsaved_name_asks_before_it_is_lost() {
    use crate::app::testkit::{
        FakeApi, HOME, SPIELE, click_last, wait_for, wait_for_label, wait_for_path, workspace,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    const QUESTION: &str = "Änderungen speichern?";
    let _config = TempConfig::new("settings-unsaved");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = unsaved_page(&api);
    crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
    wait_for_label(&mut harness, "Verwerfen");
    let typed = name_value(&harness);

    harness.key_press(egui::Key::Escape);
    wait_for_label(&mut harness, QUESTION);
    click_role(&mut harness, A11y::Button, "Weiter bearbeiten");
    wait_for(&mut harness, "the question to go", |h| {
        h.query_by_label(QUESTION).is_none()
    });
    assert_eq!(name_value(&harness), typed);
    wait_for_path(&mut harness, &format!("/s/{HOME}/settings"));

    let app = harness.state_mut().app().expect("the app");
    assert!(app.nav_mut().holds_window());
    wait_for_label(&mut harness, QUESTION);
    wait_for_label(&mut harness, "Nicht gespeichert: „Auftritt“.");
    click_role(&mut harness, A11y::Button, "Weiter bearbeiten");
    wait_for(&mut harness, "the question to go", |h| {
        h.query_by_label(QUESTION).is_none()
    });

    let channel = format!("/s/{HOME}/c/{SPIELE}");
    harness
        .state_mut()
        .app()
        .expect("the app")
        .navigate(&channel);
    wait_for_label(&mut harness, QUESTION);
    // The page's bar has one too.
    click_last(&mut harness, A11y::Button, "Verwerfen");
    wait_for_path(&mut harness, &channel);
}

/// GEL-134: a save that ends while the question is open leaves without
/// an answer; the question goes with the page, so the next settings page
/// shows none and closes on Esc.
#[test]
fn a_save_that_ends_takes_the_leave_question_along() {
    use crate::app::testkit::{
        FakeApi, HOME, click_save, wait_for_label, wait_for_path, wait_until, workspace,
    };
    use egui_kittest::kittest::Queryable;
    const QUESTION: &str = "Änderungen speichern?";
    let _config = TempConfig::new("settings-late-save");
    let gate = Arc::new(parking_lot::Mutex::new(()));
    let saves = gate.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        let path_of_server = format!("/servers/{HOME}");
        if (method, path) == ("PATCH", path_of_server.as_str()) {
            drop(saves.lock());
            let mut reply = workspace("GET", path)?;
            reply.body["name"] = "Wohnzimmer neu".into();
            return Some(reply);
        }
        workspace(method, path)
    });
    let mut harness = unsaved_page(&api);
    crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
    let saving = gate.lock();
    click_save(&mut harness);
    harness.key_press(egui::Key::Escape);
    wait_for_label(&mut harness, QUESTION);
    drop(saving);
    wait_until(&mut harness, "the settings to close", |h| {
        let app = h.state_mut().app().expect("the app");
        app.nav().location().path != format!("/s/{HOME}/settings")
    });

    let app = harness.state_mut().app().expect("the app");
    app.navigate("/settings/appearance");
    wait_for_path(&mut harness, "/settings/appearance");
    harness.run_steps(3);
    assert!(harness.query_by_label(QUESTION).is_none());
    harness.key_press(egui::Key::Escape);
    wait_until(&mut harness, "Esc to close the page", |h| {
        let app = h.state_mut().app().expect("the app");
        app.nav().location().path != "/settings/appearance"
    });
}

/// GEL-134: the app's own move, as when the user was removed from the
/// server, takes the open question along.
#[test]
fn the_apps_own_move_takes_the_leave_question_along() {
    use crate::app::testkit::{FakeApi, wait_for_label, wait_for_path, workspace};
    use egui_kittest::kittest::Queryable;
    const QUESTION: &str = "Änderungen speichern?";
    let _config = TempConfig::new("settings-own-move");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = unsaved_page(&api);
    crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
    harness.key_press(egui::Key::Escape);
    wait_for_label(&mut harness, QUESTION);
    let app = harness.state_mut().app().expect("the app");
    app.nav_mut().replace("/settings/appearance");
    wait_for_path(&mut harness, "/settings/appearance");
    harness.run_steps(3);
    assert!(harness.query_by_label(QUESTION).is_none());
}

/// GEL-134: "Speichern" in the question saves and goes on; refused, the page
/// stays with what is wrong.
#[test]
fn the_leave_question_saves_and_goes_on() {
    use crate::app::testkit::{
        FakeApi, HOME, SPIELE, click_last, wait_for, wait_for_label, wait_for_path, workspace,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    const QUESTION: &str = "Änderungen speichern?";
    let _config = TempConfig::new("settings-save-leave");
    let log = Log::default();
    let seen = log.clone();
    let server = format!("/servers/{HOME}");
    let own = server.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path) == ("PATCH", own.as_str()) {
            seen.lock().push((method.into(), path.into(), body.into()));
            let mut server = workspace("GET", "/servers")?.body[0].clone();
            server["name"] = "Wohnzimmer neu".into();
            return Some(crate::app::testkit::Reply::json(server));
        }
        workspace(method, path)
    });
    let mut harness = unsaved_page(&api);
    let channel = format!("/s/{HOME}/c/{SPIELE}");
    let go = |h: &mut Harness<'_, Launcher>| {
        h.state_mut().app().expect("the app").navigate(&channel);
        wait_for_label(h, QUESTION);
        click_last(h, A11y::Button, "Speichern");
    };
    // An empty name is refused before it is sent.
    harness
        .get_by_role_and_label(A11y::TextInput, "Servername")
        .focus();
    harness.step();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.key_press(egui::Key::Backspace);
    harness.step();
    go(&mut harness);
    wait_for(&mut harness, "the question to go", |h| {
        h.query_by_label(QUESTION).is_none()
    });
    assert!(logged(&log, "PATCH", &server).is_empty());
    wait_for_path(&mut harness, &format!("/s/{HOME}/settings"));

    crate::screens::auth::tests::type_into(&mut harness, "Servername", "Wohnzimmer neu");
    go(&mut harness);
    wait_for_path(&mut harness, &channel);
    assert_eq!(
        logged(&log, "PATCH", &server),
        [r#"{"name":"Wohnzimmer neu"}"#]
    );
}

/// GEL-134: another page of the settings opens without a question; what was
/// typed stays, and the list marks its page.
#[test]
fn an_unsaved_name_survives_the_way_to_another_page() {
    use crate::app::testkit::{FakeApi, wait_for_label, workspace};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("settings-section");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = unsaved_page(&api);
    crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
    wait_for_label(&mut harness, "Verwerfen");
    let typed = name_value(&harness);

    click_role(&mut harness, A11y::Link, "Rollen");
    wait_for_label(&mut harness, "Neue Rolle");
    assert!(harness.query_by_label("Änderungen speichern?").is_none());
    assert!(harness.query_by_label("Servername").is_none());
    let app = harness.state_mut().app().expect("the app");
    assert!(app.nav().unsaved());
    let mark = harness
        .get_by_role_and_label(A11y::Link, "Auftritt")
        .accesskit_node()
        .description();
    assert_eq!(mark.as_deref(), Some("Nicht gespeichert"));

    click_role(&mut harness, A11y::Link, "Auftritt");
    wait_for_label(&mut harness, "Servername");
    assert_eq!(name_value(&harness), typed);
}

/// GEL-134: "Verwerfen" brings the saved name back without a
/// question, and leaving asks nothing then.
#[test]
fn a_reset_name_is_nothing_unsaved() {
    use crate::app::testkit::{
        FakeApi, HOME, click_role, wait_for, wait_for_label, wait_until, workspace,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("settings-reset");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = unsaved_page(&api);
    assert!(harness.query_by_label("Verwerfen").is_none());
    crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
    click_role(&mut harness, A11y::Button, "Verwerfen");
    wait_for(&mut harness, "the reset", |h| {
        h.query_by_label("Verwerfen").is_none()
    });
    assert_eq!(name_value(&harness).as_deref(), Some("Wohnzimmer"));
    harness.key_press(egui::Key::Escape);
    wait_until(&mut harness, "the settings to close", |h| {
        let app = h.state_mut().app().expect("the app");
        app.nav().location().path != format!("/s/{HOME}/settings")
    });
    wait_for_label(&mut harness, "Einstellungen");
}

/// GEL-134: "Server löschen" waits for the exact name; the unsaved
/// form goes with the server, without a second question.
#[test]
fn the_owner_deletes_the_server_by_its_name() {
    use crate::app::testkit::{
        FakeApi, HOME, Reply, click_last, click_section, wait_for, wait_for_label, wait_until,
        workspace,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("settings-delete");
    let api = FakeApi::start(true, |method, path, _| {
        if (method, path) == ("DELETE", format!("/servers/{HOME}").as_str()) {
            return Some(Reply::status(204, serde_json::Value::Null));
        }
        let mut reply = workspace(method, path)?;
        match path {
            "/servers" => reply.body[0]["role"] = "owner".into(),
            p if p == format!("/servers/{HOME}") => reply.body["role"] = "owner".into(),
            _ => {}
        }
        Some(reply)
    });
    let mut harness = unsaved_page(&api);
    crate::screens::auth::tests::type_into(&mut harness, "Servername", " neu");
    click_section(&mut harness, "Weitergeben oder löschen");
    click_last(&mut harness, A11y::Button, "Server löschen");
    wait_for_label(&mut harness, "Server „Wohnzimmer“ endgültig löschen?");
    let field = "Name des Servers zur Bestätigung";
    let waits = |h: &Harness<'_, Launcher>| {
        h.query_all_by_role_and_label(A11y::Button, "Server löschen")
            .last()
            .expect("the button")
            .accesskit_node()
            .is_disabled()
    };
    assert!(waits(&harness));
    crate::screens::auth::tests::type_into(&mut harness, field, "Wohn");
    harness.step();
    assert!(waits(&harness));
    crate::screens::auth::tests::type_into(&mut harness, field, "zimmer");
    harness.step();
    assert!(!waits(&harness));
    click_last(&mut harness, A11y::Button, "Server löschen");
    let delete = format!("DELETE /servers/{HOME}");
    wait_for(&mut harness, "the delete", |_| api.saw(&delete));
    wait_until(&mut harness, "the way off the page", |h| {
        let app = h.state_mut().app().expect("the app");
        app.nav().location().path != format!("/s/{HOME}/settings")
    });
    assert!(harness.query_by_label("Änderungen speichern?").is_none());
}

/// Which pages the server `with` changes shows, by their ids.
fn pages_of(with: serde_json::Value, directory: Option<bool>) -> Vec<&'static str> {
    use crate::app::testkit::workspace;
    let mut server = workspace("GET", "/servers").expect("the list").body[0].clone();
    for (field, value) in with.as_object().expect("fields") {
        server[field] = value.clone();
    }
    let server: Server = serde_json::from_value(server).expect("a server");
    let pages = pages::shown(&server, directory);
    pages.into_iter().map(Page::id).collect()
}

/// Each right brings its pages: requests and bans go with
/// `moderate_members`, reports with `manage_messages` (GEL-136), the server
/// itself with `manage_server`; the directory and the server's end are the
/// owner's.
#[test]
fn the_pages_follow_the_rights() {
    use serde_json::json;
    let member =
        |rights: &[&str]| pages_of(json!({"role": "member", "permissions": rights}), Some(true));
    assert_eq!(member(&["view_channels"]), ["mitglieder"]);
    assert_eq!(member(&["manage_messages"]), ["offen", "mitglieder"]);
    assert_eq!(
        member(&["moderate_members"]),
        ["offen", "mitglieder", "sperren", "protokoll"]
    );
    let managed = [
        "auftritt",
        "regeln",
        "emojis",
        "mitglieder",
        "rollen",
        "einladungen",
        "schutz",
        "protokoll",
        "bots",
        "statistik",
    ];
    assert_eq!(member(&["manage_server"]), managed);
    let owner = pages_of(json!({"role": "owner"}), Some(false));
    assert_eq!(owner.len(), pages::PAGES.len());
    // Until the instance answered, nobody knows of a directory (GEL-219).
    let asked = pages_of(json!({"role": "owner"}), None);
    assert!(!asked.contains(&"verzeichnis"));
    assert_eq!(asked.len() + 1, owner.len());
}

/// Links that name a section of the page before v0.34 lead to where it went.
#[test]
fn the_old_sections_lead_to_their_pages() {
    for (old, page) in [
        ("allgemein", Page::Profile),
        ("beitrittsanfragen", Page::Open),
        ("gemeldet", Page::Open),
        ("sicherheit", Page::Safety),
        ("integrationen", Page::Bots),
        ("vorlagen", Page::Handover),
        ("gefahrenzone", Page::Handover),
        ("rollen", Page::Roles),
        ("mitglieder", Page::Members),
    ] {
        let fragment = format!("server-settings-{old}");
        assert_eq!(Page::of_fragment(&fragment), Some(page), "{old}");
    }
    assert_eq!(Page::of_fragment("rollen"), None);
}

/// Who may only look sees the members at once: no list of pages, and the
/// channels stay beside them.
#[test]
fn a_member_sees_the_members_alone() {
    use crate::app::testkit::{FakeApi, HOME, launcher, member_workspace, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("settings-member");
    let api = FakeApi::start(true, |method, path, _| member_workspace(method, path));
    let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
    wait_for_label(&mut harness, "Mitglieder suchen");
    wait_for_label(&mut harness, "allgemein");
    for page in ["Mitglieder", "Rollen", "Auftritt"] {
        let link = harness.query_by_role_and_label(A11y::Link, page);
        assert!(link.is_none(), "{page}");
    }
}

/// In the smallest window the list is a page of its own: it reaches its last
/// entry, "Zurück" leads back to it, and nothing on a page sticks out.
#[test]
fn every_page_can_be_used_in_a_small_window() {
    use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_path, wait_until_idle, workspace};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("settings-small");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let list = format!("/s/{HOME}/settings");
    let mut h = launcher(&api, &list);
    // In a large window the first page stands beside the list.
    wait_until_idle(&mut h);
    h.set_size(egui::vec2(480.0, 360.0));
    wait_until_idle(&mut h);
    click_role(&mut h, A11y::Button, "Zurück");
    wait_for_path(&mut h, &list);
    wait_until_idle(&mut h);
    let labels = [
        "Auftritt",
        "Regeln und Begrüßung",
        "Emoji",
        "Mitglieder",
        "Rollen",
        "Einladungen",
        "Schutz",
        "Gesperrt",
        "Verlauf",
        "Bots und Webhooks",
        "Statistik",
        "Weitergeben oder löschen",
    ];
    for label in labels {
        h.get_by_role_and_label(A11y::Link, label).scroll_to_me();
        wait_until_idle(&mut h);
        click_role(&mut h, A11y::Link, label);
        wait_until_idle(&mut h);
        h.get_by_role_and_label(A11y::Heading, label);
        for role in [
            A11y::Button,
            A11y::Link,
            A11y::Switch,
            A11y::TextInput,
            A11y::MultilineTextInput,
            A11y::ComboBox,
            A11y::RadioButton,
        ] {
            for node in h.query_all_by_role(role) {
                let (rect, name) = (node.rect(), node.accesskit_node().label());
                assert!(
                    rect.left() >= 0.0 && rect.right() <= 480.0,
                    "{label}: {name:?} at {rect:?}"
                );
            }
        }
        click_role(&mut h, A11y::Button, "Zurück");
        wait_for_path(&mut h, &list);
        wait_until_idle(&mut h);
    }
}
