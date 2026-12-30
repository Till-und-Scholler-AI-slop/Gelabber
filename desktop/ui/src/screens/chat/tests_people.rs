//! People are reachable where their name appears (GEL-313): a message's
//! author opens their profile, a right click their person menu; the
//! profile ends a friendship after asking; a nickname names the author
//! while "Erwähnen" writes the account's name.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, choose, click_role, launcher, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const HIS: &str = "00000000-0000-4000-8000-000000000101";
const MINE: &str = "00000000-0000-4000-8000-000000000102";

/// Requests with their bodies.
type Sent = Arc<Mutex<Vec<(String, String)>>>;

fn message(id: &str, author: &str, name: &str, content: &str, n: u8) -> Value {
    json!({
        "id": id, "channel_id": ALLGEMEIN,
        "author": {"id": author, "name": name, "avatar_url": null},
        "content": content, "created_at": format!("2026-11-05T16:{n:02}:00Z"),
        "edited_at": null, "revision": 0, "created_order": n,
    })
}

fn jonas() -> Value {
    json!({"id": JONAS, "name": "Jonas", "username": "jonas", "avatar_url": null})
}

/// How Lena stands to Jonas, and the nicknames she gave.
struct World {
    friends: bool,
    nicknames: Value,
}

/// Wohnzimmer with Jonas as a member and a message of his and one of
/// Lena's in #allgemein; friendship and nickname writes are logged in
/// `sent`.
fn api(sent: &Sent, world: World) -> FakeApi {
    let sent = sent.clone();
    FakeApi::start(true, move |method, path, body| {
        api_route(&sent, &world, method, path, body)
    })
}

/// [`api`]'s answer to one request.
fn api_route(sent: &Sent, world: &World, method: &str, path: &str, body: &str) -> Option<Reply> {
    let log = || {
        sent.lock()
            .push((format!("{method} {path}"), body.to_owned()))
    };
    match (method, path) {
        ("GET", p) if p == format!("/servers/{HOME}") => {
            let mut detail = workspace(method, path)?.body;
            // Lena writes in #allgemein: "Erwähnen" is offered.
            detail["permissions"]
                .as_array_mut()?
                .push(json!("send_messages"));
            detail["members"].as_array_mut()?.push(json!({
                "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                "avatar_url": null,
                "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                "accent_color": null, "avatar_decoration": null, "role": "member",
                "role_ids": []
            }));
            Some(Reply::json(detail))
        }
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(json!({
            "messages": [
                message(HIS, JONAS, "Jonas", "Kauft billige Uhren!", 1),
                message(MINE, LENA, "Lena", "Bitte nicht.", 2),
            ],
            "has_more": false
        }))),
        ("GET", "/users/me/blocks") => Some(Reply::json(json!([]))),
        ("GET", "/friends") => {
            let friends = if world.friends {
                json!([{"user": jonas(), "since": "2026-02-01T00:00:00Z"}])
            } else {
                json!([])
            };
            Some(Reply::json(
                json!({"friends": friends, "incoming": [], "outgoing": []}),
            ))
        }
        ("GET", "/me/nicknames") => Some(Reply::json(world.nicknames.clone())),
        ("DELETE", p) if p == format!("/friends/{JONAS}") => {
            log();
            Some(Reply::status(204, Value::Null))
        }
        ("PUT", p) if p == format!("/users/{JONAS}/nickname") => {
            log();
            Some(Reply::status(204, Value::Null))
        }
        _ => workspace(method, path),
    }
}

fn sent_to(sent: &Sent, line: &str) -> Option<String> {
    sent.lock()
        .iter()
        .find(|(l, _)| l == line)
        .map(|(_, b)| b.clone())
}

fn opened(sent: &Sent, world: World) -> (FakeApi, egui_kittest::Harness<'static, Launcher>) {
    let api = api(sent, world);
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Kauft billige Uhren!");
    wait_until_idle(&mut harness);
    (api, harness)
}

fn menu_items(h: &egui_kittest::Harness<'_, Launcher>) -> Vec<String> {
    h.query_all_by_role(Role::MenuItem)
        .filter_map(|n| n.accesskit_node().label())
        .collect()
}

/// A right click on Jonas's name opens his person menu in the contract's
/// order; Lena's own name offers only her profile.
#[test]
fn a_right_click_on_the_author_opens_the_person_menu() {
    let _config = TempConfig::new("people-menu");
    let sent: Sent = Arc::default();
    let world = World {
        friends: false,
        nicknames: json!([]),
    };
    let (_api, mut harness) = opened(&sent, world);

    harness
        .get_by_role_and_label(Role::Link, "Jonas")
        .click_secondary();
    wait_for_label(&mut harness, "Erwähnen");
    assert_eq!(
        menu_items(&harness),
        [
            "Profil",
            "Nachricht",
            "Erwähnen",
            "Freund hinzufügen",
            "Mehr"
        ]
    );
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| {
        h.query_by_label("Erwähnen").is_none()
    });

    harness
        .get_by_role_and_label(Role::Link, "Lena")
        .click_secondary();
    wait_for(&mut harness, "Lena's menu", |h| !menu_items(h).is_empty());
    assert_eq!(menu_items(&harness), ["Profil"]);
}

/// GEL-292: a bot's messages say what it is, and neither its menu nor its
/// profile offers a message, a friend request or a report.
#[test]
fn a_bot_is_labelled_and_takes_no_messages() {
    let _config = TempConfig::new("people-bot");
    let sent: Sent = Arc::default();
    let api = FakeApi::start(true, move |method, path, body| {
        let world = World {
            friends: false,
            nicknames: json!([]),
        };
        if (method, path) == ("GET", format!("/users/{JONAS}").as_str()) {
            let mut profile = jonas();
            profile["bot"] = true.into();
            return Some(Reply::json(profile));
        }
        let mut reply = api_route(&sent, &world, method, path, body)?;
        if path == format!("/servers/{HOME}") {
            reply.body["members"][1]["bot"] = true.into();
        } else if path == format!("/channels/{ALLGEMEIN}/messages") {
            reply.body["messages"][0]["author"]["bot"] = true.into();
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Kauft billige Uhren!");
    wait_until_idle(&mut harness);

    harness
        .get_by_role_and_label(Role::Link, "Jonas, Bot")
        .click_secondary();
    wait_for_label(&mut harness, "Erwähnen");
    assert_eq!(menu_items(&harness), ["Profil", "Erwähnen", "Mehr"]);
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| {
        h.query_by_label("Erwähnen").is_none()
    });

    harness
        .get_by_role_and_label(Role::Link, "Jonas, Bot")
        .click();
    wait_for(&mut harness, "the profile", |h| {
        h.query_by_label("Blockieren").is_some()
    });
    for action in ["Nachricht senden", "Freund hinzufügen", "Melden"] {
        assert!(harness.query_by_label(action).is_none(), "{action}");
    }
}

/// GEL-337: a webhook's messages say so, and its name opens nothing: there
/// is no member behind it.
#[test]
fn a_webhook_is_labelled_and_opens_no_profile() {
    let _config = TempConfig::new("people-webhook");
    let sent: Sent = Arc::default();
    let api = FakeApi::start(true, move |method, path, body| {
        let world = World {
            friends: false,
            nicknames: json!([]),
        };
        let mut reply = api_route(&sent, &world, method, path, body)?;
        if path == format!("/channels/{ALLGEMEIN}/messages") {
            let author = &mut reply.body["messages"][0]["author"];
            author["bot"] = true.into();
            author["webhook"] = true.into();
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Kauft billige Uhren!");
    harness.get_by_role_and_label(Role::Label, "Jonas, Webhook");
    assert!(
        harness
            .query_by_role_and_label(Role::Link, "Jonas, Webhook")
            .is_none()
    );
}

/// A click on Jonas's name opens his member profile.
#[test]
fn a_click_on_the_author_opens_the_profile() {
    let _config = TempConfig::new("people-profile");
    let sent: Sent = Arc::default();
    let world = World {
        friends: false,
        nicknames: json!([]),
    };
    let (_api, mut harness) = opened(&sent, world);
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Nachricht senden")
            .is_none()
    );
    harness.get_by_role_and_label(Role::Link, "Jonas").click();
    wait_for(&mut harness, "the profile", |h| {
        h.query_by_role_and_label(Role::Button, "Nachricht senden")
            .is_some()
    });
    harness.get_by_role_and_label(Role::Button, "Freund hinzufügen");
}

/// "Befreundet" on the profile offers "Freund entfernen", which asks the
/// friend list's question before the friendship ends.
#[test]
fn the_profile_ends_a_friendship_after_asking() {
    let _config = TempConfig::new("people-unfriend");
    let sent: Sent = Arc::default();
    let world = World {
        friends: true,
        nicknames: json!([]),
    };
    let (_api, mut harness) = opened(&sent, world);
    harness.get_by_role_and_label(Role::Link, "Jonas").click();
    wait_for(&mut harness, "the profile", |h| {
        h.query_by_role_and_label(Role::Button, "Befreundet")
            .is_some()
    });
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Befreundet");
    wait_for_label(&mut harness, "Freund entfernen");
    harness.get_by_role_and_label(Role::Button, "Spitzname festlegen");
    click_role(&mut harness, Role::Button, "Freund entfernen");
    wait_for_label(&mut harness, "Jonas aus deinen Freunden entfernen?");
    assert!(sent_to(&sent, &format!("DELETE /friends/{JONAS}")).is_none());
    click_role(&mut harness, Role::Button, "Entfernen");
    let line = format!("DELETE /friends/{JONAS}");
    wait_for(&mut harness, "the friendship to end", |_| {
        sent_to(&sent, &line).is_some()
    });
}

/// Jonas's open profile follows the end of the friendship: the server
/// refuses a request to a friend (`can_friend: false`) and takes one once
/// they are friends no more, so "Freund hinzufügen" comes back (GEL-320).
#[test]
fn an_open_profile_offers_a_request_once_the_friendship_ends() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("people-unfriend-offer");
    let sent: Sent = Arc::default();
    let friends = Arc::new(AtomicBool::new(true));
    let base = {
        let friends = friends.clone();
        let sent = sent.clone();
        move |method: &str, path: &str, body: &str| {
            let world = World {
                friends: friends.load(Ordering::SeqCst),
                nicknames: json!([]),
            };
            let reply = api_route(&sent, &world, method, path, body);
            if (method, path) == ("DELETE", &format!("/friends/{JONAS}") as &str) {
                friends.store(false, Ordering::SeqCst);
            }
            reply
        }
    };
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path) == ("GET", &format!("/users/{JONAS}") as &str) {
            let friends = friends.load(Ordering::SeqCst);
            return Some(Reply::json(json!({
                "id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false,
                "avatar_url": null, "created_at": "2025-03-04T12:00:00Z", "bio": null,
                "pronouns": null, "status_text": null, "accent_color": null,
                "banner_color": null, "banner_url": null, "avatar_decoration": null,
                "can_message": true, "can_friend": !friends, "operator": false, "mutual_servers": {"items": [], "more": 0},
                "mutual_friends": {"items": [], "more": 0}
            })));
        }
        base(method, path, body)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Kauft billige Uhren!");
    wait_until_idle(&mut harness);
    harness.get_by_role_and_label(Role::Link, "Jonas").click();
    wait_for(&mut harness, "the profile", |h| {
        h.query_by_role_and_label(Role::Button, "Befreundet")
            .is_some()
    });
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Befreundet");
    wait_for_label(&mut harness, "Freund entfernen");
    click_role(&mut harness, Role::Button, "Freund entfernen");
    wait_for_label(&mut harness, "Jonas aus deinen Freunden entfernen?");
    click_role(&mut harness, Role::Button, "Entfernen");
    wait_for(&mut harness, "the offer to ask again", |h| {
        h.query_by_role_and_label(Role::Button, "Freund hinzufügen")
            .is_some()
    });
}

/// Lena calls Jonas "Jojo": his messages say so, his menu offers to
/// change and remove it, and "Erwähnen" still writes "@Jonas " into the
/// composer, the name the mention goes out with.
#[test]
fn a_nickname_names_the_author_and_a_mention_keeps_the_account_name() {
    let _config = TempConfig::new("people-nickname");
    let sent: Sent = Arc::default();
    let world = World {
        friends: true,
        nicknames: json!([{"user_id": JONAS, "nickname": "Jojo"}]),
    };
    let (_api, mut harness) = opened(&sent, world);
    wait_for(&mut harness, "the nickname", |h| {
        h.query_by_role_and_label(Role::Link, "Jojo").is_some()
    });
    assert!(
        harness
            .query_by_role_and_label(Role::Link, "Jonas")
            .is_none()
    );

    harness
        .get_by_role_and_label(Role::Link, "Jojo")
        .click_secondary();
    choose(&mut harness, &["Mehr"]);
    wait_for_label(&mut harness, "Spitzname festlegen");
    let items = menu_items(&harness);
    for item in [
        "Freund entfernen",
        "Spitzname festlegen",
        "Spitzname entfernen",
    ] {
        assert!(items.iter().any(|i| i == item), "{item} in {items:?}");
    }
    click_role(&mut harness, Role::MenuItem, "Erwähnen");
    let channel: Uuid = ALLGEMEIN.parse().expect("an id");
    let ctx = harness.ctx.clone();
    let draft = || {
        super::chat_state(&ctx)
            .lock()
            .composers
            .get(&channel)
            .map(|c| c.draft.clone())
    };
    wait_for(&mut harness, "the mention", |_| draft().is_some());
    assert_eq!(draft().as_deref(), Some("@Jonas "));
}

/// "Spitzname festlegen" asks for the name and sends it trimmed.
#[test]
fn a_nickname_is_set_from_the_person_menu() {
    let _config = TempConfig::new("people-nickname-set");
    let sent: Sent = Arc::default();
    let world = World {
        friends: true,
        nicknames: json!([]),
    };
    let (_api, mut harness) = opened(&sent, world);
    harness
        .get_by_role_and_label(Role::Link, "Jonas")
        .click_secondary();
    choose(&mut harness, &["Mehr"]);
    wait_for_label(&mut harness, "Spitzname festlegen");
    assert!(harness.query_by_label("Spitzname entfernen").is_none());
    click_role(&mut harness, Role::MenuItem, "Spitzname festlegen");
    wait_for_label(&mut harness, "Spitzname für Jonas");
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::TextInput, "Spitzname")
        .type_text("  Jojo ");
    harness.run_steps(2);
    click_role(&mut harness, Role::Button, "Speichern");
    let line = format!("PUT /users/{JONAS}/nickname");
    wait_for(&mut harness, "the nickname to be sent", |_| {
        sent_to(&sent, &line).is_some()
    });
    assert_eq!(
        sent_to(&sent, &line).as_deref(),
        Some(r#"{"nickname":"Jojo"}"#)
    );
}

const DM: &str = "00000000-0000-4000-8000-0000000000d7";

/// A conversation with Jonas holding Lena's `content`; `deleted` marks
/// his account as gone, which leaves no name.
fn dm_api(content: &'static str, deleted: bool) -> FakeApi {
    FakeApi::start(true, move |method, path, _| {
        let dm = json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {
                "id": JONAS, "name": if deleted { "" } else { "Jonas" },
                "avatar_url": null, "deleted": deleted
            }
        });
        match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([dm]))),
            ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm)),
            ("GET", p) if p == format!("/channels/{DM}/messages") => {
                let mut mine = message(MINE, LENA, "Lena", content, 2);
                mine["channel_id"] = json!(DM);
                Some(Reply::json(json!({"messages": [mine], "has_more": false})))
            }
            ("GET", p) if p == format!("/users/{LENA}") => Some(Reply::json(json!({
                "id": LENA, "name": "Lena", "username": "lena", "deactivated": false,
                "avatar_url": null,
                "created_at": "2025-03-04T12:00:00Z", "bio": null, "pronouns": null,
                "status_text": null, "accent_color": null, "banner_color": null,
                "banner_url": null, "avatar_decoration": null,
                "can_message": false, "can_friend": false, "operator": false, "mutual_servers": {"items": [], "more": 0},
                "mutual_friends": {"items": [], "more": 0}
            }))),
            ("GET", "/users/me/blocks") => Some(Reply::json(json!([]))),
            ("GET", "/friends") => Some(Reply::json(
                json!({"friends": [], "incoming": [], "outgoing": []}),
            )),
            ("GET", "/me/nicknames") => Some(Reply::json(json!([]))),
            _ => workspace(method, path),
        }
    })
}

/// Lena's own name in a DM opens her own profile, which offers nothing
/// to do to herself: no friendship, no block, no report.
#[test]
fn my_own_name_in_a_dm_opens_my_profile_without_actions() {
    let _config = TempConfig::new("people-own-dm");
    let api = dm_api("Bis morgen.", false);
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    wait_for_label(&mut harness, "Bis morgen.");
    wait_until_idle(&mut harness);
    // The conversation's header may offer some of them for Jonas.
    let count = |h: &egui_kittest::Harness<'_, Launcher>, action: &str| {
        h.query_all_by_role_and_label(Role::Button, action).count()
    };
    let actions = ["Freund hinzufügen", "Blockieren", "Melden"];
    let before = actions.map(|action| count(&harness, action));
    harness.get_by_role_and_label(Role::Link, "Lena").click();
    wait_for_label(&mut harness, "Profil von Lena");
    wait_until_idle(&mut harness);
    for (action, before) in actions.iter().zip(before) {
        assert_eq!(
            count(&harness, action),
            before,
            "{action} on my own profile"
        );
    }
}

/// Jonas deleted his account: a mention of him opens neither a profile
/// nor a person menu.
#[test]
fn a_mention_of_a_deleted_account_opens_nothing() {
    let _config = TempConfig::new("people-deleted-mention");
    let api = dm_api(
        concat!("Wo ist <@", "00000000-0000-4000-8000-00000000007c", ">?"),
        true,
    );
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    let mention = "@Gelöschtes Konto";
    wait_for_label(&mut harness, mention);
    wait_until_idle(&mut harness);
    harness.get_by_label(mention).click_secondary();
    harness.run_steps(4);
    assert!(
        menu_items(&harness).is_empty(),
        "{:?}",
        menu_items(&harness)
    );
    harness.get_by_label(mention).click();
    harness.run_steps(4);
    assert!(harness.query_by_label_contains("Profil von").is_none());
}

/// GEL-335: a message's author has the frame of the member list in a
/// server and of the DM's other person there; who left the server has none.
#[test]
fn authors_have_the_frame_of_their_member_row_or_dm() {
    use crate::widgets::AvatarFrame;
    let id = |text: &str| text.parse::<Uuid>().expect("an id");
    let mut s = gelabber_client::State::default();
    let mut detail = workspace("GET", &format!("/servers/{HOME}"))
        .expect("the server")
        .body;
    detail["members"][0]["avatar_decoration"] = "ring".into();
    detail["members"][0]["accent_color"] = "#ff5500".into();
    let detail = serde_json::from_value(detail).expect("a server");
    s.server_details.insert(id(HOME), detail);
    let dm = id("00000000-0000-4000-8000-000000000200");
    s.dms = vec![
        serde_json::from_value(json!({
            "id": dm, "kind": "dm", "callable": false, "created_at": "2026-10-01T00:00:00Z",
            "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null,
                     "avatar_decoration": "glow", "accent_color": null},
        }))
        .expect("a DM"),
    ];
    let in_server = super::author_frames(&s, Some(id(HOME)), id(ALLGEMEIN));
    assert_eq!(
        in_server.get(&id(LENA)),
        AvatarFrame::of(Some("ring"), Some("#ff5500")).as_ref()
    );
    assert_eq!(in_server.get(&id(JONAS)), None);
    let in_dm = super::author_frames(&s, None, dm);
    assert_eq!(
        in_dm.get(&id(JONAS)),
        AvatarFrame::of(Some("glow"), None).as_ref()
    );
}
