//! Ways to an invite and to Entdecken (GEL-119): "Server beitreten", the
//! welcome page and the quick switcher.

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use super::state;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click_role, launcher, wait_for, wait_for_label, wait_for_path,
    wait_for_text, wait_until_idle, workspace,
};
use crate::platform::open_testing::Recording;
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{painted, wait_for_painted};

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

const CODE: &str = "k7xm2pqrstuv";
const FIELD: &str = "Einladungslink oder Code";
const DISCOVER: &str = "Server entdecken";

/// Nobody's workspace, with the directory answering `enabled`, or failing.
fn without_servers(directory: Option<bool>) -> FakeApi {
    FakeApi::start(true, move |method, path, _| {
        ((method, path) == ("GET", "/directory")).then(|| match directory {
            Some(on) => Reply::json(json!({"enabled": on, "languages": [], "topics": []})),
            None => Reply::error(500, "internal"),
        })
    })
}

fn type_into(h: &mut Harness, field: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, field).focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, field)
        .type_text(text);
    h.run_steps(2);
}

fn own_link(h: &mut Harness, code: &str) -> String {
    let app = h.state_mut().app().expect("the app");
    app.client().http().invite_link(code)
}

/// No link to Entdecken while the directory is off or its check failed.
#[test]
fn without_a_directory_nothing_links_to_it() {
    let _config = TempConfig::new("join-no-directory");
    for directory in [Some(false), None] {
        let api = without_servers(directory);
        let mut h = launcher(&api, "/");
        wait_for(&mut h, "the check", |_| api.saw("GET /directory"));
        wait_until_idle(&mut h);
        h.get_by_role_and_label(Role::Link, "Ich habe eine Einladung");
        assert!(h.query_by_label(DISCOVER).is_none(), "{directory:?}");
        super::join::open(&h.ctx.clone());
        wait_until_idle(&mut h);
        h.get_by_role_and_label(Role::TextInput, FIELD);
        assert!(h.query_by_label(DISCOVER).is_none(), "{directory:?}");
    }
}

#[test]
fn the_welcome_and_the_join_step_link_to_the_directory() {
    let _config = TempConfig::new("join-directory");
    let api = without_servers(Some(true));
    let mut h = launcher(&api, "/");
    click_role(&mut h, Role::Link, DISCOVER);
    wait_for_path(&mut h, "/discover");

    super::join::open(&h.ctx.clone());
    wait_until_idle(&mut h);
    click_role(&mut h, Role::Link, DISCOVER);
    wait_until_idle(&mut h);
    assert!(state::with(&h.ctx, |s| s.dialog.is_none()));
}

/// Creating and joining lead back to the choice between them, and out.
#[test]
fn back_leads_to_the_ways_to_a_server_and_cancel_closes() {
    let _config = TempConfig::new("join-back");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = launcher(&api, "/");
    wait_until_idle(&mut h);
    super::new_server::open_add(&h.ctx.clone());
    for way in ["Server beitreten", "Server erstellen"] {
        wait_for_label(&mut h, way);
        click_role(&mut h, Role::Button, way);
        wait_for_label(&mut h, "Zurück");
        click_role(&mut h, Role::Button, "Zurück");
        wait_until_idle(&mut h);
    }
    click_role(&mut h, Role::Button, "Server beitreten");
    wait_for_label(&mut h, "Abbrechen");
    click_role(&mut h, Role::Button, "Abbrechen");
    wait_until_idle(&mut h);
    assert!(state::with(&h.ctx, |s| s.dialog.is_none()));
}

/// Another instance's invite opens in the browser, only on a click.
#[test]
fn the_join_step_opens_a_foreign_invite_in_the_browser() {
    let _config = TempConfig::new("join-foreign");
    let browser = Recording::start();
    let api = without_servers(Some(false));
    let mut h = launcher(&api, "/");
    wait_until_idle(&mut h);
    super::join::open(&h.ctx.clone());
    wait_until_idle(&mut h);
    type_into(
        &mut h,
        FIELD,
        &format!("https://other.example/invite/{CODE}?a=b"),
    );
    let open = "other.example im Browser öffnen";
    assert!(h.query_by_label(open).is_none());
    click_role(&mut h, Role::Button, "Beitreten");
    wait_for_label(&mut h, open);
    assert!(browser.opened().is_empty());
    click_role(&mut h, Role::Button, open);
    assert_eq!(
        browser.opened(),
        [format!("https://other.example/invite/{CODE}")]
    );
}

/// A template link goes in the same field (GEL-142).
#[test]
fn the_join_step_opens_a_template_link() {
    let _config = TempConfig::new("join-template");
    let api = without_servers(Some(false));
    let mut h = launcher(&api, "/");
    wait_until_idle(&mut h);
    super::join::open(&h.ctx.clone());
    wait_until_idle(&mut h);
    let link = own_link(&mut h, CODE).replace("/invite/", "/template/");
    type_into(&mut h, FIELD, &link);
    click_role(&mut h, Role::Button, "Weiter");
    wait_for_path(&mut h, &format!("/template/{CODE}"));
}

/// The app at Wohnzimmer with `text` in the quick switcher.
fn switching(api: &FakeApi, text: impl FnOnce(&mut Harness) -> String) -> Harness {
    let mut h = launcher(api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    super::overlays::open_switcher(&h.ctx.clone());
    wait_until_idle(&mut h);
    let text = text(&mut h);
    type_into(
        &mut h,
        "Server, Kanal, Person oder Einstellung suchen",
        &text,
    );
    h
}

#[test]
fn the_switcher_opens_an_invite_where_the_user_is() {
    let _config = TempConfig::new("switcher-invite");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = switching(&api, |h| own_link(h, CODE));
    wait_for_label(&mut h, "Einladung öffnen");
    // Nothing is asked of the server before it is chosen.
    assert!(!api.asked_starting("GET /api/invites/"));
    h.key_press(Key::Enter);
    wait_for(&mut h, "the invite", |_| {
        api.saw(&format!("GET /invites/{CODE}"))
    });
    h.get_by_role_and_label(Role::TextInput, FIELD);
    let path = h.state_mut().app().expect("the app").nav().route().path();
    assert_eq!(path, format!("/s/{HOME}"));
    assert!(!api.asked_starting("POST /api/invites/"));
}

#[test]
fn the_switcher_opens_the_page_of_a_template() {
    let _config = TempConfig::new("switcher-template");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = switching(&api, |_| format!("/template/{CODE}"));
    wait_for_label(&mut h, "Vorlage öffnen");
    h.key_press(Key::Enter);
    wait_for_path(&mut h, &format!("/template/{CODE}"));
}

#[test]
fn the_switcher_opens_a_foreign_invite_in_the_browser() {
    let _config = TempConfig::new("switcher-foreign-invite");
    let browser = Recording::start();
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let url = format!("https://other.example/invite/{CODE}");
    let mut h = switching(&api, |_| url.clone());
    wait_for_label(&mut h, "other.example im Browser öffnen");
    assert!(browser.opened().is_empty());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(browser.opened(), [url]);
}

const SERVER: &str = "00000000-0000-4000-8000-0000000000e1";

/// An instance whose invite [`CODE`] answers `preview`, and joining `join`.
fn invite(
    preview: impl Fn() -> Reply + Send + Sync + 'static,
    join: impl Fn() -> Reply + Send + Sync + 'static,
) -> FakeApi {
    FakeApi::start(true, move |method, at, _| match (method, at) {
        ("GET", "/invites/k7xm2pqrstuv") => Some(preview()),
        ("POST", "/invites/k7xm2pqrstuv/join") => Some(join()),
        _ => workspace(method, at),
    })
}

fn game_night() -> Reply {
    Reply::json(json!({
        "code": CODE,
        "server": {"id": SERVER, "name": "Spieleabend", "member_count": 3,
                   "description": "Jeden Freitag um acht."},
        "expires_at": null,
        "member": false,
    }))
}

/// Someone at Wohnzimmer who opens an invite link.
fn invited(api: &FakeApi) -> Harness {
    let mut h = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut h, "musik");
    let app = h.state_mut().app().expect("the app");
    app.navigate(&format!("/invite/{CODE}"));
    h.run_steps(2);
    h
}

/// A link opened in the app shows its server over the page the user is on
/// and joins it with one click; the server's picture then travels from the
/// dialog to its place on the rail.
#[test]
fn an_invite_is_joined_without_leaving_the_page() {
    let _config = TempConfig::new("join-here");
    let joined = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let now = joined.clone();
    let made = || {
        let mut detail = workspace("GET", &format!("/servers/{HOME}")).unwrap().body;
        detail["id"] = json!(SERVER);
        detail["name"] = json!("Spieleabend");
        detail
    };
    let api = FakeApi::start(true, move |method, at, _| match (method, at) {
        ("GET", "/invites/k7xm2pqrstuv") => Some(game_night()),
        ("POST", "/invites/k7xm2pqrstuv/join") => {
            now.store(true, std::sync::atomic::Ordering::SeqCst);
            Some(Reply::json(made()))
        }
        ("GET", at) if at == format!("/servers/{SERVER}") => Some(Reply::json(made())),
        ("GET", "/servers") if now.load(std::sync::atomic::Ordering::SeqCst) => {
            let mut list = workspace("GET", "/servers").unwrap().body;
            list.as_array_mut().unwrap().push(made());
            Some(Reply::json(list))
        }
        _ => workspace(method, at),
    });
    let mut h = invited(&api);
    for line in ["Spieleabend", "Jeden Freitag um acht.", "3 Mitglieder"] {
        wait_for_label(&mut h, line);
    }
    let path = h.state_mut().app().expect("the app").nav().route().path();
    assert_eq!(
        path,
        format!("/s/{HOME}/c/{ALLGEMEIN}"),
        "the page under it stays"
    );
    assert!(!joined.load(std::sync::atomic::Ordering::SeqCst));
    wait_until_idle(&mut h);
    click_role(&mut h, Role::Button, "Beitreten");
    wait_for_path(&mut h, &format!("/s/{SERVER}"));
    assert!(state::with(&h.ctx, |s| s.dialog.is_none()));
}

/// A dead link says so at the field, which takes the next one; nothing
/// offers to try the same again.
#[test]
fn a_dead_link_says_so_at_the_field() {
    for (status, code, said) in [
        (404, "not_found", "Dieser Link gilt nicht mehr."),
        (
            410,
            "invite_invalid",
            "Diese Einladung ist abgelaufen oder aufgebraucht.",
        ),
        (
            403,
            "server_blocked",
            "Dieser Server wurde vom Betreiber gesperrt.",
        ),
    ] {
        let _config = TempConfig::new(&format!("join-dead-{code}"));
        let api = invite(
            move || Reply::error(status, code),
            move || Reply::error(status, code),
        );
        let mut h = invited(&api);
        wait_for_painted(&mut h, said);
        assert!(h.query_by_label("Erneut versuchen").is_none(), "{code}");
        h.get_by_role_and_label(Role::TextInput, FIELD);
    }
}

/// The block lands between the preview and the join.
#[test]
fn a_server_blocked_meanwhile_is_a_dead_link() {
    let _config = TempConfig::new("join-blocked-meanwhile");
    let api = invite(game_night, || Reply::error(403, "server_blocked"));
    let mut h = invited(&api);
    wait_for_label(&mut h, "Spieleabend");
    wait_until_idle(&mut h);
    click_role(&mut h, Role::Button, "Beitreten");
    wait_for_painted(&mut h, "Dieser Server wurde vom Betreiber gesperrt.");
    wait_for(&mut h, "the server to fold away", |h| {
        h.query_by_label("Spieleabend").is_none()
    });
}

/// GEL-157: a server that pauses joins says so, and "Erneut versuchen"
/// stays: the pause ends.
#[test]
fn a_paused_server_says_it_takes_no_one_now() {
    let _config = TempConfig::new("join-paused");
    let answer = || Reply::error(403, "joins_paused");
    let api = invite(answer, answer);
    let mut h = invited(&api);
    wait_for_painted(
        &mut h,
        "Dieser Server nimmt gerade keine neuen Mitglieder auf.",
    );
    h.get_by_role_and_label(Role::Button, "Erneut versuchen");
}

/// A banned account sees why, when the ban has a reason, and that only
/// the server's moderators can lift it (GEL-118).
#[test]
fn a_banned_account_sees_the_reason_and_who_can_lift_the_ban() {
    for reason in [Some("Spam im Chat"), None] {
        let _config = TempConfig::new("join-banned");
        let answer = move || {
            let mut body = json!({"error": "banned", "message": "banned"});
            if let Some(reason) = reason {
                body["reason"] = reason.into();
            }
            Reply::status(403, body)
        };
        let api = invite(answer, answer);
        let mut h = invited(&api);
        wait_for_painted(&mut h, "Nur Moderatoren können dich entsperren.");
        assert!(painted(&h, "Du bist auf diesem Server gesperrt."));
        assert_eq!(painted(&h, "Grund: Spam im Chat"), reason.is_some());
        assert_eq!(painted(&h, "Grund:"), reason.is_some());
    }
}

/// GEL-153: a link into a server that approves new members leads to a
/// request with the server's question, which can be withdrawn; a decline
/// says when to ask again, and an acceptance leads to the server.
#[test]
fn an_invite_that_needs_approval_sends_a_request() {
    const ASK: &str = "Beitritt anfragen";
    const QUESTION: &str = "Woher kennst du uns?";
    let _config = TempConfig::new("join-approval");
    let state = std::sync::Arc::new(parking_lot::Mutex::new((Value::Null, false)));
    let sent = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let (held, log) = (state.clone(), sent.clone());
    let api = FakeApi::start(true, move |method, at, body| {
        let mut held = held.lock();
        match (method, at) {
            ("GET", "/invites/k7xm2pqrstuv") => {
                let approval = json!({"request_prompt": QUESTION, "message_required": true,
                    "request": held.0, "retry_at": "2026-12-29T12:00:00Z"});
                Some(Reply::json(json!({
                    "code": "k7xm2pqrstuv",
                    "server": {"id": SERVER, "name": "Spieleabend", "member_count": 3},
                    "expires_at": null, "member": held.1,
                    "approval": if held.1 { Value::Null } else { approval },
                })))
            }
            ("POST", "/invites/k7xm2pqrstuv/request") => {
                log.lock().push(body.to_owned());
                held.0 = json!("pending");
                Some(Reply::status(201, json!({"request": "pending"})))
            }
            ("DELETE", at) if at == format!("/users/me/join-requests/{SERVER}") => {
                held.0 = Value::Null;
                Some(Reply::status(204, Value::Null))
            }
            _ => workspace(method, at),
        }
    });
    let mut h = invited(&api);
    wait_for_label(&mut h, ASK);
    assert!(h.query_by_label("Beitreten").is_none());
    // The question wants an answer.
    click_role(&mut h, Role::Button, ASK);
    h.run_steps(2);
    assert!(sent.lock().is_empty());
    type_into(&mut h, QUESTION, " Von Mia. ");
    click_role(&mut h, Role::Button, ASK);
    wait_for_label(&mut h, "Deine Anfrage wartet auf eine Antwort.");
    assert_eq!(*sent.lock(), [r#"{"message":"Von Mia."}"#]);
    assert!(!api.saw("POST /invites/k7xm2pqrstuv/join"));

    click_role(&mut h, Role::Button, "Anfrage zurückziehen");
    wait_for_label(&mut h, ASK);

    // What the gateway's `jd` and `jn` do.
    state.lock().0 = json!("declined");
    crate::screens::discover::requests_changed(&h.ctx);
    wait_for_text(&mut h, "Nicht angenommen. Du kannst ab dem 29.");
    assert!(h.query_by_label(ASK).is_none());
    state.lock().1 = true;
    crate::screens::discover::requests_changed(&h.ctx);
    wait_for_label(&mut h, "Zum Server");
}

/// GEL-153: the approval was switched on after the preview.
#[test]
fn a_join_that_needs_approval_by_now_turns_into_a_request() {
    let _config = TempConfig::new("join-approval-since");
    let on = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (now, set) = (on.clone(), on);
    let api = invite(
        move || {
            let on = now.load(std::sync::atomic::Ordering::SeqCst);
            let approval = json!({"request_prompt": null, "message_required": false,
                "request": null, "retry_at": null});
            Reply::json(json!({
                "code": "k7xm2pqrstuv",
                "server": {"id": SERVER, "name": "Spieleabend", "member_count": 3},
                "expires_at": null,
                "member": false,
                "approval": on.then_some(approval),
            }))
        },
        move || {
            set.store(true, std::sync::atomic::Ordering::SeqCst);
            Reply::error(409, "join_request_required")
        },
    );
    let mut h = invited(&api);
    wait_for_label(&mut h, "Beitreten");
    click_role(&mut h, Role::Button, "Beitreten");
    wait_for_label(&mut h, "Beitritt anfragen");
}

/// In the smallest window the field, the server and the button are inside
/// it.
#[test]
fn a_narrow_window_holds_the_whole_invite() {
    let _config = TempConfig::new("join-narrow");
    let api = invite(game_night, game_night);
    let mut h = invited(&api);
    h.set_size(egui::vec2(480.0, 360.0));
    wait_for_label(&mut h, "Spieleabend");
    wait_until_idle(&mut h);
    let page = h.ctx.content_rect();
    for at in [
        h.get_by_role_and_label(Role::TextInput, FIELD).rect(),
        h.get_by_label("Spieleabend").rect(),
        h.get_by_role_and_label(Role::Button, "Beitreten").rect(),
    ] {
        assert!(page.contains_rect(at), "{at:?}");
    }
}
