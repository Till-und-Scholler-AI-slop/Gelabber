//! Links to places in the running app (GEL-310), against the stand-in API:
//! a link to this instance in a message opens inside the app, a message
//! link opens its message, "Link kopieren" of a message and of a channel,
//! a link into a channel this account does not see, and invite cards.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_role, launcher, press_at, wait_for,
    wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::open_testing::Recording;
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;

/// "musik" of the stand-in's server.
const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
/// "Wohnzimmer", its voice channel.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
/// A channel the server does not list to Lena.
const HIDDEN: &str = "00000000-0000-4000-8000-0000000000c9";
const HIT: &str = "00000000-0000-4000-8000-0000000001e1";

fn message(id: &str, channel: &str, content: &str) -> Value {
    json!({
        "id": id,
        "channel_id": channel,
        "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
        "content": content,
        "created_at": "2026-11-05T16:21:00Z",
        "edited_at": null,
        "revision": 0,
        "created_order": 1,
    })
}

/// The stand-in whose #allgemein holds one message, written with the
/// stand-in's own address; `more` answers before the rest.
fn api_with(
    content: impl Fn(&str) -> String + Send + Sync + 'static,
    more: impl Fn(&str, &str) -> Option<Reply> + Send + Sync + 'static,
) -> FakeApi {
    let origin = std::sync::Arc::new(parking_lot::Mutex::new(String::new()));
    let seen = origin.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if let Some(reply) = more(method, path) {
            return Some(reply);
        }
        match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let text = content(&seen.lock());
                Some(Reply::json(json!({
                    "messages": [message("00000000-0000-4000-8000-000000000101", ALLGEMEIN, &text)],
                    "has_more": false
                })))
            }
            ("GET", p) if p == format!("/channels/{MUSIK}/messages/{HIT}/context") => {
                Some(Reply::json(json!({
                    "target_id": HIT,
                    "messages": [message(HIT, MUSIK, "Das Lied von gestern")],
                    "before": "", "after": ""
                })))
            }
            _ => workspace(method, path),
        }
    });
    *origin.lock() = api.origin.clone();
    api
}

/// Keeps what was copied instead of the system clipboard.
fn record_copies(ctx: &egui::Context) {
    super::clipboard::set_copier(ctx, |ctx, text| {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("copied"), text.to_owned()));
        true
    });
}

fn copied(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp(egui::Id::unique("copied")))
}

/// A link to a message of this instance opens that message in its
/// channel, inside the app, without asking.
#[test]
fn a_link_to_this_instance_opens_in_the_app() {
    let _config = TempConfig::new("links-in-app");
    let opened = Recording::start();
    let api = api_with(
        |origin| format!("Hört mal: {origin}/s/{HOME}/c/{MUSIK}?m={HIT}"),
        |_, _| None,
    );
    let link = format!("{}/s/{HOME}/c/{MUSIK}?m={HIT}", api.origin);
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, &link);
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Link, &link);
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{MUSIK}"));
    wait_for_label(&mut harness, "Das Lied von gestern");
    wait_for_label(&mut harness, "Zu den neuesten Nachrichten");
    assert!(harness.query_by_label(LEAVE).is_none());
    assert!(opened.opened().is_empty());
    // The address keeps the channel alone.
    let href = harness
        .state_mut()
        .app()
        .map(|app| app.nav().location().href());
    assert_eq!(href, Some(format!("/s/{HOME}/c/{MUSIK}")));
}

/// GEL-338: a channel linked in a message opens by its chip; one this
/// account does not see has no name and no link.
#[test]
fn a_linked_channel_opens_in_the_app() {
    let _config = TempConfig::new("links-channel");
    let api = api_with(
        |_| format!("Kommt in <#{MUSIK}>, nicht in <#{HIDDEN}>"),
        |_, _| None,
    );
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Kommt in musik, nicht in #unbekannter Kanal");
    wait_until_idle(&mut harness);
    // The chip lies right of the channel list's row of the same name.
    let chip = harness
        .query_all_by_role_and_label(Role::Link, "musik")
        .map(|link| link.rect())
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .expect("the chip");
    press_at(&mut harness, chip.center());
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{MUSIK}"));
}

/// The question before a link to another site.
const LEAVE: &str = "Gelabber verlassen?";
const PLAN: &str = "https://example.org/plan";

/// The stand-in with a message that links to another site.
fn api_with_plan() -> FakeApi {
    api_with(|_| format!("Der Plan: {PLAN}"), |_, _| None)
}

/// GEL-161: a link to another site asks first and opens nothing until
/// asked to; Esc cancels, Enter opens it, and the domain stays untrusted.
#[test]
fn a_link_to_another_site_asks_before_it_opens() {
    let _config = TempConfig::new("links-leave");
    let opened = Recording::start();
    let api = api_with_plan();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, PLAN);
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Link, PLAN);
    wait_for_label(&mut harness, LEAVE);
    assert!(
        harness
            .query_by_label("example.org immer vertrauen")
            .is_some()
    );
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the question closed", |h| {
        h.query_by_label(LEAVE).is_none()
    });
    assert!(opened.opened().is_empty());
    click_role(&mut harness, Role::Link, PLAN);
    wait_for_label(&mut harness, LEAVE);
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the browser", |_| opened.opened() == [PLAN]);
    wait_for(&mut harness, "the question closed", |h| {
        h.query_by_label(LEAVE).is_none()
    });
    assert!(prefs::get(&harness.ctx).trusted_domains.is_empty());
}

/// GEL-161: "example.org immer vertrauen" and "Link öffnen" open the link
/// and keep the domain, whose links open directly from then on.
#[test]
fn a_trusted_domain_opens_without_asking() {
    let _config = TempConfig::new("links-trust");
    let opened = Recording::start();
    let api = api_with_plan();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, PLAN);
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Link, PLAN);
    wait_for_label(&mut harness, LEAVE);
    click_role(&mut harness, Role::CheckBox, "example.org immer vertrauen");
    click(&mut harness, "Link öffnen");
    wait_for(&mut harness, "the browser", |_| opened.opened() == [PLAN]);
    assert_eq!(
        prefs::get(&harness.ctx).trusted_domains,
        ["example.org".to_owned()]
    );
    wait_for(&mut harness, "the question closed", |h| {
        h.query_by_label(LEAVE).is_none()
    });
    click_role(&mut harness, Role::Link, PLAN);
    wait_for(&mut harness, "the browser again", |_| {
        opened.opened() == [PLAN, PLAN]
    });
    assert!(harness.query_by_label(LEAVE).is_none());
}

/// A message link into a voice channel opens its chat at the message.
#[test]
fn a_message_link_into_a_voice_channel_opens_its_chat() {
    let _config = TempConfig::new("links-voice-chat");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{LOUNGE}/messages/{HIT}/context") => {
            Some(Reply::json(json!({
                "target_id": HIT,
                "messages": [message(HIT, LOUNGE, "Wer kommt heute?")],
                "before": "", "after": ""
            })))
        }
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{LOUNGE}?m={HIT}"));
    wait_for_label(&mut harness, "Wer kommt heute?");
    wait_for_label(&mut harness, "Zu den neuesten Nachrichten");
}

/// A message link to a channel the server does not show this account
/// says so in words, without the channel's name; the same address
/// without a message still goes to the server.
#[test]
fn a_message_link_to_a_channel_out_of_reach_says_no_access() {
    let _config = TempConfig::new("links-no-access");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{HIDDEN}?m={HIT}"));
    wait_for_label(&mut harness, "Kein Zugriff");
    harness.get_by_label("Du hast keinen Zugriff auf diesen Kanal oder diese Unterhaltung.");
    wait_until_idle(&mut harness);
    harness.get_by_label("Kein Zugriff");
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{HIDDEN}"));

    // Without a message, the server's first text channel takes its place.
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{HIDDEN}"));
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    assert!(harness.query_by_label("Kein Zugriff").is_none());
}

/// The message menu's "Link kopieren" copies the message's address.
#[test]
fn the_message_menu_copies_the_messages_link() {
    let _config = TempConfig::new("links-copy-message");
    let api = api_with(|_| "Kommt ihr heute?".into(), |_, _| None);
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Kommt ihr heute?");
    wait_until_idle(&mut harness);
    record_copies(&harness.ctx);
    harness.get_by_label("Kommt ihr heute?").click_secondary();
    wait_for_label(&mut harness, "Link kopieren");
    click(&mut harness, "Link kopieren");
    wait_for_label(&mut harness, "Link kopiert.");
    assert_eq!(
        copied(&harness.ctx),
        Some(format!(
            "{}/s/{HOME}/c/{ALLGEMEIN}?m=00000000-0000-4000-8000-000000000101",
            api.origin
        ))
    );
}

/// A channel's menu, text or voice, copies the channel's address.
#[test]
fn a_channels_menu_copies_its_link() {
    let _config = TempConfig::new("links-copy-channel");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "musik");
    wait_until_idle(&mut harness);
    record_copies(&harness.ctx);
    for (name, channel) in [("musik", MUSIK), ("Wohnzimmer", LOUNGE)] {
        // The channel list's row, right of the server rail.
        harness
            .query_all_by_role_and_label(Role::Link, name)
            .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
            .expect("the channel's row")
            .click_secondary();
        wait_for_label(&mut harness, "Link kopieren");
        click(&mut harness, "Link kopieren");
        wait_for(&mut harness, "the copy", |h| {
            copied(&h.ctx) == Some(format!("{}/s/{HOME}/c/{channel}", api.origin))
        });
        wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label("Link kopieren").is_none()
        });
    }
    harness.get_by_label("Link kopiert.");
}

/// An invite of this instance in a message shows a card: "Beitreten",
/// which joins and opens the server; a dead link and a ban say so, the
/// ban with its reason and who can lift it (GEL-118).
#[test]
fn invite_links_show_a_card_to_join() {
    let _config = TempConfig::new("links-invite-card");
    let preview = |member: bool| {
        json!({
            "code": "abc",
            "server": {"id": HOME, "name": "Spieleabend", "icon_url": null, "member_count": 12},
            "expires_at": null,
            "member": member
        })
    };
    let api = api_with(
        |origin| {
            format!("Kommt dazu: {origin}/invite/abc, {origin}/invite/weg und {origin}/invite/bann")
        },
        move |method, path| match (method, path) {
            ("GET", "/invites/abc") => Some(Reply::json(preview(false))),
            ("GET", "/invites/weg") => Some(Reply::error(404, "not_found")),
            ("GET", "/invites/bann") => Some(Reply::status(
                403,
                json!({"error": "banned", "message": "banned", "reason": "Spam"}),
            )),
            ("POST", "/invites/abc/join") => {
                let servers = workspace("GET", "/servers").expect("servers");
                Some(Reply::json(servers.body[0].clone()))
            }
            _ => None,
        },
    );
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Spieleabend");
    wait_for_label(&mut harness, "Einladung ungültig");
    wait_for_label(&mut harness, "Kein Zutritt");
    harness.get_by_label("Grund: Spam");
    harness.get_by_label("Nur die Moderatoren dieses Servers können die Sperre aufheben.");
    harness.get_by_label("12 Mitglieder");
    // The link stays in the text.
    harness.get_by_role_and_label(Role::Link, &format!("{}/invite/abc", api.origin));
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Beitreten");
    wait_for_path(&mut harness, &format!("/s/{HOME}"));
    assert!(api.saw("POST /invites/abc/join"));
}

/// A server that did not answer for the card (restarting, offline) is asked
/// again, and the card comes.
#[test]
fn a_card_that_failed_to_load_is_asked_for_again() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("links-invite-retry");
    let down = AtomicBool::new(true);
    let api = api_with(
        |origin| format!("{origin}/invite/abc"),
        move |method, path| match (method, path) {
            ("GET", "/invites/abc") if down.swap(false, Ordering::SeqCst) => {
                Some(Reply::error(503, "unavailable"))
            }
            ("GET", "/invites/abc") => Some(Reply::json(json!({
                "code": "abc",
                "server": {"id": HOME, "name": "Spieleabend", "icon_url": null, "member_count": 12},
                "expires_at": null,
                "member": false
            }))),
            _ => None,
        },
    );
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, gelabber_i18n::auth::invite_load_failed());
    wait_for_label(&mut harness, "Spieleabend");
}

/// GEL-153: where new members need approval the card leads to the link's
/// page, and says how the request stands once that changed.
#[test]
fn a_card_whose_link_needs_approval_leads_to_the_request() {
    let _config = TempConfig::new("links-invite-approval");
    let request = std::sync::Arc::new(parking_lot::Mutex::new(Value::Null));
    let held = request.clone();
    let api = api_with(
        |origin| format!("{origin}/invite/abc"),
        move |method, path| match (method, path) {
            ("GET", "/invites/abc") => Some(Reply::json(json!({
                "code": "abc",
                "server": {"id": HIDDEN, "name": "Keller", "icon_url": null, "member_count": 1},
                "expires_at": null, "member": false,
                "approval": {"request_prompt": null, "message_required": false,
                    "request": *held.lock(), "retry_at": null}
            }))),
            _ => None,
        },
    );
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Beitritt anfragen");
    *request.lock() = json!("pending");
    crate::screens::discover::requests_changed(&harness.ctx);
    wait_for_label(&mut harness, "Angefragt");
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Angefragt");
    wait_for_path(&mut harness, "/invite/abc");
    assert!(!api.saw("POST /invites/abc/join"));
}

/// A member's card opens the server instead.
#[test]
fn a_members_invite_card_opens_the_server() {
    let _config = TempConfig::new("links-invite-member");
    let api = api_with(
        |origin| format!("{origin}/invite/abc"),
        |method, path| match (method, path) {
            ("GET", "/invites/abc") => Some(Reply::json(json!({
                "code": "abc",
                "server": {"id": HOME, "name": "Wohnzimmer", "icon_url": null, "member_count": 1},
                "expires_at": null,
                "member": true
            }))),
            _ => None,
        },
    );
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Öffnen");
    harness.get_by_label("1 Mitglied");
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Öffnen");
    wait_for_path(&mut harness, &format!("/s/{HOME}"));
    assert!(!api.saw("POST /invites/abc/join"));
}

/// GEL-161: a long domain wraps under its checkbox instead of running out
/// of the dialog, and all of its label trusts it.
#[test]
fn a_long_domain_wraps_and_its_whole_label_trusts_it() {
    const DOMAIN: &str =
        "gelabber-login-check.a-very-long-subdomain-to-push-the-rest.evil-example.example";
    let _config = TempConfig::new("links-long-domain");
    let opened = Recording::start();
    let href = format!("https://{DOMAIN}/");
    let content = format!("Hier: {href}");
    let api = api_with(move |_| content.clone(), |_, _| None);
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, &href);
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Link, &href);
    wait_for_label(&mut harness, LEAVE);
    wait_until_idle(&mut harness);
    let label = format!("{DOMAIN} immer vertrauen");
    let check = harness.get_by_role_and_label(Role::CheckBox, &label).rect();
    // The label's second line, below the checkbox.
    press_at(
        &mut harness,
        egui::pos2(check.right() + 20.0, check.bottom() + 8.0),
    );
    click(&mut harness, "Link öffnen");
    wait_for(&mut harness, "the browser", |_| {
        opened.opened() == [href.as_str()]
    });
    assert_eq!(
        prefs::get(&harness.ctx).trusted_domains,
        [DOMAIN.to_owned()]
    );
}
