//! "Reaktionen ansehen" and several reactions from one open picker
//! (GEL-100) in the running app against the stand-in API.

use std::sync::Arc;

use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::tests_menu::open_group;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_role, focused_label, launcher, lena,
    painted_texts, wait_for, wait_for_label, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const MIA: &str = "00000000-0000-4000-8000-000000000038";
/// Reacted, and is no member any more.
const GONE: &str = "00000000-0000-4000-8000-000000000039";
/// A bot of the server.
const RELAY: &str = "00000000-0000-4000-8000-00000000003a";
const MESSAGE: &str = "00000000-0000-4000-8000-000000000101";
const DM: &str = "00000000-0000-4000-8000-0000000000e5";

/// The one message, with `reactions`, which the app's requests change.
fn message(channel: &str, reactions: &Value, revision: i64) -> Value {
    json!({
        "id": MESSAGE, "channel_id": channel,
        "author": {"id": MIA, "name": "Mia", "avatar_url": null},
        "content": "Hallo", "created_at": "2026-11-05T16:01:00Z", "edited_at": null,
        "revision": revision, "created_order": 1, "reactions": reactions,
    })
}

fn decoded(emoji: &str) -> &'static str {
    ["👍", "🎉", "😀", "😃", "😄"]
        .into_iter()
        .find(|known| {
            let bytes = known.bytes().map(|b| format!("%{b:02X}"));
            bytes.collect::<String>() == emoji
        })
        .expect("an emoji of these tests")
}

/// Lena at the message in #allgemein, or in her DM with a deleted account.
fn open(
    name: &str,
    channel: &'static str,
    rights: &'static [&'static str],
    reactions: Value,
) -> (TempConfig, FakeApi, Harness<'static, Launcher>) {
    let config = TempConfig::new(name);
    let state = Arc::new(Mutex::new((reactions, 0)));
    let api = FakeApi::start(true, move |method, path, _| {
        let mut state = state.lock();
        if let Some(emoji) = path.strip_prefix(&format!("/messages/{MESSAGE}/reactions/")) {
            let emoji = decoded(emoji);
            let (reactions, revision) = &mut *state;
            let list = reactions.as_array_mut().unwrap();
            if !list.iter().any(|r| r["emoji"] == emoji) {
                list.push(json!({"emoji": emoji, "user_ids": []}));
            }
            let given = list.iter_mut().find(|r| r["emoji"] == emoji).unwrap();
            let users = given["user_ids"].as_array_mut().unwrap();
            users.retain(|user| user != LENA);
            if method == "PUT" {
                users.push(json!(LENA));
            }
            list.retain(|r| r["user_ids"] != json!([]));
            *revision += 1;
            return Some(Reply::json(message(channel, reactions, *revision)));
        }
        let dm = json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": MIA, "name": "", "avatar_url": null, "deleted": true},
        });
        match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": env!("CARGO_PKG_VERSION"),
            }))),
            ("GET", "/dms") => Some(Reply::json(json!([dm]))),
            ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm)),
            ("GET", p) if p == format!("/channels/{channel}/messages") => {
                let message = message(channel, &state.0, state.1);
                Some(Reply::json(
                    json!({"messages": [message], "has_more": false}),
                ))
            }
            _ => {
                let mut reply = workspace(method, path)?;
                if let Some(list) = reply.body.get_mut("permissions") {
                    *list = json!(rights);
                }
                if let Some(members) = reply.body.get_mut("members") {
                    let members = members.as_array_mut()?;
                    let mut mia = members[0].clone();
                    mia["user_id"] = json!(MIA);
                    mia["name"] = json!("Mia");
                    mia["username"] = json!("mia");
                    mia["role"] = json!("member");
                    let mut relay = mia.clone();
                    members.push(mia);
                    relay["user_id"] = json!(RELAY);
                    relay["name"] = json!("Relay");
                    relay["username"] = json!("relay");
                    relay["bot"] = json!(true);
                    members.push(relay);
                }
                Some(reply)
            }
        }
    });
    let route = match channel {
        DM => format!("/d/{DM}"),
        _ => format!("/s/{HOME}/c/{channel}"),
    };
    let mut harness = launcher(&api, &route);
    wait_for_label(&mut harness, "Hallo");
    harness.run_steps(2);
    (config, api, harness)
}

/// "Reaktionen ansehen" from the message's menu.
fn view(h: &mut Harness<'_, Launcher>) {
    h.get_by_label("Hallo").click_secondary();
    open_group(h, "Mehr", "Reaktionen ansehen");
    click(h, "Reaktionen ansehen");
    wait_for(h, "the dialog", |h| {
        h.query_by_role_and_label(Role::Heading, "Reaktionen")
            .is_some()
    });
}

fn tab_selected(h: &Harness<'_, Launcher>, label: &str) -> bool {
    h.get_by_role_and_label(Role::Tab, label)
        .accesskit_node()
        .toggled()
        == Some(Toggled::True)
}

/// Every emoji with its count, and who is behind the selected one: someone
/// who left is counted and has no profile, and a click on a member opens
/// theirs in place of the dialog.
#[test]
fn the_dialog_lists_who_reacted_and_opens_a_profile() {
    let (_config, api, mut h) = open(
        "reactors-profile",
        ALLGEMEIN,
        &[],
        json!([
            {"emoji": "👍", "user_ids": [GONE, LENA]},
            {"emoji": "🎉", "user_ids": [MIA]},
        ]),
    );
    view(&mut h);
    assert!(tab_selected(&h, "👍: 2 Reaktionen"));
    assert_eq!(focused_label(&h).as_deref(), Some("👍: 2 Reaktionen"));
    h.get_by_role_and_label(Role::Label, "Ehemaliges Mitglied");
    assert!(
        h.query_by_role_and_label(Role::Button, "Ehemaliges Mitglied")
            .is_none()
    );
    h.get_by_label("Entfernen");
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(3);
    assert!(tab_selected(&h, "🎉: 1 Reaktion"));
    assert_eq!(focused_label(&h).as_deref(), Some("🎉: 1 Reaktion"));
    assert!(h.query_by_label("Ehemaliges Mitglied").is_none());
    assert!(h.query_by_label("Entfernen").is_none());
    click_role(&mut h, Role::Button, "Mia");
    wait_for(&mut h, "Mia's profile", |h| {
        h.query_by_label("@mia").is_some()
            && h.query_by_role_and_label(Role::Heading, "Reaktionen")
                .is_none()
    });
    assert!(!api.asked_starting(&format!("PUT /api/messages/{MESSAGE}")));
}

/// GEL-292: a bot among them is no person, to the eye and the ear.
#[test]
fn the_dialog_labels_a_bot() {
    let reactions = json!([{"emoji": "🎉", "user_ids": [MIA, RELAY]}]);
    let (_config, _api, mut h) = open("reactors-bot", ALLGEMEIN, &[], reactions);
    view(&mut h);
    let labelled = |name: &str| {
        let row = h.get_by_role_and_label(Role::Button, name).rect();
        let mut texts = painted_texts(&h).into_iter();
        texts.any(|(text, at)| text == "Bot" && row.contains_rect(at))
    };
    assert!(labelled("Relay, Bot"));
    assert!(!labelled("Mia"));
}

/// "Entfernen" beside my name takes my reaction back, also without the right
/// to react, and the dialog goes with the last reaction.
#[test]
fn my_own_reaction_comes_off_in_the_dialog() {
    let (_config, api, mut h) = open(
        "reactors-remove",
        ALLGEMEIN,
        &[],
        json!([{"emoji": "👍", "user_ids": [LENA]}]),
    );
    view(&mut h);
    click_role(&mut h, Role::Button, "Entfernen");
    wait_for(&mut h, "the dialog to close", |h| {
        h.query_by_role_and_label(Role::Heading, "Reaktionen")
            .is_none()
    });
    wait_for(&mut h, "the request", |_| {
        api.asked(&format!(
            "DELETE /api/messages/{MESSAGE}/reactions/%F0%9F%91%8D"
        ))
    });
}

/// A deleted account counts as someone who left, also as a DM's peer.
#[test]
fn a_deleted_account_has_no_profile() {
    let given = json!([{"emoji": "👍", "user_ids": [MIA, LENA]}]);
    let (_config, _api, mut h) = open("reactors-deleted", DM, &[], given);
    view(&mut h);
    h.get_by_role_and_label(Role::Label, "Ehemaliges Mitglied");
    assert!(
        h.query_by_role_and_label(Role::Button, "Ehemaliges Mitglied")
            .is_none()
    );
    h.get_by_label("Entfernen");
}

#[test]
fn a_message_without_reactions_has_no_entry_for_them() {
    let (_config, _api, mut h) = open("reactors-none", ALLGEMEIN, &[], json!([]));
    h.get_by_label("Hallo").click_secondary();
    open_group(&mut h, "Mehr", "An Moderation melden");
    assert!(h.query_by_label("Reaktionen ansehen").is_none());
}

/// Shift+Enter gives one reaction after the other from one open picker, and
/// the grid marks those given; again takes one back.
#[test]
fn shift_gives_several_reactions_from_one_picker() {
    let (_config, api, mut h) = open(
        "reactions-several",
        ALLGEMEIN,
        &["add_reactions"],
        json!([{"emoji": "😀", "user_ids": [LENA]}]),
    );
    h.get_by_label("Hallo").click_secondary();
    click(&mut h, "Andere Reaktion auswählen");
    let [first, second, third] =
        ["😀", "😃", "😄"].map(|emoji| super::emoji::label_of(emoji).expect("its name"));
    let marked = |h: &Harness<'_, Launcher>| -> Vec<&str> {
        let mut given = vec![first, second, third];
        given.retain(|name| {
            let cell = h.query_by_role_and_label(Role::Button, name);
            cell.is_some_and(|n| n.accesskit_node().toggled() == Some(Toggled::True))
        });
        given
    };
    wait_for(&mut h, "the mark of 😀", |h| marked(h) == [first]);
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    for _ in [second, third] {
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
        h.run_steps(2);
    }
    wait_for(&mut h, "three marks", |h| {
        marked(h) == [first, second, third]
    });
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    wait_for(&mut h, "the last one back", |h| {
        marked(h) == [first, second]
    });
    h.key_press(egui::Key::Escape);
    wait_for_label(&mut h, "😃: 1 Reaktion, du hast reagiert");
    assert!(h.query_by_label("Reaktion auswählen").is_none());
    for method in ["PUT", "DELETE"] {
        let request = format!("{method} /api/messages/{MESSAGE}/reactions/%F0%9F%98%84");
        wait_for(&mut h, &request, |_| api.asked(&request));
    }
}
