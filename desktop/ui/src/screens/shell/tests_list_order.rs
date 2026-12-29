//! Moving channels and categories in the channel list (GEL-174): by
//! dragging, with the keys and from the row's menu.

use std::sync::Arc;

use egui::accesskit::Role;
use egui::{Key, Modifiers, Pos2, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::overlays::shortcut_sheet::{Row, press};
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click_role, focused_label, launcher, member_workspace,
    wait_for, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

pub(super) type Harness<'a> = egui_kittest::Harness<'a, crate::Launcher>;
pub(super) type Answer = fn(&str, &str) -> Option<Reply>;
/// The server as the stand-in keeps it.
pub(super) type Kept = Arc<Mutex<Value>>;

/// Every name of the list; the categories are the ones with a capital.
const NAMES: [&str; 8] = [
    "regeln",
    "Texte",
    "allgemein",
    "musik",
    "Lounge",
    "kino",
    "Leitung",
    "planung",
];
pub(super) const START: &str = "regeln [Texte] allgemein musik [Lounge] kino [Leitung] planung";
pub(super) const UP: usize = 0;
pub(super) const DOWN: usize = 1;

pub(super) fn id_of_name(name: &str) -> String {
    if name == "allgemein" {
        return ALLGEMEIN.to_owned();
    }
    let at = NAMES.iter().position(|n| *n == name).expect("a name");
    format!("00000000-0000-4000-8000-0000000004{at:02}")
}

/// Puts the entry `id` after the entry `after` of the same list, or first.
fn put_after(entries: &mut Value, id: &str, after: &Value) {
    let entries = entries.as_array_mut().expect("a list");
    let own = entries.iter().position(|e| e["id"] == id).expect("a row");
    let entry = entries.remove(own);
    let at = entries.iter().position(|e| e["id"] == *after);
    entries.insert(at.map_or(0, |at| at + 1), entry);
}

/// [`START`] on a server that answers as `inner` does and keeps its order;
/// only "Leitung" is limited.
pub(super) fn listed_server(inner: Answer) -> (FakeApi, Kept) {
    let created_at = "2026-01-01T00:00:00Z";
    let mut kept = inner("GET", &format!("/servers/{HOME}"))
        .expect("the server")
        .body;
    kept["rail_folder"] = Value::Null;
    kept["categories"] = ["Texte", "Lounge", "Leitung"]
        .map(|name| {
            json!({"id": id_of_name(name), "server_id": HOME, "name": name,
                   "created_at": created_at, "limited": name == "Leitung"})
        })
        .to_vec()
        .into();
    kept["channels"] = [
        ("regeln", None, "text"),
        ("allgemein", Some("Texte"), "text"),
        ("musik", Some("Texte"), "text"),
        ("kino", Some("Lounge"), "voice"),
        ("planung", Some("Leitung"), "text"),
    ]
    .map(|(name, category, kind)| {
        json!({"id": id_of_name(name), "server_id": HOME,
               "category_id": category.map(id_of_name), "name": name, "kind": kind,
               "created_at": created_at, "limited": false, "role_ids": []})
    })
    .to_vec()
    .into();
    let kept: Kept = Arc::new(Mutex::new(kept));
    let server = kept.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        let mut server = server.lock();
        if method == "PUT" {
            let sent: Value = serde_json::from_str(body).unwrap_or_default();
            let (list, id) = path.strip_suffix("/position")?.rsplit_once('/')?;
            let list = list.trim_start_matches('/');
            put_after(&mut server[list], id, &sent["after"]);
            if list == "channels" {
                let channels = server[list].as_array_mut()?;
                let own = channels.iter_mut().find(|c| c["id"] == id)?;
                own["category_id"] = sent["category_id"].clone();
            }
            return Some(Reply::status(204, Value::Null));
        }
        match path {
            p if p == format!("/servers/{HOME}") => Some(Reply::json(server.clone())),
            _ => inner(method, path),
        }
    });
    (api, kept)
}

/// The row that shows `name`, whatever is unread there.
pub(super) fn row(h: &Harness<'_>, name: &str) -> Option<Rect> {
    let role = if name.starts_with(char::is_uppercase) {
        Role::Button
    } else {
        Role::Link
    };
    let named = |label: String| label.split(',').next() == Some(name);
    let mut rows = h.query_all_by(|n| n.role() == role && n.label().is_some_and(named));
    // The page's own links to the channel stand right of the list.
    let row = rows.find(|n| n.rect().left() < 320.0)?;
    Some(row.rect())
}

/// The list from top to bottom, categories as "[X]".
pub(super) fn shown(h: &Harness<'_>) -> String {
    let mut rows: Vec<(f32, String)> = NAMES
        .iter()
        .filter_map(|name| {
            let top = row(h, name)?.top();
            let category = name.starts_with(char::is_uppercase);
            Some((
                top,
                if category {
                    format!("[{name}]")
                } else {
                    (*name).to_owned()
                },
            ))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let names: Vec<String> = rows.into_iter().map(|(_, name)| name).collect();
    names.join(" ")
}

pub(super) fn open(api: &FakeApi) -> Harness<'static> {
    let mut h = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut h, "the list", |h| shown(h) == START);
    wait_until_idle(&mut h);
    h
}

pub(super) fn hold(h: &mut Harness<'_>, pos: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

/// Presses on `name`'s row and carries it to the height `y`.
pub(super) fn carry(h: &mut Harness<'_>, name: &str, y: f32) -> Pos2 {
    let from = row(h, name).expect("a row").center();
    h.hover_at(from);
    h.step();
    hold(h, from, true);
    let to = egui::pos2(from.x, y);
    for at in [from.lerp(to, 0.5), to, to] {
        h.hover_at(at);
        h.step();
    }
    to
}

/// Goes to `name`'s row with the arrow keys, from the row with the focus or
/// from the list's one Tab stop, the open channel.
pub(super) fn focus(h: &mut Harness<'_>, name: &str) {
    let focused = |h: &Harness<'_>| {
        let label = focused_label(h)?;
        NAMES.into_iter().find(|name| *name == label)
    };
    if focused(h).is_none() {
        h.get_by_role_and_label(Role::Link, "allgemein").focus();
        h.run_steps(2);
    }
    let top = |h: &Harness<'_>, name: &str| row(h, name).expect("a row").top();
    while let Some(at) = focused(h).filter(|at| *at != name) {
        let above = top(h, name) < top(h, at);
        h.key_press(if above { Key::ArrowUp } else { Key::ArrowDown });
        h.run_steps(2);
        assert_ne!(focused(h), Some(at), "the focus goes on");
    }
    assert_eq!(focused(h), Some(name));
}

pub(super) fn says(h: &Harness<'_>, text: &str) -> bool {
    h.query_by_role_and_label(Role::Status, text).is_some()
}

/// The menu of `name`'s row, opened with the keyboard.
pub(super) fn open_menu(h: &mut Harness<'_>, name: &str) {
    focus(h, name);
    h.key_press_modifiers(Modifiers::SHIFT, Key::F10);
    h.run_steps(3);
}

/// Picks `entry` in the open menu with the keyboard.
pub(super) fn pick(h: &mut Harness<'_>, entry: &str) {
    let mut met = Vec::new();
    while focused_label(h).as_deref() != Some(entry) {
        met.push(focused_label(h));
        assert!(met.len() < 20, "{entry} in the menu: {met:?}");
        h.key_press(Key::ArrowDown);
        h.run_steps(2);
    }
    h.key_press(Key::Enter);
    h.run_steps(3);
}

/// The other rows make room where the channel goes; it is written, stays once
/// the server is read again, and opens nothing.
#[test]
fn a_dragged_channel_goes_into_another_category() {
    let _config = TempConfig::new("list-drag");
    let (api, kept) = listed_server(workspace);
    let mut h = open(&api);
    let top = |h: &Harness<'_>, name: &str| row(h, name).expect("a row").top();
    let (from, gap) = (top(&h, "Lounge"), top(&h, "kino"));
    let at = carry(&mut h, "musik", gap + 4.0);
    // The rows between close up behind it: a room opens over "kino".
    let moving = top(&h, "Lounge");
    assert!(moving < from, "on its way: {moving} {from}");
    h.run_steps(15);
    let height = row(&h, "kino").expect("a row").height();
    let moved = from - top(&h, "Lounge");
    assert!(moved >= height && from - moving < moved, "{moving} {moved}");
    assert_eq!(top(&h, "kino"), gap, "the row after the room stays");
    // In the middle of the room.
    let at = egui::pos2(at.x, gap - height / 2.0);
    h.hover_at(at);
    h.step();
    hold(&mut h, at, false);
    let after = "regeln [Texte] allgemein [Lounge] musik kino [Leitung] planung";
    wait_for(&mut h, "the new order", |h| shown(h) == after);
    assert!(says(&h, "Position 1 von 2 in Lounge"));
    wait_until_idle(&mut h);
    assert_eq!(shown(&h), after);
    let server = kept.lock().clone();
    let mut channels = server["channels"].as_array().expect("a list").iter();
    let musik = channels.find(|c| c["name"] == "musik").expect("musik");
    assert_eq!(musik["category_id"], id_of_name("Lounge"));
    let path = h.state_mut().app().expect("app").nav().route().path();
    assert_eq!(path, format!("/s/{HOME}/c/{ALLGEMEIN}"));
}

#[test]
fn a_channel_dragged_to_the_top_leaves_its_category() {
    let _config = TempConfig::new("list-drag-out");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    let top = row(&h, "regeln").expect("a row").top();
    let at = carry(&mut h, "musik", top + 4.0);
    hold(&mut h, at, false);
    let after = "musik regeln [Texte] allgemein [Lounge] kino [Leitung] planung";
    wait_for(&mut h, "the new order", |h| shown(h) == after);
    assert!(says(&h, "Position 1 von 2 ohne Kategorie"));
}

#[test]
fn a_dragged_category_takes_its_channels_along() {
    let _config = TempConfig::new("list-drag-category");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    let gap = row(&h, "Texte").expect("a row").top();
    let at = carry(&mut h, "Leitung", gap + 4.0);
    hold(&mut h, at, false);
    let after = "regeln [Leitung] planung [Texte] allgemein musik [Lounge] kino";
    wait_for(&mut h, "the new order", |h| shown(h) == after);
    assert!(says(&h, "Position 1 von 3"));
    wait_until_idle(&mut h);
    assert_eq!(shown(&h), after);
}

/// Esc puts a carried row back, and so does its own place.
#[test]
fn a_row_stays_after_esc_or_beside_its_place() {
    let _config = TempConfig::new("list-drag-esc");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    let last = row(&h, "planung").expect("a row").bottom();
    let at = carry(&mut h, "allgemein", last - 4.0);
    h.key_press(Key::Escape);
    h.step();
    hold(&mut h, at, false);
    let next = row(&h, "musik").expect("a row").top();
    let at = carry(&mut h, "allgemein", next + 4.0);
    hold(&mut h, at, false);
    wait_until_idle(&mut h);
    assert_eq!(shown(&h), START);
    assert!(!api.asked_starting("PUT "));
}

/// A folded category opens while a channel is held over it. It folds again
/// when the channel goes elsewhere, and stays open with the channel in it.
#[test]
fn a_folded_category_opens_under_a_held_channel() {
    let _config = TempConfig::new("list-drag-folded");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    let folded = "regeln [Texte] allgemein musik [Lounge] [Leitung] planung";
    click_role(&mut h, Role::Button, "Lounge");
    wait_for(&mut h, "the folded category", |h| shown(h) == folded);
    let heading = row(&h, "Lounge").expect("a row").center().y;
    let at = carry(&mut h, "allgemein", heading);
    wait_for(&mut h, "the open category", |h| row(h, "kino").is_some());
    h.key_press(Key::Escape);
    h.step();
    hold(&mut h, at, false);
    wait_for(&mut h, "it to fold again", |h| shown(h) == folded);
    let heading = row(&h, "Lounge").expect("a row").center().y;
    carry(&mut h, "allgemein", heading);
    wait_for(&mut h, "the open category", |h| row(h, "kino").is_some());
    wait_until_idle(&mut h);
    let kino = row(&h, "kino").expect("a row");
    let below = egui::pos2(kino.center().x, kino.bottom() - 4.0);
    h.hover_at(below);
    h.step();
    hold(&mut h, below, false);
    let after = "regeln [Texte] musik [Lounge] kino allgemein [Leitung] planung";
    wait_for(&mut h, "the new order", |h| shown(h) == after);
}

/// Strg/⌘+Umschalt+↑/↓ moves the focused channel, also on into the next
/// category; it keeps the focus. Into a limited category, the app says that
/// the same people see it.
#[test]
fn the_keys_move_the_focused_channel() {
    let _config = TempConfig::new("list-keys");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    focus(&mut h, "musik");
    for (key, after, said) in [
        (
            DOWN,
            "regeln [Texte] allgemein [Lounge] musik kino [Leitung] planung",
            "Position 1 von 2 in Lounge",
        ),
        (
            DOWN,
            "regeln [Texte] allgemein [Lounge] kino musik [Leitung] planung",
            "Position 2 von 2 in Lounge",
        ),
        (
            DOWN,
            "regeln [Texte] allgemein [Lounge] kino [Leitung] musik planung",
            "Position 1 von 2 in Leitung. Wer den Kanal sieht, ändert sich nicht.",
        ),
        (
            UP,
            "regeln [Texte] allgemein [Lounge] kino musik [Leitung] planung",
            "Position 2 von 2 in Lounge",
        ),
    ] {
        press(&mut h, Row::MoveChannel, key);
        wait_until_idle(&mut h);
        assert_eq!(shown(&h), after);
        assert!(says(&h, said), "{said}");
        assert_eq!(focused_label(&h).as_deref(), Some("musik"));
    }
    wait_until_idle(&mut h);
    let after = "regeln [Texte] allgemein [Lounge] kino musik [Leitung] planung";
    assert_eq!(shown(&h), after);
}

#[test]
fn the_keys_move_the_focused_category() {
    let _config = TempConfig::new("list-keys-category");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    focus(&mut h, "Texte");
    // At the upper end nothing happens.
    for (key, after) in [
        (UP, START),
        (
            DOWN,
            "regeln [Lounge] kino [Texte] allgemein musik [Leitung] planung",
        ),
    ] {
        press(&mut h, Row::MoveChannel, key);
        wait_until_idle(&mut h);
        assert_eq!(shown(&h), after);
        assert_eq!(focused_label(&h).as_deref(), Some("Texte"));
    }
    assert!(says(&h, "Position 2 von 3"));
}

/// The menus move their row too, which gets the focus back; greyed out where
/// it cannot go on.
#[test]
fn the_menus_move_their_row() {
    let _config = TempConfig::new("list-menu");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    open_menu(&mut h, "planung");
    pick(&mut h, "Kanal verwalten");
    let down = h.get_by_role_and_label(Role::MenuItem, "Nach unten");
    assert!(down.accesskit_node().is_disabled());
    pick(&mut h, "Nach oben");
    let after = "regeln [Texte] allgemein musik [Lounge] kino planung [Leitung]";
    wait_for(&mut h, "the channel's move", |h| shown(h) == after);
    wait_until_idle(&mut h);
    assert_eq!(focused_label(&h).as_deref(), Some("planung"));
    // The Enter in the menu does not open the channel, too.
    let path = h.state_mut().app().expect("app").nav().route().path();
    assert_eq!(path, format!("/s/{HOME}/c/{ALLGEMEIN}"));
    open_menu(&mut h, "Lounge");
    pick(&mut h, "Kategorie verwalten");
    pick(&mut h, "Nach oben");
    let after = "regeln [Lounge] kino planung [Texte] allgemein musik [Leitung]";
    wait_for(&mut h, "the category's move", |h| shown(h) == after);
    assert_eq!(focused_label(&h).as_deref(), Some("Lounge"));
}

/// Neither by mouse nor by key nor in the menu.
fn offers_no_moves(api: &FakeApi, menu_item: &str) {
    let mut h = open(api);
    let last = row(&h, "planung").expect("a row").bottom();
    let at = carry(&mut h, "allgemein", last - 4.0);
    hold(&mut h, at, false);
    focus(&mut h, "allgemein");
    press(&mut h, Row::MoveChannel, DOWN);
    open_menu(&mut h, "allgemein");
    assert!(
        h.query_by_role_and_label(Role::MenuItem, menu_item)
            .is_some()
    );
    for entry in ["Nach oben", "Nach unten"] {
        assert!(h.query_by_role_and_label(Role::MenuItem, entry).is_none());
    }
    wait_until_idle(&mut h);
    assert_eq!(shown(&h), START);
    assert!(!api.asked_starting("PUT "));
}

#[test]
fn a_member_without_the_right_moves_nothing() {
    let _config = TempConfig::new("list-member");
    let (api, _) = listed_server(member_workspace);
    offers_no_moves(&api, "Benachrichtigungen");
}
