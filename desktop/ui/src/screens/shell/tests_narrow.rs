//! A narrow window, as drawn at a large text size (GEL-259): the side
//! columns give way to the page, and the page's controls stay whole.

use egui::accesskit::Role;
use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::{By, NodeT, Queryable};
use gelabber_i18n::{chat, members, settings, shell, voice, voice_settings};

use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, click, launcher, wait_until_idle, workspace};
use crate::platform::paths::testing::TempConfig;
use crate::screens::layout;
use crate::setup::Launcher;

type H = egui_kittest::Harness<'static, Launcher>;

const WOHNZIMMER: &str = "00000000-0000-4000-8000-0000000000c2";

fn chat_route() -> String {
    format!("/s/{HOME}/c/{ALLGEMEIN}")
}

/// The app at `route` with the text size `scale` stored, in a window `w`
/// × `h` pixels.
fn app(route: &str, scale: &str, w: f32, h: f32) -> (FakeApi, H) {
    let path = crate::platform::paths::file("settings.json").expect("config");
    std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    std::fs::write(path, format!(r#"{{"uiScale": "{scale}"}}"#)).expect("settings");
    let api = FakeApi::start(true, |m, p, _| workspace(m, p));
    let mut harness = launcher(&api, route);
    wait_until_idle(&mut harness);
    resize(&mut harness, w, h);
    (api, harness)
}

/// A window `w` × `h` pixels: the harness counts points at the text size
/// drawn, which the width decides, so twice.
fn resize(harness: &mut H, w: f32, h: f32) {
    for _ in 0..2 {
        let zoom = harness.ctx.zoom_factor();
        harness.set_size(vec2(w, h) / zoom);
        harness.run_steps(4);
    }
    wait_until_idle(harness);
}

/// The window's width in points.
fn width(harness: &H) -> f32 {
    harness.ctx.content_rect().width()
}

/// A node's bounds, in points.
fn bounds(harness: &H, node: &egui_kittest::Node<'_>) -> Rect {
    let b = node.accesskit_node().bounding_box().expect("bounds");
    let ppp = harness.ctx.pixels_per_point();
    Rect::from_min_max(
        pos2(b.x0 as f32, b.y0 as f32) / ppp,
        pos2(b.x1 as f32, b.y1 as f32) / ppp,
    )
}

fn rect(harness: &H, label: &str) -> Rect {
    bounds(harness, &harness.get_by_label(label))
}

fn shown(harness: &H, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}

/// The controls right of the rail, in points.
fn controls(harness: &H) -> Vec<(String, Rect)> {
    let roles = [
        Role::Button,
        Role::Link,
        Role::RadioButton,
        Role::CheckBox,
        Role::Switch,
        Role::ComboBox,
        Role::TextInput,
    ];
    roles
        .iter()
        .flat_map(|role| harness.query_all(By::new().role(*role)))
        .map(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            (label, bounds(harness, &node))
        })
        .filter(|(_, r)| r.left() >= layout::RAIL_WIDTH - 0.5)
        .collect()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// At 200 % a window 1280 pixels wide is drawn 640 points wide: the
/// channel list folds to the rail (up to 800) and the member list leaves
/// the page its room (up to 1130). Their buttons open them for now, one at
/// a time, the member list in the page's place with the way back; a wider
/// window brings back what the user chose.
#[test]
fn a_narrow_window_gives_the_page_the_side_columns_room() {
    let _config = TempConfig::new("narrow-columns");
    let (_api, mut h) = app(&chat_route(), "200", 1280.0, 800.0);
    assert!(close(width(&h), 640.0));
    let owner = members::row_owner_profile_label("Lena");
    // The page from the rail to the window's end.
    assert!(close(
        rect(&h, shell::channel_list_toggle()).left(),
        layout::RAIL_WIDTH + 12.0
    ));
    assert!(close(
        rect(&h, chat::header_members_show()).right(),
        640.0 - 12.0
    ));
    assert!(!shown(&h, "musik"));
    assert!(!shown(&h, &owner));

    h.get_by_label(chat::header_members_show()).click();
    wait_until_idle(&mut h);
    assert!(shown(&h, &owner));
    assert!(!shown(&h, chat::header_members_hide()));
    let back = rect(&h, "Zurück");
    let texts = crate::app::testkit::painted_texts(&h);
    let mut titles = texts.iter().filter(|(t, _)| t == members::panel_title());
    let title = titles.next().expect("the list's title").1;
    assert!(back.right() < title.left(), "{back:?} {title:?}");
    click(&mut h, "Zurück");
    h.run_steps(4);
    wait_until_idle(&mut h);
    assert!(!shown(&h, &owner));

    h.get_by_label(shell::channel_list_toggle()).click();
    wait_until_idle(&mut h);
    assert!(shown(&h, "musik"));
    assert!(!shown(&h, &owner));

    // Nothing of that was stored: a wide window shows both columns.
    assert!(!layout::sidebars(&h.ctx).collapsed);
    assert!(layout::members_chosen(&h.ctx));
    resize(&mut h, 2560.0, 1600.0);
    assert!(close(width(&h), 1280.0));
    assert!(shown(&h, "musik"));
    assert!(shown(&h, &owner));
    assert!(close(
        rect(&h, chat::header_members_hide()).right(),
        1280.0 - layout::MEMBERS_WIDTH - 12.0
    ));
}

/// The smallest window at 200 % is drawn 320 points wide: the chat
/// header's buttons stay in the window and apart, the channel's name gives
/// way to them, and the start's buttons wrap.
#[test]
fn the_smallest_window_keeps_the_chat_controls_whole() {
    let _config = TempConfig::new("narrow-chat");
    let (_api, h) = app(&chat_route(), "200", 480.0, 1200.0);
    assert!(close(width(&h), 320.0));
    let all = controls(&h);
    let header: Vec<_> = all
        .iter()
        .filter(|(_, r)| r.top() < layout::HEADER_HEIGHT)
        .collect();
    let named = |name: &str| header.iter().any(|(label, _)| label == name);
    for name in [
        shell::channel_list_toggle(),
        "allgemein",
        "Nachschlagen",
        chat::header_members_show(),
    ] {
        assert!(named(name), "{name}: {header:?}");
    }
    for (i, (a, ra)) in header.iter().enumerate() {
        for (b, rb) in &header[i + 1..] {
            let overlap = ra.intersect(*rb);
            assert!(
                overlap.width() <= 0.0 || overlap.height() <= 0.0,
                "{a} {ra:?} overlaps {b} {rb:?}"
            );
        }
    }
    for (label, r) in &all {
        assert!(r.right() <= 320.0 + 0.5, "{label} {r:?} is cut off");
    }
    assert!(shown(&h, "Leute einladen"));
}

/// Settings at 320 points: every control stays in the
/// window.
#[test]
fn the_smallest_window_keeps_the_settings_controls_whole() {
    let _config = TempConfig::new("narrow-settings");
    let (_api, h) = app("/settings/appearance", "200", 480.0, 2400.0);
    assert!(close(width(&h), 320.0));
    let all = controls(&h);
    assert!(all.iter().any(|(label, _)| label == "System"));
    for (label, r) in &all {
        assert!(r.right() <= 320.0 + 0.5, "{label} {r:?} is cut off");
    }
    // The three steps of the density do not fit side by side: a list, under
    // its name, and the next row starts under it (GEL-236).
    let control = |name: &str| {
        let found = all.iter().find(|(label, _)| label.starts_with(name));
        found.unwrap_or_else(|| panic!("{name} in {all:?}")).1
    };
    let list = control(settings::appearance_density());
    let next = control(settings::appearance_participant_names());
    assert!(list.width() > 180.0, "{list:?}");
    assert!(list.bottom() < next.top(), "{list:?} {next:?}");
}

/// A voice channel at 320 points: "Beitreten" and the buttons beside it fit
/// in the window, apart from each other.
#[test]
fn the_smallest_window_keeps_the_voice_buttons_whole() {
    let _config = TempConfig::new("narrow-voice");
    let route = format!("/s/{HOME}/c/{WOHNZIMMER}");
    let (_api, h) = app(&route, "200", 480.0, 1200.0);
    assert!(close(width(&h), 320.0));
    let mut left = 0.0;
    for label in [
        voice::room_join(),
        voice::controls_mute(),
        voice_settings::quick_call_settings(),
    ] {
        let r = rect(&h, label);
        assert!(r.left() >= left, "{label} {r:?} overlaps the one before");
        assert!(r.right() <= 320.0, "{label} {r:?} is cut off");
        left = r.right();
    }
}

/// Server settings at 640 × 400 points: the list of pages is higher than the
/// window and scrolls to the link the keyboard reaches.
#[test]
fn the_page_list_brings_a_link_into_view() {
    let _config = TempConfig::new("narrow-page-list");
    let (_api, mut h) = app(&format!("/s/{HOME}/settings"), "200", 1280.0, 800.0);
    let height = h.ctx.content_rect().height();
    let last = gelabber_i18n::server_settings::page_handover();
    let link = |h: &H| bounds(h, &h.get_by_role_and_label(Role::Link, last));
    assert!(link(&h).bottom() > height, "the list fits: {:?}", link(&h));
    h.get_by_role_and_label(Role::Link, last).focus();
    h.run_steps(4);
    wait_until_idle(&mut h);
    let r = link(&h);
    assert!(
        r.top() > 0.0 && r.bottom() <= height,
        "{r:?} is out of view"
    );
}
