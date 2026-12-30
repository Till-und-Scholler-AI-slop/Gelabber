//! GEL-234: the ways to go live, to end it and to watch. The call bar drawn
//! against a hand-made call, and the channel list, its menu, the profile
//! and the line under the header in the running app against the stand-in API.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::accesskit::Role;
use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{Call, CallState, CallStatus, LiveSeat, MicStatus, Participant};
use serde_json::{Value, json};
use uuid::Uuid;

use super::drawn::{H, bar, focused, harness, in_sofa, offline, push_to_talk_key};
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_role, focused_label, launcher, lena,
    wait_for, wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::shell::overlays;
use crate::setup::Launcher;

pub(super) const GO_LIVE: &str = "Live gehen";
const END: &str = "Live beenden";
const REJOIN: &str = "Neu beitreten";
/// A line only the open Live menu has.
const IN_MENU: &str = "Text scharf halten";

/// Strg+Umschalt+L (⌘⇧L on a Mac) goes down, or comes up.
fn live_keys(h: &H, pressed: bool) {
    h.event(egui::Event::Key {
        key: Key::L,
        physical_key: Some(Key::L),
        pressed,
        repeat: false,
        modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
    });
}

fn press_live_keys(h: &mut H) {
    live_keys(h, true);
    h.run_steps(2);
    live_keys(h, false);
    h.run_steps(4);
}

fn bar_in(state: CallState) -> (H, Call) {
    let (client, call) = offline();
    call.set_state(state);
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(4);
    (h, call)
}

#[test]
fn the_shortcut_opens_the_live_menu_and_ends_the_live() {
    let (mut h, call) = bar_in(in_sofa(MicStatus::Live));
    live_keys(&h, true);
    h.run_steps(4);
    h.get_by_label(IN_MENU);
    assert_eq!(focused(&h).as_deref(), Some(GO_LIVE));
    assert_eq!(call.live_starts(), 0, "no picker before the menu's entry");

    let mut live = in_sofa(MicStatus::Live);
    live.live = true;
    call.set_state(live);
    h.run_steps(4);
    live_keys(&h, true);
    h.run_steps(4);
    assert_eq!(call.live_stops(), 0, "a held key counts once");
    live_keys(&h, false);
    h.run_steps(2);
    press_live_keys(&mut h);
    assert_eq!(call.live_stops(), 1);
    call.set_state(in_sofa(MicStatus::Live));
    h.run_steps(4);
    assert!(h.query_by_label(IN_MENU).is_none());
}

#[test]
fn outside_a_call_the_live_shortcut_does_nothing() {
    let (mut h, call) = bar_in(CallState::default());
    press_live_keys(&mut h);
    call.set_state(in_sofa(MicStatus::Live));
    h.run_steps(4);
    assert!(h.query_by_label(IN_MENU).is_none());
}

#[test]
fn the_call_shortcuts_work_from_a_text_field() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut text = String::new();
    let mut h = harness(client, call.clone(), move |ui, app| {
        let label = ui.label("Nachricht");
        ui.text_edit_singleline(&mut text)
            .labelled_by(label.id)
            .request_focus();
        bar(ui, app);
    });
    h.run_steps(4);
    press_live_keys(&mut h);
    h.get_by_label(IN_MENU);
}

/// A push-to-talk key on L talks, whatever else is held.
#[test]
fn a_push_to_talk_key_on_l_keeps_the_key() {
    let _config = TempConfig::new("live-shortcut-ptt");
    let (mut h, call) = bar_in(in_sofa(MicStatus::Live));
    push_to_talk_key(&h.ctx, &call, "KeyL", "L");
    h.run_steps(2);
    live_keys(&h, true);
    h.run_steps(4);
    assert!(call.push_to_talk_held());
    assert!(h.query_by_label(IN_MENU).is_none());
}

/// The stop button beside the own Live ends it with one press; a narrow bar
/// draws its icon alone and keeps its name.
#[test]
fn one_press_ends_the_own_live() {
    let mut state = in_sofa(MicStatus::Live);
    assert!(
        bar_in(state.clone()).0.query_by_label(END).is_none(),
        "only while live"
    );
    state.live = true;
    let (mut h, call) = bar_in(state);
    let (live, end) = (h.get_by_label(GO_LIVE).rect(), h.get_by_label(END).rect());
    assert_eq!(end.left() - live.right(), 2.0, "beside the Live button");
    let wide = end.width();
    h.get_by_label(END).click();
    h.run_steps(4);
    assert_eq!(call.live_stops(), 1);
    assert_eq!(focused(&h).as_deref(), Some(GO_LIVE));

    h.set_size(vec2(1000.0, 800.0));
    h.run_steps(4);
    assert!(h.get_by_label(END).rect().width() < wide);
}

/// The right to go live came after the seat: the menu says so before any
/// picker and offers the new seat, and nothing is renewed before its press.
#[test]
fn a_seat_older_than_the_right_is_renewed_from_the_menu() {
    let mut state = in_sofa(MicStatus::Live);
    state.live_seat = LiveSeat::Outdated;
    let (mut h, call) = bar_in(state);
    press_live_keys(&mut h);
    assert_eq!(call.with_state(|s| s.live_seat), LiveSeat::Outdated);
    assert_eq!(
        hint(&h).as_deref(),
        Some("Dein Recht, live zu gehen, gilt erst nach einem neuen Beitritt.")
    );
    entry(&h, GO_LIVE).click();
    h.run_steps(4);
    assert_eq!(call.live_starts(), 0);

    entry(&h, REJOIN).click();
    h.run_steps(4);
    assert_eq!(call.with_state(|s| s.live_seat), LiveSeat::Renewing);
    assert_eq!(hint(&h).as_deref(), Some("Du trittst gerade neu bei …"));
    assert_eq!(focused(&h).as_deref(), Some(GO_LIVE));
    assert!(h.query_by_label(REJOIN).is_none(), "not twice");
    entry(&h, GO_LIVE).click();
    h.run_steps(4);
    assert_eq!(call.live_starts(), 0);

    call.set_state(in_sofa(MicStatus::Live));
    h.run_steps(4);
    entry(&h, GO_LIVE).click();
    h.run_steps(4);
    assert_eq!(call.live_starts(), 1);
    assert!(h.query_by_label(IN_MENU).is_none());
}

fn entry<'h>(h: &'h H, label: &'h str) -> egui_kittest::Node<'h> {
    h.get_by_role_and_label(Role::MenuItem, label)
}

/// What the menu says under "Live gehen".
fn hint(h: &H) -> Option<String> {
    entry(h, GO_LIVE).accesskit_node().description()
}

/// The voice channel "Wohnzimmer" of the stand-in's server.
pub(super) const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
pub(super) const JONAS: &str = "00000000-0000-4000-8000-00000000007c";

pub(super) fn id(text: &str) -> Uuid {
    text.parse().expect("an id")
}

fn channel_page(channel: &str) -> String {
    format!("/s/{HOME}/c/{channel}")
}

/// [`workspace`] with Jonas in the server, for a member who may go live
/// while `may_go_live` says so, and join with `may_join`.
fn home(may_join: bool, may_go_live: Arc<AtomicBool>) -> FakeApi {
    home_with(may_join, may_go_live, |_, _| None)
}

/// [`home`], where `first` answers before it does.
pub(super) fn home_with(
    may_join: bool,
    may_go_live: Arc<AtomicBool>,
    first: impl Fn(&str, &str) -> Option<Reply> + Send + Sync + 'static,
) -> FakeApi {
    FakeApi::with_gateway(true, move |method, path, _| {
        if let Some(reply) = first(method, path) {
            return Some(reply);
        }
        if (method, path) == ("GET", "/auth/session") {
            return Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": env!("CARGO_PKG_VERSION")
            })));
        }
        let mut reply = workspace(method, path)?;
        let mut permissions = vec!["view_channels"];
        permissions.extend(may_join.then_some("join_voice"));
        permissions.extend(may_go_live.load(Ordering::SeqCst).then_some("go_live"));
        let servers = match &mut reply.body {
            Value::Array(list) => list.iter_mut().collect(),
            one => vec![one],
        };
        for server in servers {
            if server.get("permissions").is_some() {
                server["role"] = json!("member");
                server["permissions"] = json!(permissions);
            }
            if let Some(members) = server.get_mut("members").and_then(Value::as_array_mut) {
                let mut jonas = members[0].clone();
                jonas["user_id"] = json!(JONAS);
                jonas["name"] = json!("Jonas");
                jonas["username"] = json!("jonas");
                jonas["role"] = json!("member");
                members.push(jonas);
            }
        }
        Some(reply)
    })
}

/// The app on #allgemein, with `user` in Wohnzimmer, live or not. Its call counts
/// the joins and starts none (`Call::count_joins_only`).
pub(super) fn open(api: &FakeApi, user: &str, live: bool) -> (Harness<'static, Launcher>, Call) {
    let mut h = launcher(api, &channel_page(ALLGEMEIN));
    wait_for(&mut h, "the server and its subscription", |h| {
        h.query_by_label("musik").is_some() && api.gateway.subscribed(HOME, None)
    });
    let call = h.state_mut().app().expect("the app").call().clone();
    call.count_joins_only();
    seated(api, user, live);
    wait_for(&mut h, "who is there", |h| person_row(h).is_some());
    wait_until_idle(&mut h);
    (h, call)
}

pub(super) fn seated(api: &FakeApi, user: &str, live: bool) {
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": [
            {"u": user, "c": LOUNGE, "s": live},
        ]}));
}

/// Where Jonas's or Lena's row under the voice channel lies.
pub(super) fn person_row(h: &Harness<'_, Launcher>) -> Option<egui::Rect> {
    [JONAS, LENA].into_iter().find_map(|user| {
        h.ctx
            .read_response(egui::Id::unique(("voice-person", id(LOUNGE), id(user))))
            .map(|r| r.rect)
    })
}

pub(super) fn hover_person(h: &mut Harness<'_, Launcher>) {
    let at = person_row(h).expect("the row").center();
    h.hover_at(at);
    h.run_steps(3);
}

fn watch_buttons(h: &Harness<'_, Launcher>) -> usize {
    // The line under the header has one of its own.
    let row = person_row(h).expect("the row");
    h.query_all_by_role_and_label(Role::Button, "Zuschauen")
        .filter(|n| row.contains_rect(n.rect()))
        .count()
}

/// The channel list offers to watch who is live: on hover, and to the
/// keyboard. It joins muted, as every "Zuschauen" does.
#[test]
fn the_channel_list_offers_to_watch_who_is_live() {
    let _config = TempConfig::new("go-live-list");
    let api = home(true, Arc::new(AtomicBool::new(true)));
    let (mut h, call) = open(&api, JONAS, true);
    assert_eq!(watch_buttons(&h), 0, "out of sight at rest");
    hover_person(&mut h);
    assert_eq!(watch_buttons(&h), 1);
    h.hover_at(egui::pos2(900.0, 400.0));
    h.run_steps(3);
    assert_eq!(watch_buttons(&h), 0);

    let person = egui::Id::unique(("voice-person", id(LOUNGE), id(JONAS)));
    h.ctx.memory_mut(|m| m.request_focus(person));
    h.run_steps(3);
    assert_eq!(watch_buttons(&h), 1, "the row has the focus");
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert_eq!(focused_label(&h).as_deref(), Some("Zuschauen"));
    h.key_press(Key::Enter);
    wait_for_path(&mut h, &channel_page(LOUNGE));
    assert_eq!(call.join_attempts(), 1);
    assert_eq!(call.last_join(), Some((id(HOME), id(LOUNGE), true)));
}

#[test]
fn who_is_not_live_or_out_of_reach_has_nothing_to_watch() {
    for (live, may_join, case) in [
        (false, true, "in the channel without a Live"),
        (true, false, "without the right to join"),
    ] {
        let _config = TempConfig::new("go-live-list-none");
        let api = home(may_join, Arc::new(AtomicBool::new(true)));
        let (mut h, _call) = open(&api, JONAS, live);
        hover_person(&mut h);
        assert_eq!(watch_buttons(&h), 0, "{case}");
        let at = person_row(&h).expect("the row").center();
        secondary_click(&mut h, at);
        let place = if live {
            "Live in Wohnzimmer"
        } else {
            "In Wohnzimmer"
        };
        wait_for(&mut h, "the profile", |h| {
            h.query_by_role_and_label(Role::Link, place).is_some()
        });
        assert!(
            h.query_by_role_and_label(Role::MenuItem, "Zuschauen")
                .is_none()
        );
    }
}

pub(super) fn secondary_click(h: &mut Harness<'_, Launcher>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(2);
    }
}

#[test]
fn the_menu_of_who_is_live_watches_or_opens_the_profile() {
    let _config = TempConfig::new("go-live-menu");
    let api = home(true, Arc::new(AtomicBool::new(true)));
    let (mut h, call) = open(&api, JONAS, true);
    let at = person_row(&h).expect("the row").center();
    secondary_click(&mut h, at);
    // Not in Jonas's call: his profile has no volume (GEL-275).
    click_role(&mut h, Role::MenuItem, "Profil");
    wait_for_label(&mut h, "Live in Wohnzimmer");
    h.key_press(Key::Escape);
    wait_for(&mut h, "the profile closed", |h| {
        h.query_by_label("Live in Wohnzimmer").is_none()
    });

    secondary_click(&mut h, at);
    click_role(&mut h, Role::MenuItem, "Zuschauen");
    wait_for_path(&mut h, &channel_page(LOUNGE));
    assert_eq!(call.last_join(), Some((id(HOME), id(LOUNGE), true)));

    h.state_mut()
        .app()
        .expect("the app")
        .navigate(&channel_page(MUSIK));
    wait_until_idle(&mut h);
    let at = person_row(&h).expect("the row").center();
    secondary_click(&mut h, at);
    wait_for(&mut h, "the menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Zuschauen")
            .is_some()
    });
    seated(&api, JONAS, false);
    wait_for(&mut h, "the menu closed", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Zuschauen")
            .is_none()
    });
}

/// The profile says where its person is live and takes there.
#[test]
fn the_profile_of_who_is_live_offers_to_watch() {
    let _config = TempConfig::new("go-live-profile");
    let api = home(true, Arc::new(AtomicBool::new(true)));
    let (mut h, call) = open(&api, JONAS, true);
    overlays::open_member(&h.ctx.clone(), id(HOME), id(JONAS));
    wait_for_label(&mut h, "Live in Wohnzimmer");
    wait_until_idle(&mut h);
    let place = h
        .get_by_role_and_label(Role::Link, "Live in Wohnzimmer")
        .rect();
    let button = h
        .query_all_by_role_and_label(Role::Button, "Zuschauen")
        .map(|n| n.rect())
        .find(|r| (r.center().y - place.center().y).abs() < 2.0)
        .expect("beside the channel");
    assert!(button.left() >= place.right() + 16.0);
    crate::app::testkit::press_at(&mut h, button.center());
    wait_for_path(&mut h, &channel_page(LOUNGE));
    assert_eq!(call.last_join(), Some((id(HOME), id(LOUNGE), true)));
    wait_for(&mut h, "the profile closed", |h| {
        h.query_by_label("Live in Wohnzimmer").is_none()
    });
}

/// The line of the own Live leads back to the call from another page.
#[test]
fn the_line_of_the_own_live_opens_the_call() {
    let _config = TempConfig::new("go-live-pill");
    let api = home(true, Arc::new(AtomicBool::new(true)));
    let (mut h, call) = open(&api, LENA, true);
    call.set_state(in_lounge(true));
    click(&mut h, "Zum Live");
    wait_for_path(&mut h, &channel_page(LOUNGE));
    wait_for(&mut h, "no way to where one is", |h| {
        h.query_by_label("Zum Live").is_none()
    });
    assert_eq!(call.join_attempts(), 0);
}

/// The button that ends the Live takes no room from the others: in a narrow
/// window the connection's words give way, not the microphone.
#[test]
fn the_bar_while_live_fits_a_narrow_window() {
    let _config = TempConfig::new("go-live-narrow");
    let api = home(true, Arc::new(AtomicBool::new(true)));
    let (mut h, call) = open(&api, LENA, true);
    call.set_state(in_lounge(true));
    for width in [1280.0, 1024.0, 820.0] {
        h.set_size(vec2(width, 700.0));
        h.run_steps(4);
        let people = h.get_by_label_contains("Im Anruf").rect();
        let controls = ["Stummschalten", "Taubschalten", GO_LIVE, END, "Verlassen"]
            .map(|label| h.get_by_label(label).rect());
        assert!(people.right() <= controls[0].left(), "{width}: {people:?}");
        for pair in controls.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{width}: {pair:?}");
        }
    }
}

pub(super) fn in_lounge(live: bool) -> CallState {
    CallState {
        status: CallStatus::Connected,
        server: Some(id(HOME)),
        channel: Some(id(LOUNGE)),
        live,
        participants: vec![Participant {
            user: id(LENA),
            me: true,
            ..Participant::default()
        }],
        ..CallState::default()
    }
}

/// The server's list decides: without the right the menu names the reason;
/// given back, the seat is still the old one and "Neu beitreten" appears.
#[test]
fn the_right_to_go_live_given_back_needs_a_new_seat() {
    let _config = TempConfig::new("go-live-right");
    let may = Arc::new(AtomicBool::new(true));
    let api = home(true, may.clone());
    let (mut h, call) = open(&api, JONAS, true);
    let client = call.client().clone();
    call.set_state(in_lounge(false));
    click(&mut h, GO_LIVE);
    let says = |h: &mut Harness<'_, Launcher>, why: &str| {
        wait_for(h, why, |h| {
            h.query_by_role_and_label(Role::MenuItem, GO_LIVE)
                .is_some_and(|n| n.accesskit_node().description().as_deref() == Some(why))
        });
    };
    says(&mut h, "Sehen alle im Sprachkanal");
    assert!(h.query_by_label(REJOIN).is_none());

    may.store(false, Ordering::SeqCst);
    client.refresh_server(id(HOME));
    says(&mut h, "In diesem Server darfst du nicht live gehen.");
    assert!(h.query_by_label(REJOIN).is_none(), "nothing to gain by it");

    may.store(true, Ordering::SeqCst);
    client.refresh_server(id(HOME));
    says(
        &mut h,
        "Dein Recht, live zu gehen, gilt erst nach einem neuen Beitritt.",
    );
    h.get_by_role_and_label(Role::MenuItem, REJOIN);
    assert_eq!(call.with_state(|s| s.live_seat), LiveSeat::Outdated);
}
