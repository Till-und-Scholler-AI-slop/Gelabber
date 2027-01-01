//! A DM's history start (GEL-289): how the user stands to the other
//! person with the fitting buttons, since when they are friends and the
//! anniversary, and "👋 Winken" in a conversation without a message.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{Local, Months, Utc};
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, LENA, Reply, click_role, launcher, press_at, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::shell::overlays::person_card;
use crate::setup::Launcher;

const DM: &str = "00000000-0000-4000-8000-0000000000d1";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";

fn jonas() -> Value {
    json!({"id": JONAS, "name": "Jonas", "username": "jonas", "avatar_url": null})
}

/// The DM with Jonas, with the fields of `more` (`blocked`, `request`).
fn dm(more: Value) -> Value {
    let mut dm = json!({
        "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
        "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null}
    });
    if let (Some(dm), Some(more)) = (dm.as_object_mut(), more.as_object()) {
        dm.extend(more.clone());
    }
    dm
}

/// The friend list with Jonas in `place` (`friends`, `incoming`,
/// `outgoing`) as `entry`, or without him.
fn friends(place: Option<(&str, Value)>) -> Value {
    let mut list = json!({"friends": [], "incoming": [], "outgoing": []});
    if let Some((place, entry)) = place {
        list[place] = json!([entry]);
    }
    list
}

/// The DM's messages the stand-in holds: those sent.
type Kept = Arc<Mutex<Vec<Value>>>;

/// The stand-in API: the DM `dm`, no blocks, the friend list `friends`
/// answers; a message sent to the DM joins `kept`.
fn api(
    dm: Value,
    kept: &Kept,
    friends: impl Fn() -> Value + Send + Sync + 'static,
    more: impl Fn(&str, &str) -> Option<Reply> + Send + Sync + 'static,
) -> FakeApi {
    let kept = kept.clone();
    FakeApi::start(true, move |method, path, body| {
        if let Some(reply) = more(method, path) {
            return Some(reply);
        }
        match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([dm]))),
            ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm.clone())),
            ("GET", "/users/me/blocks") => Some(Reply::json(json!([]))),
            ("GET", "/friends") => Some(Reply::json(friends())),
            ("GET", p) if p == format!("/channels/{DM}/messages") => {
                let messages = kept.lock().clone();
                Some(Reply::json(
                    json!({"messages": messages, "has_more": false}),
                ))
            }
            ("POST", p) if p == format!("/channels/{DM}/messages") => {
                let body: Value = serde_json::from_str(body).ok()?;
                let message = json!({
                    "id": format!("00000000-0000-4000-8000-0000000002{:02}", kept.lock().len()),
                    "channel_id": DM,
                    "author": {"id": LENA, "name": "Lena", "avatar_url": null},
                    "content": body["content"],
                    "created_at": Utc::now().to_rfc3339(),
                    "edited_at": null,
                    "revision": 1,
                    "created_order": kept.lock().len() + 1,
                    "nonce": body["nonce"],
                });
                kept.lock().push(message.clone());
                Some(Reply::json(message))
            }
            _ => workspace(method, path),
        }
    })
}

fn no_more(_: &str, _: &str) -> Option<Reply> {
    None
}

/// A button labelled `label` shows (a request's bar may show one too).
fn button(h: &egui_kittest::Harness<'_, Launcher>, label: &str) -> bool {
    h.query_all_by_role_and_label(Role::Button, label)
        .next()
        .is_some()
}

const WAVE: &str = "👋 Winken";

/// Jonas asks to be friends; accepted, the start says since when, and on
/// the day the friendship turns four, that too. "Profil" opens his profile.
#[test]
fn an_accepted_request_says_since_when_and_the_anniversary() {
    let _config = TempConfig::new("dm-start-friends");
    let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    // Four years ago today at noon here: a 29 February has one, too.
    let day = Local::now().date_naive() - Months::new(48);
    let since = day
        .and_hms_opt(12, 0, 0)
        .and_then(|t| t.and_local_timezone(Local).single())
        .expect("noon here")
        .with_timezone(&Utc);
    let accepted = Arc::new(AtomicBool::new(false));
    let list = {
        let accepted = accepted.clone();
        move || {
            if accepted.load(Ordering::SeqCst) {
                friends(Some(("friends", json!({"user": jonas(), "since": since}))))
            } else {
                friends(Some((
                    "incoming",
                    json!({"user": jonas(), "created_at": "2026-12-01T00:00:00Z"}),
                )))
            }
        }
    };
    let accept = {
        let accepted = accepted.clone();
        move |method: &str, path: &str| {
            let hit = method == "POST" && path == format!("/friends/requests/{JONAS}/accept");
            hit.then(|| {
                accepted.store(true, Ordering::SeqCst);
                Reply::status(204, Value::Null)
            })
        }
    };
    let kept = Kept::default();
    let api = api(dm(json!({})), &kept, list, accept);
    let mut h = launcher(&api, &format!("/d/{DM}"));
    wait_for_label(&mut h, "Jonas möchte mit dir befreundet sein.");
    for label in ["Annehmen", "Ablehnen", "Profil", "Blockieren", WAVE] {
        assert!(button(&h, label), "{label}");
    }
    click_role(&mut h, Role::Button, "Annehmen");
    let date = gelabber_i18n::intl::format_date(
        &super::calendar::date_fields(day),
        gelabber_i18n::intl::DateStyle::Long,
    );
    wait_for_label(&mut h, &format!("Ihr seid seit {date} befreundet."));
    assert!(api.saw(&format!("POST /friends/requests/{JONAS}/accept")));
    h.get_by_label("Heute vor 4 Jahren habt ihr euch angefreundet.");
    assert!(
        h.query_by_label("Jonas möchte mit dir befreundet sein.")
            .is_none()
    );
    assert!(!button(&h, "Annehmen") && !button(&h, "Ablehnen"));
    assert!(button(&h, "Blockieren"));
    // "Profil": the card, which can end the friendship.
    click_role(&mut h, Role::Button, "Profil");
    wait_for(&mut h, "the card", |h| {
        h.query_by_role_and_label(Role::Heading, "Profil von Jonas")
            .is_some()
    });
    person_card::testing::more(&mut h);
    let offered = person_card::testing::entries(&h);
    assert!(
        offered.iter().any(|e| e == "Freund entfernen"),
        "{offered:?}"
    );
}

/// An empty conversation offers "👋 Winken": a double click sends one
/// "👋", and the button goes with it.
#[test]
fn a_double_click_on_wave_sends_one_wave() {
    let _config = TempConfig::new("dm-start-wave");
    let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let kept = Kept::default();
    let api = api(dm(json!({})), &kept, || friends(None), no_more);
    let mut h = launcher(&api, &format!("/d/{DM}"));
    wait_for(&mut h, "the greeting", |h| button(h, WAVE));
    // No friendship yet, once the friend list is there (`Relation::Unknown`
    // before it, which may come after the DM's empty history).
    wait_for(&mut h, "the relation", |h| button(h, "Freund hinzufügen"));
    wait_until_idle(&mut h);
    let at = h.get_by_role_and_label(Role::Button, WAVE).rect().center();
    press_at(&mut h, at);
    press_at(&mut h, at);
    wait_for(&mut h, "the greeting to go", |h| !button(h, WAVE));
    wait_until_idle(&mut h);
    let sent: Vec<Value> = kept.lock().iter().map(|m| m["content"].clone()).collect();
    assert_eq!(sent, [json!("👋")]);
    assert!(!button(&h, WAVE), "a message is there");
}

/// The start of a DM where the user may not write: no "👋 Winken".
fn shows_no_wave(name: &str, dm: Value, list: Value, line: &str, buttons: &[&str]) {
    let _config = TempConfig::new(name);
    let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let kept = Kept::default();
    let api = api(dm, &kept, move || list.clone(), no_more);
    let mut h = launcher(&api, &format!("/d/{DM}"));
    wait_for_label(&mut h, line);
    wait_until_idle(&mut h);
    for label in buttons {
        assert!(button(&h, label), "{name}: {label}");
    }
    assert!(!button(&h, WAVE), "{name}: no greeting");
}

#[test]
fn no_wave_where_the_user_may_not_write() {
    // Blocked: the unblock button, no friendship action.
    shows_no_wave(
        "dm-start-blocked",
        dm(json!({"blocked": true})),
        friends(None),
        "Du hast Jonas blockiert.",
        &["Profil", "Blockierung aufheben"],
    );
    // His message request waits for an answer.
    shows_no_wave(
        "dm-start-incoming-request",
        dm(json!({"request": {"incoming": true}})),
        friends(Some((
            "incoming",
            json!({"user": jonas(), "created_at": "2026-12-01T00:00:00Z"}),
        ))),
        "Jonas möchte dir schreiben.",
        &["Profil"],
    );
    // The user's request has no message left.
    shows_no_wave(
        "dm-start-request-used-up",
        dm(json!({"request": {"incoming": false, "remaining": 0}})),
        friends(Some((
            "outgoing",
            json!({"user": jonas(), "created_at": "2026-12-01T00:00:00Z"}),
        ))),
        "Anfrage gesendet.",
        &["Zurückziehen", "Profil", "Blockieren"],
    );
}
