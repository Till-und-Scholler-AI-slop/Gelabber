//! Folders of servers on the rail (GEL-192), as the web's
//! ServerRail.folders.browser.test.tsx.

use super::*;
use crate::app::testkit::{
    LENA, choose, click_role, focused_label, wait_for_label, wait_until_idle,
};
use gelabber_call::{CallState, CallStatus};

const FOLDER: &str = "00000000-0000-4000-8000-0000000003f1";

/// A folder "Spiele" of the servers `numbers`.
fn spiele(numbers: &[usize]) -> serde_json::Value {
    let servers: Vec<String> = numbers.iter().copied().map(sixteen_id).collect();
    json!({"folder": {"id": FOLDER, "name": "Spiele", "color": null, "servers": servers}})
}

fn alone(number: usize) -> serde_json::Value {
    json!({"server": sixteen_id(number)})
}

/// The rail with `items`, up and still.
fn rail_with(items: &[serde_json::Value]) -> (Harness<'static>, Rail) {
    let (api, rail) = arranged_servers(0);
    *rail.lock().expect("rail") = json!(items);
    let mut h = launcher(&api, "/d");
    wait_for(&mut h, "the rail", |h| {
        tile_rect(h, "Server 03").is_some() || folder(h, "Spiele").is_some()
    });
    wait_until_idle(&mut h);
    (h, rail)
}

/// The folder's tile: its place, whether it is open and what is said of it.
fn folder(h: &Harness<'_>, name: &str) -> Option<(egui::Rect, bool, String)> {
    let node = h
        .query_all_by_role_and_label(Role::Button, name)
        .find(|n| n.rect().left() < 64.0)?;
    let said = node.accesskit_node();
    Some((
        node.rect(),
        said.data().is_expanded() == Some(true),
        said.description().unwrap_or_default(),
    ))
}

/// Drops `name`'s tile at the height `y`.
fn drop_at(h: &mut Harness<'_>, name: &str, y: f32) {
    let at = carry(h, name, y);
    hold(h, at, false);
    wait_until_idle(h);
}

fn open_menu(h: &mut Harness<'_>, role: Role, name: &str) {
    wait_until_idle(h);
    h.get_by_role_and_label(role, name).click_secondary();
    if role == Role::Link {
        choose(h, &["Mehr"]);
    }
    wait_for(h, "the menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Nach oben")
            .is_some()
    });
}

/// A tile let go on another makes a folder of the two, one let go on the
/// folder joins it, and one that leaves a folder of two dissolves it.
#[test]
fn tiles_go_into_a_folder_and_out_of_it() {
    let _config = TempConfig::new("rail-folder-drag");
    let (mut h, rail) = rail_with(&[alone(0), alone(1), alone(2), alone(3)]);
    let middle = |h: &Harness<'_>, name: &str| tile_rect(h, name).expect("tile").center().y;

    let at = middle(&h, "Server 02");
    let held = carry(&mut h, "Server 00", at);
    let ring = tile_rect(&h, "Server 02").expect("tile").left_center() - egui::vec2(3.5, 0.0);
    let image = h.render().expect("render");
    let text = crate::theme::Theme::dark().c.text;
    assert_eq!(
        image.get_pixel(ring.x as u32, ring.y as u32).0[..3],
        text.to_array()[..3],
        "the ring around the tile that takes it in"
    );
    hold(&mut h, held, false);
    wait_until_idle(&mut h);
    assert_eq!(kept(&rail), "1 (2 0) 3");

    let (tile, open, said) = folder(&h, "Server 02 und Server 00").expect("the folder");
    assert!(open, "a new folder is open");
    assert_eq!(said, "Ordner mit 2 Servern");
    drop_at(&mut h, "Server 01", tile.center().y);
    assert_eq!(kept(&rail), "(2 0 1) 3");
    let said = about(&h, "Server 01").expect("a tile of its own");
    assert!(
        said.contains("Im Ordner Server 02, Server 00 und Server 01"),
        "{said}"
    );

    // Into the gap over the last one's edge, past the folder's end.
    let below = tile_rect(&h, "Server 03").expect("tile").bottom();
    drop_at(&mut h, "Server 02", below);
    assert_eq!(kept(&rail), "(0 1) 3 2");
    drop_at(&mut h, "Server 01", below);
    assert_eq!(kept(&rail), "0 3 2 1");
}

/// Closed, a folder stands for its servers: it adds up their counts, marks
/// the own call in one, and is where the list leads for them. Open or
/// closed is kept on this device.
#[test]
fn a_closed_folder_sums_up_its_servers() {
    let _config = TempConfig::new("rail-folder-closed");
    let (mut h, _) = rail_with(&[spiele(&[0, 14]), alone(3)]);
    let (_, open, said) = folder(&h, "Spiele").expect("the folder");
    assert!(open);
    assert_eq!(said, "Ordner mit 2 Servern");
    h.get_by_role_and_label(Role::Button, "Spiele").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    wait_for(&mut h, "the closed folder", |h| {
        tile_rect(h, "Server 00").is_none() && tile_rect(h, "Server 14").is_none()
    });
    let (_, open, said) = folder(&h, "Spiele").expect("the folder");
    assert!(!open);
    assert_eq!(said, "2 ungelesene Benachrichtigungen Ordner mit 2 Servern");

    let call = h.state_mut().app().expect("the app").call().clone();
    call.set_state(CallState {
        status: CallStatus::Connected,
        server: Some(sixteen_id(14).parse().unwrap()),
        channel: Some(KINO.parse().unwrap()),
        ..CallState::default()
    });
    wait_for(&mut h, "the own call on the folder", |h| {
        folder(h, "Spiele").is_some_and(|(_, _, said)| said.contains("Du bist hier"))
    });

    let (mut again, _) = rail_with(&[spiele(&[0, 14]), alone(3)]);
    assert!(!folder(&again, "Spiele").expect("the folder").1);
    click_role(&mut again, Role::Button, "Spiele");
    wait_for(&mut again, "its servers", |h| {
        tile_rect(h, "Server 14").is_some()
    });
}

/// The bands count the mentions behind a closed folder and lead to it.
#[test]
fn a_band_leads_to_a_closed_folder() {
    let _config = TempConfig::new("rail-folder-band");
    super::super::closed::toggle(
        &egui::Context::default(),
        LENA.parse().unwrap(),
        FOLDER.parse().unwrap(),
        [FOLDER.parse().unwrap()].into_iter(),
    );
    let mut items: Vec<_> = (1..14).map(alone).collect();
    items.push(spiele(&[0, 14]));
    let (mut h, _) = rail_with(&items);
    let below = "2 Erwähnungen weiter unten";
    wait_for(&mut h, "the band", |h| pill(h, below).is_some());
    click_role(&mut h, Role::Button, below);
    wait_for(&mut h, "the folder in view", |h| pill(h, below).is_none());
    wait_until_idle(&mut h);
    assert_eq!(focused_label(&h).as_deref(), Some("Spiele"));
}

/// Strg/⌘+Umschalt+↑/↓ moves a folder past what stands beside it, and a
/// server within its folder.
#[test]
fn the_keys_move_folders_and_the_servers_in_them() {
    use crate::screens::shell::overlays::shortcut_sheet::{Row, press};
    let _config = TempConfig::new("rail-folder-keys");
    let (mut h, rail) = rail_with(&[spiele(&[0, 1]), alone(2), alone(3)]);
    let (up, down) = (0, 1);
    h.get_by_role_and_label(Role::Button, "Spiele").focus();
    h.run_steps(2);
    press(&mut h, Row::MoveServer, down);
    wait_until_idle(&mut h);
    assert_eq!(kept(&rail), "2 (0 1) 3");
    assert_eq!(focused_label(&h).as_deref(), Some("Spiele"));
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(focused_label(&h).as_deref(), Some("Server 00"));
    press(&mut h, Row::MoveServer, up);
    press(&mut h, Row::MoveServer, down);
    wait_until_idle(&mut h);
    assert_eq!(kept(&rail), "2 (1 0) 3");
    assert!(
        h.query_by_role_and_label(Role::Status, "Ordner Spiele: Position 2 von 2")
            .is_some()
    );
}

/// The server's menu makes a folder, named and with the servers ticked,
/// puts servers into it and takes them out.
#[test]
fn the_menu_puts_servers_into_folders() {
    let _config = TempConfig::new("rail-folder-menu");
    let (mut h, rail) = rail_with(&[alone(0), alone(1), alone(2), alone(3)]);
    open_menu(&mut h, Role::Link, "Server 01");
    choose(&mut h, &["Zu Ordner hinzufügen …", "Neuer Ordner"]);
    wait_for_label(&mut h, "Zusammen mit Server 01");
    let create = |h: &Harness<'_>| {
        h.get_by_role_and_label(Role::Button, "Ordner erstellen")
            .accesskit_node()
            .is_disabled()
    };
    assert!(create(&h), "a folder holds two servers at least");
    h.event(egui::Event::Text("Spiele".into()));
    click_role(&mut h, Role::CheckBox, "Server 03");
    wait_for(&mut h, "the button", |h| !create(h));
    click_role(&mut h, Role::Button, "Ordner erstellen");
    wait_until_idle(&mut h);
    assert_eq!(kept(&rail), "0 (1 3) 2");

    // Behind a closed folder the folder takes the focus.
    click_role(&mut h, Role::Button, "Spiele");
    open_menu(&mut h, Role::Link, "Server 00");
    h.get_by_role_and_label(Role::MenuItem, "Zu Ordner hinzufügen …")
        .focus();
    h.run_steps(2);
    // It unfolds in place.
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(2);
    h.key_press(egui::Key::ArrowDown);
    wait_for(&mut h, "its folders", |h| {
        focused_label(h).as_deref() == Some("Spiele")
    });
    h.key_press(egui::Key::Enter);
    wait_until_idle(&mut h);
    assert_eq!(kept(&rail), "(1 3 0) 2");
    assert_eq!(focused_label(&h).as_deref(), Some("Spiele"));

    click_role(&mut h, Role::Button, "Spiele");
    open_menu(&mut h, Role::Link, "Server 01");
    click_role(&mut h, Role::MenuItem, "Aus Ordner entfernen");
    wait_until_idle(&mut h);
    assert_eq!(kept(&rail), "(3 0) 1 2");
}

/// The folder's menu names and colours it and ungroups it.
#[test]
fn the_folder_s_menu_changes_and_dissolves_it() {
    let _config = TempConfig::new("rail-folder-own-menu");
    let (mut h, rail) = rail_with(&[alone(2), spiele(&[0, 1]), alone(3)]);
    let look = |rail: &Rail, part: &str| rail.lock().expect("rail")[1]["folder"][part].clone();
    open_menu(&mut h, Role::Button, "Spiele");
    click_role(&mut h, Role::MenuItem, "Farbe");
    click_role(&mut h, Role::MenuItemRadio, "Türkis");
    wait_until_idle(&mut h);
    assert_eq!(look(&rail, "color"), "teal");

    open_menu(&mut h, Role::Button, "Spiele");
    click_role(&mut h, Role::MenuItem, "Umbenennen");
    wait_for_label(&mut h, "Ordner umbenennen");
    wait_until_idle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(" ".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    wait_until_idle(&mut h);
    assert_eq!(look(&rail, "name"), json!(null));
    assert_eq!(look(&rail, "color"), "teal");

    open_menu(&mut h, Role::Button, "Server 00 und Server 01");
    click_role(&mut h, Role::MenuItem, "Ordner auflösen");
    wait_until_idle(&mut h);
    assert_eq!(kept(&rail), "2 0 1 3");
    assert_eq!(focused_label(&h).as_deref(), Some("Server 00"));
}
