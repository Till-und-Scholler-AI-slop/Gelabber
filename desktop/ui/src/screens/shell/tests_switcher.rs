//! The quick switcher's people and settings (GEL-200) in the whole app.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_i18n::shell as texts;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, Reply, launcher, wait_for, wait_for_label, wait_for_path, wait_for_text,
    wait_until_idle, workspace,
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
        h.query_by_role_and_label(Role::TextInput, texts::switcher_placeholder())
            .is_some()
    });
    h.get_by_role_and_label(Role::TextInput, texts::switcher_placeholder())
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
fn enter_on_a_setting_opens_its_section() {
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
                    .is_some_and(|label| label.contains("Ausgabe"))
            })
        });
        h.key_press(Key::Enter);
        wait_for(&mut h, "the section with the focus", |h| {
            h.query_by_label(texts::switcher_title()).is_none()
                && h.query_by_role_and_label(Role::Heading, "Ausgabe")
                    .is_some_and(|heading| heading.accesskit_node().is_focused())
        });
        let app = h.state_mut().app().expect("the app");
        assert_eq!(app.nav().location().path, "/settings/audio");
        assert_eq!(app.nav().location().fragment, "output");
        // On to the controls under the heading.
        wait_until_idle(&mut h);
        h.key_press(Key::Tab);
        h.run_steps(2);
        assert!(
            h.query_by_role_and_label(Role::Heading, "Ausgabe")
                .is_some_and(|heading| !heading.accesskit_node().is_focused())
        );
    }
}
