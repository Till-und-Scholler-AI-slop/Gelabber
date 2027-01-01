//! The list of areas, the search over it and the ways through the pages,
//! in the whole app against a stand-in server.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use super::pages::Page;
use super::{search, section};
use crate::Launcher;
use crate::app::testkit::{
    FakeApi, Reply, click_last, click_role, focused_label, launcher, wait_for, wait_for_label,
    wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type App = Harness<'static, Launcher>;

const AREAS: [&str; 8] = [
    "Profil",
    "Anmeldung & Sicherheit",
    "Privatsphäre",
    "Benachrichtigungen",
    "Ton & Video",
    "Darstellung",
    "Tastenkürzel",
    "App & Hilfe",
];

/// Lena's workspace with an account that can use every kind of sign-in.
fn server() -> FakeApi {
    FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/auth/methods") => Some(Reply::json(json!({
            "password": true,
            "providers": [],
            "passkeys": {"available": true, "registered": []},
            "two_factor": {"available": true, "since": null, "recovery_codes_left": 0}
        }))),
        ("GET", "/auth/sessions") => Some(Reply::json(json!({"sessions": [
            {"id": "00000000-0000-4000-8000-0000000000d1", "client": "desktop", "os": "linux",
             "version": "0.34", "created_at": "2036-01-01T00:00:00Z",
             "last_used_at": "2036-01-01T00:00:00Z", "current": true, "new": false}
        ]}))),
        ("GET", "/me/display-settings") => Some(Reply::json(
            json!({"autoplay_gifs": true, "link_previews": true, "reactions": true}),
        )),
        ("GET", "/me/typing-style") => Some(Reply::json(json!({"style": "dots"}))),
        ("GET", "/privacy") => Some(Reply::json(json!({
            "message_requests": true, "friend_requests": "everyone",
            "card_friends_only": false
        }))),
        ("GET", "/me/export") => Some(Reply::json(
            json!({"export": null, "mail": false, "max_bytes": 10_737_418_240_u64}),
        )),
        ("GET", "/me/upload-quota") => Some(Reply::json(json!({
            "used": 0, "limit": 1024 * 1024 * 1024, "resets_at": "2036-11-12T00:00:00Z",
            "file_max": 100 * 1024 * 1024, "message_max": 100 * 1024 * 1024
        }))),
        _ => workspace(method, path),
    })
}

fn go(h: &mut App, href: &str) {
    h.state_mut().app().expect("app").navigate(href);
}

fn href(h: &mut App) -> String {
    let app = h.state_mut().app().expect("app");
    let at = app.nav().location();
    let part = if at.fragment.is_empty() { "" } else { "#" };
    format!("{}{part}{}", at.href(), at.fragment)
}

/// Types `text` into the search over the list.
fn search_for(h: &mut App, text: &str) {
    wait_for(h, "the search", |h| {
        h.query_by_role_and_label(Role::TextInput, "Suchen")
            .is_some()
    });
    h.get_by_role_and_label(Role::TextInput, "Suchen").focus();
    h.step();
    h.get_by_role_and_label(Role::TextInput, "Suchen")
        .type_text(text);
    h.run_steps(2);
}

/// Every control of the page is inside a window `width` wide.
fn nothing_sticks_out(h: &App, page: &str, width: f32) {
    for role in [
        Role::Button,
        Role::Link,
        Role::Switch,
        Role::CheckBox,
        Role::Slider,
        Role::TextInput,
        Role::MultilineTextInput,
        Role::ComboBox,
        Role::RadioButton,
    ] {
        for node in h.query_all_by_role(role) {
            let (rect, name) = (node.rect(), node.accesskit_node().label());
            assert!(
                rect.left() >= 0.0 && rect.right() <= width,
                "{page}: {role:?} {name:?} at {rect:?}"
            );
        }
    }
}

/// What the search and the switcher know by name has a row or a heading of
/// that name on its page: the address scrolls to it and gives it the focus,
/// also where it is folded away.
#[test]
fn the_address_of_every_setting_leads_to_it() {
    let _config = TempConfig::new("settings-addresses");
    let api = server();
    let mut h = launcher(&api, "/settings/appearance");
    wait_for_label(&mut h, "Farbschema");
    for setting in search::SETTINGS.iter().filter(|s| s.always()) {
        let to = setting.href();
        go(&mut h, &to);
        wait_for(&mut h, &to, |h| {
            section::shown(&h.ctx).is_some_and(|shown| std::ptr::eq(shown, setting))
        });
        // The page scrolls there over a few frames.
        h.run_steps(8);
        let name = (setting.name)();
        assert_eq!(focused_label(&h).as_deref(), Some(name), "{to}");
        let node = h
            .query_all_by_label(name)
            .find(|n| n.is_focused())
            .expect("the focus");
        let rect = node.rect();
        assert!(rect.top() >= 0.0 && rect.top() < 800.0, "{to}: at {rect:?}");
    }
}

/// The list has eight areas, in both languages' words for a setting the
/// search finds that one setting, and Enter opens it where it is.
#[test]
fn the_search_finds_a_single_setting() {
    let _config = TempConfig::new("settings-search");
    let api = server();
    let mut h = launcher(&api, "/settings");
    wait_for_path(&mut h, "/settings/appearance");
    wait_for_label(&mut h, "Farbschema");
    for area in AREAS {
        assert!(
            h.query_by_role_and_label(Role::Link, area).is_some(),
            "{area}"
        );
    }
    for area in [
        "Geräte",
        "Diagnose",
        "Themes",
        "Chat",
        "Erweitert",
        "Blockiert",
    ] {
        assert!(
            h.query_by_role_and_label(Role::Link, area).is_none(),
            "{area}"
        );
    }
    for (typed, label, to) in [
        ("Rauschen", "Rauschfilter", "/settings/media#noise-filter"),
        ("password", "Passwort", "/settings/security#password"),
        (
            "GIF",
            "GIFs automatisch abspielen",
            "/settings/appearance#gifs",
        ),
    ] {
        search_for(&mut h, typed);
        let hit = h.query_by_role_and_label(Role::Link, label);
        assert!(hit.is_some(), "{typed}: {label}");
        // The list makes room for what was found.
        assert!(
            h.query_by_role_and_label(Role::Link, "Tastenkürzel")
                .is_none()
        );
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
        assert_eq!(href(&mut h), to, "{typed}");
        wait_for(&mut h, to, |h| section::arrived(&h.ctx));
        // The page keeps the focus while it lays itself out.
        h.run_steps(8);
        // The search is empty again.
        assert!(
            h.query_by_role_and_label(Role::Link, "Tastenkürzel")
                .is_some()
        );
    }
    search_for(&mut h, "qwxyz");
    assert!(h.query_by_label("Nichts gefunden").is_some());
    // Esc empties the search before it closes the settings.
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Nichts gefunden").is_none());
    assert!(href(&mut h).starts_with("/settings/"));
}

/// In the smallest window the list is a page of its own, and every area is
/// opened from it and left with "Zurück", with nothing past the edge.
#[test]
fn every_area_can_be_used_in_a_small_window() {
    let _config = TempConfig::new("settings-narrow");
    let api = server();
    let mut h = launcher(&api, "/settings");
    wait_for_label(&mut h, "Farbschema");
    h.set_size(egui::vec2(480.0, 360.0));
    wait_until_idle(&mut h);
    click_role(&mut h, Role::Button, "Zurück");
    wait_for_path(&mut h, "/settings");
    wait_until_idle(&mut h);
    for area in AREAS {
        h.get_by_role_and_label(Role::Link, area).scroll_to_me();
        wait_until_idle(&mut h);
        click_role(&mut h, Role::Link, area);
        wait_until_idle(&mut h);
        assert!(
            h.query_by_role_and_label(Role::Heading, area).is_some(),
            "{area}"
        );
        nothing_sticks_out(&h, area, 480.0);
        click_role(&mut h, Role::Button, "Zurück");
        wait_for_path(&mut h, "/settings");
        wait_until_idle(&mut h);
    }
}

/// The pages under an area lead back to it, in a small window as beside the
/// list, where "Zurück" stands clear of the list's own button.
#[test]
fn a_page_under_an_area_leads_back_to_it() {
    let _config = TempConfig::new("settings-under");
    let api = server();
    let mut h = launcher(&api, "/settings/appearance");
    wait_for_label(&mut h, "Farbschema");
    for size in [
        egui::vec2(1280.0, 720.0),
        egui::vec2(960.0, 540.0),
        egui::vec2(480.0, 360.0),
    ] {
        h.set_size(size);
        for page in [Page::Devices, Page::Themes, Page::Sounds, Page::Diagnostics] {
            go(&mut h, &page.href());
            wait_until_idle(&mut h);
            let back = h.get_by_role_and_label(Role::Button, "Zurück").rect();
            assert!(
                egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(back),
                "{size:?}: {back:?}"
            );
            for other in h.query_all_by_role(Role::Button) {
                let name = other.accesskit_node().label();
                assert!(
                    name.as_deref() == Some("Zurück") || !other.rect().intersects(back.shrink(1.0)),
                    "{size:?}: {name:?}"
                );
            }
            nothing_sticks_out(&h, page.label(), size.x);
            click_last(&mut h, Role::Button, "Zurück");
            wait_for_path(&mut h, &page.area().href());
        }
    }
}

/// A folded part is a stop of the Tab key and opens with the keyboard.
#[test]
fn a_folded_part_opens_with_the_keyboard() {
    let _config = TempConfig::new("settings-fold");
    let api = server();
    let mut h = launcher(&api, "/settings/media#troubleshooting");
    wait_for(&mut h, "the fold", |h| section::arrived(&h.ctx));
    h.run_steps(8);
    let fold = focused_label(&h).expect("the focus");
    let open = |h: &App| {
        h.query_all_by_label(&fold)
            .find_map(|n| n.accesskit_node().data().is_expanded())
    };
    let before = open(&h).expect("a fold");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(open(&h), Some(!before));
}
