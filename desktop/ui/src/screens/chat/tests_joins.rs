//! The line that someone joined the server (GEL-138), in the running app
//! against the stand-in API.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, launcher, wait_for, wait_for_label, wait_until_idle,
    workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::painted;

const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const SAID: &str = "Jonas ist dem Server beigetreten.";

fn message(n: u8, author: (&str, &str), content: &str) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000001{n:02}"), "channel_id": ALLGEMEIN,
        "author": {"id": author.0, "name": author.1, "avatar_url": null},
        "content": content,
        "created_at": format!("2026-12-05T16:{n:02}:00Z"), "edited_at": null,
        "revision": 0, "created_order": n,
    })
}

/// #allgemein with the line that Jonas, "Joni" when he joined, came and
/// Lena's reply to it.
fn api(blocked: bool) -> FakeApi {
    let mut line = message(1, (JONAS, "Jonas"), "Joni");
    line["system"] = json!({"kind": "member_joined", "params": {}});
    let mut reply = message(2, (LENA, "Lena"), "Hallo!");
    reply["reply"] = json!({
        "id": line["id"], "deleted": false, "author": {"id": JONAS, "name": "Jonas"},
        "excerpt": "Joni", "joined": true,
    });
    FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
        ("GET", "/users/me/blocks") if blocked => Some(Reply::json(json!([
            {"id": JONAS, "name": "Jonas", "created_at": "2026-01-01T00:00:00Z"}
        ]))),
        ("GET", p) if p == format!("/servers/{HOME}") => {
            let mut detail = workspace(method, path)?.body;
            detail["members"].as_array_mut()?.push(json!({
                "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                "avatar_url": null, "joined_at": "2026-12-05T16:01:00Z", "status_text": null,
                "accent_color": null, "avatar_decoration": null, "role": "member",
                "role_ids": []
            }));
            Some(Reply::json(detail))
        }
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(
            json!({"messages": [line, reply], "has_more": false}),
        )),
        _ => workspace(method, path),
    })
}

fn open(api: &FakeApi) -> egui_kittest::Harness<'static, crate::setup::Launcher> {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Hallo!");
    wait_until_idle(&mut harness);
    harness
}

/// The line names Jonas as he is called now, a reply quotes it in words,
/// and a click on his name opens his profile.
#[test]
fn the_line_says_who_joined_and_leads_to_their_profile() {
    let _config = TempConfig::new("joins-line");
    let api = api(false);
    let mut harness = open(&api);
    assert!(harness.query_all_by_label_contains(SAID).count() > 0);
    assert!(painted(&harness, "ist dem Server beigetreten"));
    assert!(!painted(&harness, "Joni"));
    harness.get_by_role_and_label(Role::Link, "Jonas").click();
    wait_for(&mut harness, "the profile", |h| {
        h.query_by_role_and_label(Role::Heading, "Profil von Jonas")
            .is_some()
    });
}

#[test]
fn the_line_of_someone_blocked_is_folded() {
    let _config = TempConfig::new("joins-blocked");
    let api = api(true);
    let mut harness = open(&api);
    wait_for(&mut harness, "the fold", |h| {
        h.query_all_by_label_contains(SAID).count() == 0 && painted(h, "Blockierte Nachricht")
    });
}
