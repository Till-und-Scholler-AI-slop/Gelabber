//! The message menu's "Konto sperren" (GEL-121), against the stand-in API:
//! a moderator bans the account of someone who is no member any more,
//! with the member ban's question. Also who may take a message's link
//! previews off it (GEL-124).

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::tests_menu::open_group;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_last, launcher, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

/// Left the server; their message stays.
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
/// Still a member.
const MIA: &str = "00000000-0000-4000-8000-00000000007d";

fn message(n: u8, author: &str, name: &str, content: &str) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000001{n:02}"),
        "channel_id": ALLGEMEIN,
        "author": {"id": author, "name": name, "avatar_url": null},
        "content": content,
        "created_at": "2026-11-05T16:21:00Z",
        "edited_at": null,
        "revision": 0,
        "created_order": n,
    })
}

/// #allgemein with a message of Jonas, who left, and one of Mia; Lena
/// holds `permissions`. Bans are logged with their bodies.
fn api(permissions: Value, bans: Arc<Mutex<Vec<String>>>) -> FakeApi {
    FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/servers") => {
            let mut reply = workspace(method, path)?;
            reply.body[0]["permissions"] = permissions.clone();
            Some(reply)
        }
        ("GET", p) if p == format!("/servers/{HOME}") => {
            let mut reply = workspace(method, path)?;
            reply.body["permissions"] = permissions.clone();
            let mut mia = reply.body["members"][0].clone();
            mia["user_id"] = json!(MIA);
            mia["name"] = json!("Mia");
            mia["role"] = json!("member");
            reply.body["members"].as_array_mut()?.push(mia);
            Some(reply)
        }
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(json!({
            "messages": [
                message(1, JONAS, "Jonas", "Ich bin dann mal weg"),
                message(2, MIA, "Mia", "Schade")
            ],
            "has_more": false
        }))),
        ("POST", p) if p == format!("/servers/{HOME}/ban") => {
            bans.lock().push(body.to_owned());
            Some(Reply::json(Value::Null))
        }
        _ => workspace(method, path),
    })
}

/// The channel, once both messages show.
fn channel(api: &FakeApi) -> egui_kittest::Harness<'static, crate::Launcher> {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Ich bin dann mal weg");
    wait_for_label(&mut harness, "Schade");
    wait_until_idle(&mut harness);
    harness
}

/// A moderator's menu on a former member's message offers "Konto
/// sperren", which asks the member ban's question and bans the account;
/// on a member's message it offers what it did before.
#[test]
fn a_moderator_bans_the_account_of_a_former_member() {
    let _config = TempConfig::new("chat-ban-account");
    let bans = Arc::<Mutex<Vec<String>>>::default();
    let api = api(
        json!(["manage_server", "moderate_members", "manage_messages"]),
        bans.clone(),
    );
    let mut harness = channel(&api);
    harness.get_by_label("Schade").click_secondary();
    open_group(&mut harness, "Mehr", "An Moderation melden");
    assert!(harness.query_by_label("Konto sperren").is_none(), "Mia");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| {
        h.query_by_label("Mehr").is_none()
    });
    harness
        .get_by_label("Ich bin dann mal weg")
        .click_secondary();
    open_group(&mut harness, "Mehr", "Konto sperren");
    click(&mut harness, "Konto sperren");
    wait_for_label(&mut harness, "Jonas sperren?");
    harness.get_by_label("Nachrichten löschen");
    click_last(&mut harness, Role::Button, "Sperren");
    wait_for(&mut harness, "the ban", |_| !bans.lock().is_empty());
    let body: Value = serde_json::from_str(&bans.lock()[0]).unwrap();
    assert_eq!(
        body,
        json!({"user_id": JONAS, "delete_messages_seconds": 0})
    );
}

/// Without `moderate_members`, a former member's message offers no ban.
#[test]
fn only_moderators_ban_an_account_from_a_message() {
    let _config = TempConfig::new("chat-ban-account-member");
    let api = api(json!(["manage_messages"]), Arc::default());
    let mut harness = channel(&api);
    harness
        .get_by_label("Ich bin dann mal weg")
        .click_secondary();
    open_group(&mut harness, "Mehr", "An Moderation melden");
    assert!(harness.query_by_label("Konto sperren").is_none());
}

/// The ✕ on a preview card: its author and whoever manages messages take
/// the previews of the message off it, nobody else sees it.
#[test]
fn the_author_and_moderators_remove_link_previews() {
    let _config = TempConfig::new("chat-remove-previews");
    let mut mine = message(1, LENA, "Lena", "Mein Link");
    let mut theirs = message(2, MIA, "Mia", "Ihr Link");
    for (message, host) in [(&mut mine, "mein.example"), (&mut theirs, "ihr.example")] {
        message["previews"] = json!([{"url": format!("https://{host}/"), "title": "Titel"}]);
    }
    for (permissions, messages) in [(json!([]), 1), (json!(["manage_messages"]), 2)] {
        let history = [mine.clone(), theirs.clone()];
        let removed = Arc::<Mutex<Vec<String>>>::default();
        let log = removed.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if method == "DELETE" && path.ends_with("/previews") {
                log.lock().push(path.to_owned());
                return Some(Reply::json(Value::Null));
            }
            if path == format!("/channels/{ALLGEMEIN}/messages") {
                return Some(Reply::json(json!({"messages": history, "has_more": false})));
            }
            let mut reply = workspace(method, path)?;
            let server = match path {
                "/servers" => &mut reply.body[0],
                _ => &mut reply.body,
            };
            if server.get("permissions").is_some() {
                server["permissions"] = permissions.clone();
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "mein.example");
        wait_for_label(&mut harness, "ihr.example");
        wait_until_idle(&mut harness);
        let buttons = harness.query_all_by_label("Vorschauen entfernen").count();
        assert_eq!(buttons, messages, "{messages}");
        click_last(&mut harness, Role::Button, "Vorschauen entfernen");
        wait_for(&mut harness, "the removal", |_| !removed.lock().is_empty());
        // The last one: Mia's where there are two.
        let id = if messages == 1 {
            &mine["id"]
        } else {
            &theirs["id"]
        };
        let path = format!("/messages/{}/previews", id.as_str().expect("an id"));
        assert_eq!(*removed.lock(), [path]);
    }
}
