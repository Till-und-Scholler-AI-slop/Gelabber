//! The whiteboard in the running app against the stand-in API.

use std::sync::Arc;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{CallState, CallStatus, Participant};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, LENA, Reply, click, click_role, focused_label, launcher, wait_for,
    wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const EMPTY: &str = "Whiteboard, 0 Elemente";

type Writes = Arc<Mutex<Vec<(String, Value)>>>;

/// Wohnzimmer with Lena, who may do `permissions`, and Jonas; its whiteboard
/// is empty and holds `limit` elements. With it what the app wrote on the
/// board: the method and the shape.
fn home(permissions: &'static [&str], limit: usize) -> (FakeApi, Writes) {
    home_with(permissions, limit, false)
}

/// The same, with rules that Lena has still to accept (`needs_rules`).
fn home_with(permissions: &'static [&str], limit: usize, needs_rules: bool) -> (FakeApi, Writes) {
    let writes = Writes::default();
    let log = writes.clone();
    let revision = Mutex::new(0);
    let api = FakeApi::with_gateway(true, move |method, path, body| {
        let board = format!("/servers/{HOME}/whiteboard");
        if let Some(rest) = path.strip_prefix(&board) {
            if method == "GET" {
                return Some(Reply::json(json!({
                    "revision": 0, "floor": 0, "more": false, "limit": limit,
                    "elements": [], "removed": []
                })));
            }
            let shape: Value = serde_json::from_str(body).unwrap_or_default();
            log.lock().push((method.to_owned(), shape.clone()));
            if method == "DELETE" {
                return Some(Reply::status(204, Value::Null));
            }
            *revision.lock() += 1;
            let mut element = shape;
            element["id"] = json!(rest.rsplit('/').next());
            element["author_id"] = json!(LENA);
            element["z"] = json!(1);
            element["revision"] = json!(*revision.lock());
            return Some(Reply::json(element));
        }
        let mut reply = workspace(method, path)?;
        let server = match path {
            "/servers" => &mut reply.body[0],
            _ => &mut reply.body,
        };
        if server["id"] == HOME {
            server["permissions"] = json!(permissions);
            server["needs_rules"] = json!(needs_rules);
        }
        if let Some(members) = server["members"].as_array_mut() {
            let mut member = members[0].clone();
            member["user_id"] = json!(JONAS);
            member["name"] = json!("Jonas");
            members.push(member);
        }
        Some(reply)
    });
    (api, writes)
}

const OWNER: &[&str] = &["manage_server", "send_messages", "join_voice"];

fn path() -> String {
    format!("/s/{HOME}/whiteboard")
}

/// The app with the board read; 0, 0 is in the returned place.
fn start(api: &FakeApi) -> (Harness<'static, Launcher>, Pos2) {
    let mut h = launcher(api, &path());
    wait_for_label(&mut h, EMPTY);
    wait_until_idle(&mut h);
    let middle = h.get_by_label(EMPTY).rect().center();
    (h, middle)
}

/// Presses at the first of `places`, moves over the others and lets go.
fn drag(h: &mut Harness<'_, Launcher>, places: &[Pos2]) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.hover_at(places[0]);
    h.step();
    h.event(button(places[0], true));
    for at in &places[1..] {
        h.step();
        h.hover_at(*at);
    }
    h.step();
    h.event(button(places[places.len() - 1], false));
    h.step();
}

fn wait_for_writes(h: &mut Harness<'_, Launcher>, writes: &Writes, count: usize) {
    wait_for(h, "what was written", |_| writes.lock().len() >= count);
    wait_until_idle(h);
    assert_eq!(writes.lock().len(), count, "{:?}", writes.lock());
}

fn someones_note() -> Value {
    note_by_jonas(1, -20, "Kaffee um drei")
}

fn note_by_jonas(revision: u64, y: i32, text: &str) -> Value {
    json!({"op": "wb", "s": HOME, "n": revision, "set": {
        "id": format!("00000000-0000-4000-8000-0000000000e{revision}"), "author_id": JONAS,
        "z": revision, "revision": revision, "kind": "note",
        "data": {"color": "blue", "x": -100, "y": y, "text": text}
    }})
}

#[test]
fn showing_all_leaves_nothing_under_the_tools() {
    let _config = TempConfig::new("whiteboard-all");
    let (api, _writes) = home(OWNER, 5000);
    let (mut h, _) = start(&api);
    api.gateway.push(note_by_jonas(1, -900, "Oben"));
    api.gateway.push(note_by_jonas(2, 900, "Unten"));
    wait_for_label(&mut h, "Whiteboard, 2 Elemente");
    click(&mut h, "Alles zeigen");
    wait_until_idle(&mut h);
    let lowest = h.get_by_label("Notiz von Jonas: Unten").rect();
    let tools = h.get_by_label("Werkzeuge").rect();
    assert!(lowest.bottom() < tools.top(), "{lowest} {tools}");
}

#[test]
fn a_stroke_is_sent_once_and_undone() {
    let _config = TempConfig::new("whiteboard-stroke");
    let (api, writes) = home(OWNER, 5000);
    let (mut h, middle) = start(&api);
    h.key_press(Key::P);
    h.step();
    let by = |x, y| middle + vec2(x, y);
    // The third place is less than 2 px after the second.
    drag(
        &mut h,
        &[middle, by(30.0, 0.0), by(31.0, 0.0), by(30.0, 40.0)],
    );
    wait_for_label(&mut h, "Whiteboard, 1 Element");
    wait_for_writes(&mut h, &writes, 1);
    let stroke = json!({"kind": "pen", "data": {
        "color": "text", "size": "m", "points": [0, 0, 30, 0, 30, 40]
    }});
    assert_eq!(writes.lock()[0], ("PUT".into(), stroke));
    // The others saw the pointer go there.
    let pointed = |f: &Value| f["op"] == "wbc" && f["x"] == 30 && f["y"] == 40;
    wait_for(&mut h, "the last place", |_| {
        api.gateway.sent_by_app().iter().any(pointed)
    });

    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    wait_for_label(&mut h, EMPTY);
    wait_for_writes(&mut h, &writes, 2);
    assert_eq!(writes.lock()[1].0, "DELETE");
}

#[test]
fn a_full_board_shows_what_others_do_and_takes_nothing_new() {
    let _config = TempConfig::new("whiteboard-full");
    let (api, writes) = home(OWNER, 1);
    let (mut h, middle) = start(&api);
    h.key_press(Key::P);
    api.gateway.push(someones_note());
    api.gateway
        .push(json!({"op": "wbc", "s": HOME, "u": JONAS, "x": 5, "y": 5}));
    wait_for_label(&mut h, "Notiz von Jonas: Kaffee um drei");
    wait_for_label(&mut h, "Jonas");
    wait_for_label(
        &mut h,
        "Das Whiteboard ist voll. Lösche etwas, um weiterzuzeichnen.",
    );
    assert!(h.get_by_label("Stift").accesskit_node().is_disabled());
    drag(
        &mut h,
        &[middle + vec2(0.0, 90.0), middle + vec2(50.0, 90.0)],
    );
    wait_until_idle(&mut h);
    assert_eq!(writes.lock().len(), 0);
    // Erasing goes on.
    h.key_press(Key::E);
    let note = h.get_by_label("Notiz von Jonas: Kaffee um drei").rect();
    drag(&mut h, &[note.center(), note.center()]);
    wait_for_label(&mut h, EMPTY);
    wait_for_writes(&mut h, &writes, 1);
    assert!(!h.get_by_label("Stift").accesskit_node().is_disabled());
}

#[test]
fn a_note_is_written_moved_and_deleted_with_the_keyboard() {
    let _config = TempConfig::new("whiteboard-keyboard");
    let (api, writes) = home(OWNER, 5000);
    let (mut h, _) = start(&api);
    h.get_by_role_and_label(Role::Button, "Notiz").focus();
    h.step();
    h.key_press(Key::Enter);
    let written = |text: &'static str| {
        move |h: &Harness<'_, Launcher>| focused_label(h).as_deref() == Some(text)
    };
    wait_for(&mut h, "the field", written("Text der Notiz"));
    h.event(Event::Text("Hallo".into()));
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    wait_for(&mut h, "the note", written("Notiz von Lena: Hallo"));
    wait_for_writes(&mut h, &writes, 1);
    let note = |x: i32, text: &str| json!({"kind": "note", "data": {"color": "text", "x": x, "y": -18, "text": text}});
    assert_eq!(writes.lock()[0], ("PUT".into(), note(-100, "Hallo")));

    h.key_press(Key::ArrowRight);
    wait_for_writes(&mut h, &writes, 2);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    wait_for_writes(&mut h, &writes, 3);
    assert_eq!(writes.lock()[2], ("PATCH".into(), note(-40, "Hallo")));

    h.key_press(Key::Enter);
    wait_for(&mut h, "the field", written("Text der Notiz"));
    h.event(Event::Text("Tschüss".into()));
    h.step();
    h.key_press(Key::Escape);
    wait_for(&mut h, "the note", written("Notiz von Lena: Tschüss"));
    wait_for_writes(&mut h, &writes, 4);
    assert_eq!(writes.lock()[3], ("PATCH".into(), note(-40, "Tschüss")));

    h.key_press(Key::Delete);
    wait_for_label(&mut h, EMPTY);
    wait_for_writes(&mut h, &writes, 5);
    assert_eq!(writes.lock()[4].0, "DELETE");
}

#[test]
fn it_opens_from_the_overview_and_closes_to_it() {
    let _config = TempConfig::new("whiteboard-ways");
    let (api, writes) = home(OWNER, 5000);
    let overview = format!("/s/{HOME}");
    let mut h = launcher(&api, &overview);
    click_role(&mut h, Role::Button, "Whiteboard");
    wait_for_path(&mut h, &path());
    wait_for_label(&mut h, EMPTY);
    click(&mut h, "Whiteboard schließen");
    wait_for_path(&mut h, &overview);
    let closed = json!({"op": "wb", "s": HOME, "on": false});
    wait_for(&mut h, "the board closed", |_| {
        api.gateway.sent_by_app().contains(&closed)
    });

    // "Leeren" is out of the way and asks first.
    click_role(&mut h, Role::Button, "Whiteboard");
    wait_for_path(&mut h, &path());
    // The app drops what comes for a board that is not open yet.
    wait_until_idle(&mut h);
    api.gateway.push(someones_note());
    wait_for_label(&mut h, "Whiteboard, 1 Element");
    assert!(h.query_by_label("Leeren").is_none());
    click(&mut h, "Mehr");
    click(&mut h, "Leeren");
    wait_for_label(&mut h, "Whiteboard leeren?");
    assert_eq!(writes.lock().len(), 0);
    crate::app::testkit::click_last(&mut h, Role::Button, "Leeren");
    wait_for_writes(&mut h, &writes, 1);
    api.gateway
        .push(json!({"op": "wb", "s": HOME, "n": 2, "reset": true}));
    wait_for_label(&mut h, EMPTY);
}

/// The board on the stage of the call that Lena and Jonas are in.
fn on_the_stage(api: &FakeApi) -> Harness<'static, Launcher> {
    let channel = format!("/s/{HOME}/c/{LOUNGE}");
    let mut h = launcher(api, &channel);
    wait_for(&mut h, "the server's voice topic", |_| {
        api.gateway.subscribed(HOME, None)
    });
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": [
            {"u": LENA, "c": LOUNGE}, {"u": JONAS, "c": LOUNGE},
        ]}));
    let person = |user: &str, me| Participant {
        user: user.parse().unwrap(),
        me,
        ..Participant::default()
    };
    h.state_mut()
        .app()
        .expect("the app")
        .call()
        .set_state(CallState {
            status: CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(LOUNGE.parse().unwrap()),
            participants: vec![person(LENA, true), person(JONAS, false)],
            ..CallState::default()
        });
    click_role(&mut h, Role::Button, "Whiteboard");
    wait_for_label(&mut h, EMPTY);
    wait_until_idle(&mut h);
    wait_for_path(&mut h, &channel);
    h
}

/// In a call the board hangs on the stage, over the people, and leaves it
/// again without leaving the channel.
#[test]
fn in_a_call_it_hangs_on_the_stage_with_the_people_beside_it() {
    let _config = TempConfig::new("whiteboard-stage");
    let (api, _writes) = home(OWNER, 5000);
    let mut h = on_the_stage(&api);
    let board = h.get_by_label(EMPTY).rect();
    let jonas = h.get_by_label("Optionen für Jonas").rect();
    assert!(board.area() > 4.0 * jonas.area(), "{board} {jonas}");
    assert!(!board.intersects(jonas), "{board} {jonas}");

    click(&mut h, "Whiteboard schließen");
    wait_for(&mut h, "the stage without the board", |h| {
        h.query_by_label(EMPTY).is_none() && h.query_by_label("Optionen für Jonas").is_some()
    });
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{LOUNGE}"));
}

/// The stage has no row about the rules as the board's page has.
#[test]
fn on_the_stage_the_board_says_that_the_rules_come_first() {
    let _config = TempConfig::new("whiteboard-stage-rules");
    let (api, _writes) = home_with(OWNER, 5000, true);
    let h = on_the_stage(&api);
    h.get_by_label("Akzeptiere die Regeln, um mitzumachen.");
    assert!(h.query_by_label("Stift").is_none());
}

#[test]
fn without_the_right_to_write_only_the_move_tool_shows() {
    let _config = TempConfig::new("whiteboard-read-only");
    let (api, writes) = home(&["join_voice"], 5000);
    let (mut h, middle) = start(&api);
    wait_for_label(&mut h, "Du kannst hier nicht zeichnen.");
    h.get_by_label("Verschieben");
    for hidden in ["Stift", "Mehr", "Rückgängig"] {
        assert!(h.query_by_label(hidden).is_none(), "{hidden}");
    }
    h.key_press(Key::P);
    drag(&mut h, &[middle, middle + vec2(50.0, 0.0)]);
    wait_until_idle(&mut h);
    assert_eq!(writes.lock().len(), 0);
}

/// The board of [`home`] in two pages; the second waits for `go`.
fn in_two_pages(go: Arc<std::sync::atomic::AtomicBool>) -> FakeApi {
    FakeApi::with_gateway(true, move |method, path, _| {
        if path != format!("/servers/{HOME}/whiteboard") {
            let mut reply = workspace(method, path)?;
            let server = match path {
                "/servers" => &mut reply.body[0],
                _ => &mut reply.body,
            };
            if server["id"] == HOME {
                server["permissions"] = json!(OWNER);
            }
            return Some(reply);
        }
        let first = crate::app::testkit::query() == "since=0";
        while !first && !go.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let (revision, x) = if first { (1, 0) } else { (2, 2000) };
        let mut element = note_by_jonas(revision, 0, "Kaffee")["set"].take();
        element["data"]["x"] = json!(x);
        Some(Reply::json(json!({
            "revision": revision, "floor": 0, "more": first, "limit": 5000,
            "elements": [element], "removed": []
        })))
    })
}

const MORE: &str = "Der Rest des Whiteboards wird geladen …";

/// The first page of [`in_two_pages`] shows.
fn first_page(api: &FakeApi) -> Harness<'static, Launcher> {
    let mut h = launcher(api, &path());
    wait_for_label(&mut h, "Whiteboard, 1 Element");
    wait_for_label(&mut h, MORE);
    h
}

fn notes_right_edge(h: &Harness<'static, Launcher>) -> f32 {
    let notes = h.query_all_by_label_contains("Kaffee");
    notes.map(|note| note.rect().right()).fold(0.0, f32::max)
}

#[test]
fn a_board_shows_its_first_page_and_takes_in_the_rest() {
    let _config = TempConfig::new("whiteboard-pages");
    let go = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let api = in_two_pages(go.clone());
    let mut h = first_page(&api);

    go.store(true, std::sync::atomic::Ordering::Relaxed);
    wait_for_label(&mut h, "Whiteboard, 2 Elemente");
    wait_until_idle(&mut h);
    assert!(h.query_by_label(MORE).is_none());
    let board = h.get_by_label("Whiteboard, 2 Elemente").rect();
    assert!(notes_right_edge(&h) <= board.right());
}

#[test]
fn a_hand_on_the_board_keeps_the_view_while_the_rest_comes() {
    let _config = TempConfig::new("whiteboard-pages-hand");
    let go = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let api = in_two_pages(go.clone());
    let mut h = first_page(&api);
    let middle = h.get_by_label("Whiteboard, 1 Element").rect().center();
    let at = middle + vec2(0.0, 120.0);
    drag(&mut h, &[at, at]);
    let before = notes_right_edge(&h);

    go.store(true, std::sync::atomic::Ordering::Relaxed);
    wait_for_label(&mut h, "Whiteboard, 2 Elemente");
    wait_until_idle(&mut h);
    let lowest = h.query_all_by_label_contains("Kaffee");
    let left = lowest.map(|n| n.rect().right()).fold(f32::MAX, f32::min);
    assert_eq!(left, before);
}
