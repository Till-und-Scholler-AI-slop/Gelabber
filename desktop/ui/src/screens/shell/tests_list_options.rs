//! What each member arranges in the channel list for themselves (GEL-182):
//! muted channels hidden and channels pinned. The avatars are in
//! voice_crowd.rs.

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use super::overlays::shortcut_sheet::{Row, press};
use super::tests_list_order::{
    DOWN, Harness, START, UP, carry, focus, hold, id_of_name, listed_server, open, open_menu, pick,
    row, says, shown,
};
use crate::app::testkit::{
    FakeApi, HOME, Reply, click_role, focused_label, member_workspace, wait_for, wait_for_path,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

/// Muted are "regeln", which has a mention, "musik", the open "allgemein",
/// and the categories "Lounge" and "Leitung", whose "planung" has a level of
/// its own.
fn with_mutes(method: &str, path: &str) -> Option<Reply> {
    let muted = |scope: &str, name: &str| {
        json!({"scope": scope, "id": id_of_name(name), "level": null, "muted": true,
               "muted_until": null, "voice": false, "live": null, "suppress_everyone": false})
    };
    match (method, path) {
        ("GET", "/notification-settings") => {
            let mut planung = muted("channel", "planung");
            planung["muted"] = json!(false);
            planung["level"] = json!("all");
            Some(Reply::json(json!([
                muted("channel", "regeln"),
                muted("channel", "allgemein"),
                muted("channel", "musik"),
                planung,
            ])))
        }
        ("GET", "/category-notification-settings") => Some(Reply::json(json!([
            muted("category", "Lounge"),
            muted("category", "Leitung"),
        ]))),
        ("GET", "/messages/unread") => Some(Reply::json(json!([{
            "channel_id": id_of_name("regeln"), "server_id": HOME,
            "read_message_id": null, "read_at": null, "read_order": null,
            "membership_at": "2026-01-01T00:00:00Z", "latest_order": 1,
            "unread_count": 1, "mention_count": 1, "level": "all", "muted": true,
            "muted_until": null, "suppress_everyone": false, "content_hidden": false
        }]))),
        _ => workspace(method, path),
    }
}

/// Picks the server menu's `entry`; whether it was ticked before.
fn choose(h: &mut Harness<'_>, entry: &str) -> bool {
    click_role(h, Role::DisclosureTriangle, "Wohnzimmer");
    crate::app::testkit::choose(h, &["Ansicht"]);
    wait_for(h, "the view's entries", |h| {
        h.query_by_role_and_label(Role::MenuItemCheckBox, entry)
            .is_some()
    });
    let node = h.get_by_role_and_label(Role::MenuItemCheckBox, entry);
    let ticked = node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    click_role(h, Role::MenuItemCheckBox, entry);
    ticked
}

fn moved_for_everyone(api: &FakeApi) -> bool {
    api.asked_starting("PUT ")
}

#[test]
fn muted_channels_hide_but_for_a_mention_and_the_open_one() {
    let _config = TempConfig::new("list-hide-muted");
    let (api, _) = listed_server(with_mutes);
    let mut h = open(&api);
    let entry = "Stumme Kanäle ausblenden";
    assert!(!choose(&mut h, entry));
    let left = "regeln [Texte] allgemein [Lounge] [Leitung] planung";
    wait_for(&mut h, "the muted channels to hide", |h| shown(h) == left);
    // The keys go on to the next channel in sight.
    press(&mut h, Row::Channel, DOWN);
    let planung = format!("/s/{HOME}/c/{}", id_of_name("planung"));
    wait_for_path(&mut h, &planung);
    // Which leaves "allgemein", muted too.
    let left = "regeln [Texte] [Lounge] [Leitung] planung";
    wait_for(&mut h, "the left channel to hide", |h| shown(h) == left);
    assert!(choose(&mut h, entry));
    wait_for(&mut h, "every channel", |h| shown(h) == START);
}

/// By a member, who orders nothing for everyone.
#[test]
fn channels_are_pinned_moved_and_unpinned_from_their_menu() {
    let _config = TempConfig::new("list-pin");
    let (api, _) = listed_server(member_workspace);
    let mut h = open(&api);
    open_menu(&mut h, "planung");
    pick(&mut h, "Anpinnen");
    let pinned = "planung regeln [Texte] allgemein musik [Lounge] kino [Leitung]";
    wait_for(&mut h, "the pinned channel", |h| shown(h) == pinned);
    assert!(says(&h, "Position 1 von 1 in Angeheftet"));
    wait_until_idle(&mut h);
    assert_eq!(focused_label(&h).as_deref(), Some("planung"));
    open_menu(&mut h, "musik");
    pick(&mut h, "Anpinnen");
    let pinned = "planung musik regeln [Texte] allgemein [Lounge] kino [Leitung]";
    wait_for(&mut h, "both pinned channels", |h| shown(h) == pinned);
    open_menu(&mut h, "musik");
    pick(&mut h, "Verschieben");
    let down = h.get_by_role_and_label(Role::MenuItem, "Nach unten");
    assert!(down.accesskit_node().is_disabled());
    pick(&mut h, "Nach oben");
    let moved = "musik planung regeln [Texte] allgemein [Lounge] kino [Leitung]";
    wait_for(&mut h, "the new order", |h| shown(h) == moved);
    assert!(says(&h, "Position 1 von 2 in Angeheftet"));
    // Folding their category does not take them away.
    focus(&mut h, "Leitung");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(shown(&h), moved);
    h.key_press(Key::Enter);
    h.run_steps(3);
    open_menu(&mut h, "planung");
    pick(&mut h, "Abpinnen");
    let after = "musik regeln [Texte] allgemein [Lounge] kino [Leitung] planung";
    wait_for(&mut h, "the unpinned channel", |h| shown(h) == after);
    assert!(!moved_for_everyone(&api));
}

/// Who orders the list for everyone moves pinned channels for themselves,
/// and the others past the pinned ones they stand beside.
#[test]
fn the_keys_move_pinned_channels_among_themselves() {
    let _config = TempConfig::new("list-pin-keys");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    for name in ["allgemein", "kino"] {
        open_menu(&mut h, name);
        pick(&mut h, "Anpinnen");
        h.run_steps(3);
    }
    let pinned = "allgemein kino regeln [Texte] musik [Lounge] [Leitung] planung";
    wait_for(&mut h, "both pinned channels", |h| shown(h) == pinned);
    focus(&mut h, "kino");
    let moved = "kino allgemein regeln [Texte] musik [Lounge] [Leitung] planung";
    // At their end the key does nothing.
    for _ in 0..2 {
        press(&mut h, Row::MoveChannel, UP);
        h.run_steps(3);
        assert_eq!(shown(&h), moved);
        assert_eq!(focused_label(&h).as_deref(), Some("kino"));
    }
    assert!(!moved_for_everyone(&api));
    focus(&mut h, "musik");
    press(&mut h, Row::MoveChannel, UP);
    let after = "kino allgemein regeln musik [Texte] [Lounge] [Leitung] planung";
    wait_for(&mut h, "the order for everyone", |h| shown(h) == after);
    assert!(says(&h, "Position 2 von 2 ohne Kategorie"));
    wait_until_idle(&mut h);
    assert!(moved_for_everyone(&api));
}

#[test]
fn a_pinned_channel_is_dragged_inside_its_part_only() {
    let _config = TempConfig::new("list-pin-drag");
    let (api, _) = listed_server(workspace);
    let mut h = open(&api);
    for name in ["allgemein", "musik"] {
        open_menu(&mut h, name);
        pick(&mut h, "Anpinnen");
        h.run_steps(3);
    }
    let pinned = "allgemein musik regeln [Texte] [Lounge] kino [Leitung] planung";
    wait_for(&mut h, "both pinned channels", |h| shown(h) == pinned);
    let moved = "musik allgemein regeln [Texte] [Lounge] kino [Leitung] planung";
    // Down past "musik", then onto what is no place for it.
    for (name, onto, after) in [
        ("allgemein", "musik", moved),
        ("allgemein", "planung", moved),
        ("planung", "musik", moved),
    ] {
        let bottom = row(&h, onto).expect("a row").bottom();
        let at = carry(&mut h, name, bottom - 4.0);
        hold(&mut h, at, false);
        wait_until_idle(&mut h);
        assert_eq!(shown(&h), after, "{name} onto {onto}");
    }
    wait_until_idle(&mut h);
    assert_eq!(shown(&h), moved);
    assert!(!moved_for_everyone(&api));
}
