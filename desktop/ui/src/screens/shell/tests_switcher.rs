//! The quick switcher's people and settings (GEL-200) in the whole app.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{By, NodeT, Queryable};
use gelabber_i18n::shell as texts;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click_role, focused_label, launcher, wait_for, wait_for_label,
    wait_for_path, wait_for_text, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

const BEN: &str = "00000000-0000-4000-8000-000000000041";
const DM: &str = "00000000-0000-4000-8000-0000000000d9";

/// Lena with her friend Ben, whom she has not written to.
fn with_ben(method: &str, path: &str) -> Option<Reply> {
    match (method, path) {
        ("GET", "/friends") => Some(Reply::json(json!({
            "friends": [{
                "user": {"id": BEN, "name": "Ben", "username": "bergziege", "avatar_url": null},
                "since": "2026-01-01T00:00:00Z"
            }],
            "incoming": [], "outgoing": []
        }))),
        _ => workspace(method, path),
    }
}

/// Types `text` into the open switcher.
fn search(h: &mut Harness, text: &str) {
    wait_for(h, "the switcher", |h| {
        h.query_by_role_and_label(Role::TextInput, texts::switcher_label())
            .is_some()
    });
    h.get_by_role_and_label(Role::TextInput, texts::switcher_label())
        .focus();
    h.run_steps(2);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

/// Enter on a person asks for the DM and opens it. A refusal says why, and
/// the switcher stays to try again.
#[test]
fn enter_on_a_person_opens_their_dm() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("switcher-person");
    let refuse = Arc::new(AtomicBool::new(true));
    let refusing = refuse.clone();
    let dm = || -> Value {
        json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": BEN, "name": "Ben", "avatar_url": null}
        })
    };
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("POST", "/dms") if refusing.load(Ordering::SeqCst) => {
            Some(Reply::error(403, "dm_not_allowed"))
        }
        ("POST", "/dms") => {
            let asked: Value = serde_json::from_str(body).expect("json");
            assert_eq!(asked["user_id"], BEN);
            Some(Reply::json(dm()))
        }
        ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm())),
        _ => with_ben(method, path),
    });
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_until_idle(&mut h);
    super::overlays::open_switcher(&h.ctx.clone());
    search(&mut h, "bergz");
    wait_for_label(&mut h, "Ben");
    h.key_press(Key::Enter);
    wait_for_text(&mut h, "Unterhaltung nicht geöffnet.");
    assert!(h.query_by_label(texts::switcher_title()).is_some());

    refuse.store(false, Ordering::SeqCst);
    h.key_press(Key::Enter);
    wait_for_path(&mut h, &format!("/d/{DM}"));
    h.run_steps(2);
    assert!(h.query_by_label(texts::switcher_title()).is_none());
}

/// Enter on a setting opens its area at the section, also when that is the
/// address already open.
#[test]
fn enter_on_a_setting_opens_it() {
    const OUTPUT: &str = "Lautsprecher";
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("switcher-setting");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_until_idle(&mut h);
    for _ in 0..2 {
        super::overlays::open_switcher(&h.ctx.clone());
        search(&mut h, "speakers");
        wait_for(&mut h, "the setting", |h| {
            h.query_by_role(Role::ListBoxOption).is_some_and(|row| {
                row.accesskit_node()
                    .label()
                    .is_some_and(|label| label.contains(OUTPUT))
            })
        });
        h.key_press(Key::Enter);
        wait_for(&mut h, "the setting with the focus", |h| {
            h.query_by_label(texts::switcher_title()).is_none()
                && focused_label(h).as_deref() == Some(OUTPUT)
        });
        let app = h.state_mut().app().expect("the app");
        assert_eq!(app.nav().location().path, "/settings/media");
        assert_eq!(app.nav().location().fragment, "output");
        // On to the row's control.
        wait_until_idle(&mut h);
        h.key_press(Key::Tab);
        h.run_steps(2);
        let by = By::new().predicate(|n| n.is_focused());
        assert_eq!(
            h.get(by).accesskit_node().role(),
            Role::ComboBox,
            "{:?}",
            focused_label(&h)
        );
    }
}

/// What stands in the switcher's field.
fn field(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Option<String> {
    let field = h.query_by_role_and_label(Role::TextInput, texts::switcher_label());
    field?.accesskit_node().value()
}

fn rows(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Vec<egui::Rect> {
    let rows = h.query_all_by_role(Role::ListBoxOption);
    rows.map(|row| row.rect()).collect()
}

/// GEL-909: the characters in the field narrow the list, a second click
/// takes that back, and typing goes on behind them. In a small window there
/// are five hits at once.
#[test]
fn the_toggles_in_the_field_narrow_the_list() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("switcher-toggles");
    let api = FakeApi::start(true, |method, path, _| {
        let mut reply = workspace(method, path)?;
        if path == format!("/servers/{HOME}") {
            let channels = reply.body["channels"].as_array_mut()?;
            for n in 0..6 {
                let mut more = channels[0].clone();
                more["id"] = json!(format!("00000000-0000-4000-8000-0000000005{n:02}"));
                more["name"] = json!(format!("raum-{n}"));
                more["kind"] = json!(if n == 0 { "voice" } else { "text" });
                channels.push(more);
            }
        }
        Some(reply)
    });
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut h, "musik");
    h.set_size(egui::vec2(480.0, 360.0));
    wait_until_idle(&mut h);
    super::overlays::open_switcher(&h.ctx.clone());
    wait_for(&mut h, "the switcher", |h| rows(h).len() > 4);
    h.run_steps(2);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 360.0));
    let whole = rows(&h)
        .into_iter()
        .filter(|row| window.contains_rect(*row));
    assert!(whole.count() >= 5, "{:?}", rows(&h));
    let all = rows(&h).len();
    click_role(&mut h, Role::Button, "Nur Sprachkanäle");
    wait_for(&mut h, "voice channels only", |h| rows(h).len() < all);
    assert_eq!(field(&h).as_deref(), Some("!"));
    h.event(egui::Event::Text("wohn".into()));
    h.run_steps(2);
    assert_eq!(field(&h).as_deref(), Some("!wohn"));
    click_role(&mut h, Role::Button, "Nur Server");
    h.run_steps(2);
    assert_eq!(field(&h).as_deref(), Some("*wohn"));
    click_role(&mut h, Role::Button, "Nur Server");
    h.run_steps(2);
    assert_eq!(field(&h).as_deref(), Some("wohn"));
}

/// GEL-909: the shortcut sheet takes a word at once and lists only what
/// fits it; the next time it is whole again. Two columns from 900px on.
#[test]
fn the_shortcut_sheet_is_searched() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("shortcut-search");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut h, "musik");
    wait_until_idle(&mut h);
    let open = |h: &mut Harness| {
        super::overlays::shortcut_sheet::press(h, super::overlays::shortcut_sheet::Row::Help, 0);
        wait_for_label(h, "Die wichtigsten");
        h.run_steps(2);
    };
    open(&mut h);
    let left = |h: &Harness, title: &str| h.get_by_label(title).rect().left();
    assert_eq!(left(&h, "Die wichtigsten"), left(&h, "Allgemein"));
    assert!(left(&h, "In der Nachrichtenliste") > left(&h, "Allgemein") + 300.0);
    h.set_size(egui::vec2(800.0, 600.0));
    wait_until_idle(&mut h);
    assert_eq!(left(&h, "In der Nachrichtenliste"), left(&h, "Allgemein"));
    h.event(egui::Event::Text("gif".into()));
    wait_for(&mut h, "only the hit", |h| {
        h.query_by_label("Die wichtigsten").is_none()
    });
    assert!(h.query_by_label_contains("GIF suchen").is_some());
    h.key_press(Key::Escape);
    wait_for(&mut h, "the sheet gone", |h| {
        h.query_by_label("Beim Schreiben").is_none()
    });
    open(&mut h);
}
