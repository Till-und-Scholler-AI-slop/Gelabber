//! The chat of a voice channel in the running app (GEL-211), against the
//! stand-in API: the column beside the stage and its edge, the panel on a
//! narrow page, what is unread on the button and in the channel list, the
//! preview over the stage, and a server without such chats.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use crate::app::testkit::{
    EPOCH, FakeApi, HOME, Reply, click, click_node, click_role, focused_label, id_of, launcher,
    wait_for, wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::layout::{self, CHAT_MIN, STAGE_MIN, STAGE_MIN_BUSY};
use crate::screens::settings::prefs;
use crate::setup::Launcher;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
/// A second voice channel, "Werkstatt", where a test adds it.
const WORKSHOP: &str = "00000000-0000-4000-8000-0000000000c5";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";

type H = Harness<'static, Launcher>;

/// The read state of the voice channel's chat, as the server lists it.
fn chat_row(unread: u64, mentions: u64) -> Value {
    json!({
        "channel_id": LOUNGE, "server_id": HOME, "read_message_id": null,
        "read_at": null, "read_order": null,
        "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
        "suppress_everyone": false, "content_hidden": false,
        "unread_count": unread, "mention_count": mentions
    })
}

/// What the stand-in answers `GET /messages/unread` with: the app asks
/// again after a message event, as it counts nothing itself.
type Unread = std::sync::Arc<parking_lot::Mutex<Value>>;

fn unread(rows: Value) -> Unread {
    std::sync::Arc::new(parking_lot::Mutex::new(rows))
}

/// The stand-in with its gateway: Lena may write, the unread list is
/// `rows`, the chat holds one message of Jonas, and reading it empties
/// the list's counts.
fn api(rows: &Unread) -> FakeApi {
    FakeApi::with_gateway(true, replies(rows))
}

fn replies(rows: &Unread) -> impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static {
    let rows = rows.clone();
    move |method, path, _| match (method, path) {
        ("GET", "/messages/unread") => Some(Reply::json(rows.lock().clone())),
        ("GET", p) if p == format!("/channels/{LOUNGE}/messages") => Some(Reply::json(json!({
            "messages": [{
                "id": "00000000-0000-4000-8000-0000000002e1",
                "channel_id": LOUNGE,
                "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
                "content": "Wer kommt heute?",
                "created_at": "2026-11-05T16:21:00Z", "edited_at": null,
                "revision": 0, "created_order": 5,
            }],
            "has_more": false
        }))),
        ("PUT", p) if p == format!("/channels/{LOUNGE}/read") => {
            *rows.lock() = json!([chat_row(0, 0)]);
            Some(Reply::json(chat_row(0, 0)))
        }
        _ => {
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
            }
            Some(reply)
        }
    }
}

/// The voice channel's page, with the stage's header drawn.
fn open(api: &FakeApi) -> H {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for_label(&mut harness, "Mitgliederliste ausblenden");
    wait_until_idle(&mut harness);
    harness
}

/// The stage header's Chat button, left of the open chat's title, which is
/// a button of the same name.
fn button<'a>(harness: &'a Harness<'_, Launcher>) -> Option<egui_kittest::Node<'a>> {
    harness
        .query_all_by_role_and_label(Role::Button, "Chat")
        .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
}

/// What the button says is unread in the closed chat: its description.
fn button_unread(harness: &Harness<'_, Launcher>) -> Option<String> {
    button(harness).and_then(|n| n.accesskit_node().description())
}

fn press_button(harness: &mut H) {
    click_node(harness, "the Chat button", |h| button(h).map(id_of));
}

/// The chat is on the page: its composer is.
fn chat_open(harness: &Harness<'_, Launcher>) -> bool {
    harness.query_by_label("Nachricht an Wohnzimmer").is_some()
}

fn edge(harness: &Harness<'_, Launcher>) -> Option<egui::Rect> {
    harness
        .query_by_role_and_label(Role::Splitter, "Breite des Chats")
        .map(|n| n.rect())
}

/// A message of Jonas in the voice channel's chat, as the gateway sends it.
fn message_event(n: u64, content: &str, mentions: &[&str]) -> Value {
    message_event_in(LOUNGE, n, content, mentions)
}

/// A message of Jonas in `channel` of the stand-in's server.
pub(super) fn message_event_in(channel: &str, n: u64, content: &str, mentions: &[&str]) -> Value {
    let message = json!({
        "id": format!("00000000-0000-4000-8000-0000000003{n:02}"),
        "channel_id": channel,
        "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
        "content": content, "created_at": chrono::Utc::now(), "edited_at": null,
        "revision": 1, "created_order": 5 + n, "mentions": mentions,
    });
    json!({"op": "e", "t": "c", "s": HOME, "c": channel, "n": n, "ep": EPOCH,
           "i": message["id"], "d": message, "r": 1})
}

#[test]
fn the_chat_opens_beside_the_stage_which_keeps_its_minimum() {
    let _config = TempConfig::new("voice-chat-column");
    let rows = unread(json!([chat_row(2, 0)]));
    let api = api(&rows);
    let mut harness = open(&api);
    // Closed: the stage alone, what is unread on its button, nothing read.
    let read = format!("PUT /channels/{LOUNGE}/read");
    assert_eq!(
        button_unread(&harness).as_deref(),
        Some("Ungelesene Nachrichten")
    );
    assert!(!chat_open(&harness));
    assert!(harness.query_by_label("Wer kommt heute?").is_none());
    assert!(!api.saw(&read));

    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    // The window is 1280 wide with both sidebars at their defaults: the
    // chat, never under 320, takes the member list's room, and the stage
    // keeps more than its minimum.
    let page_left = 1280.0 - 992.0;
    let split = 1280.0 - layout::CHAT_DEFAULT;
    assert_eq!(edge(&harness).expect("the edge").center().x, split);
    assert!(split - page_left > STAGE_MIN);
    let members = harness
        .query_by_label("Mitgliederliste einblenden")
        .expect("the stage's members button")
        .rect();
    let toggle = button(&harness).expect("the Chat button").rect();
    assert!(toggle.right() < members.left());
    // The header's last button sits 12 in from the stage's end.
    assert_eq!(members.right(), split - 12.0);
    let composer = harness
        .query_by_label("Nachricht an Wohnzimmer")
        .expect("the composer")
        .rect();
    assert!(composer.left() > split && composer.right() <= 1280.0);
    assert!(composer.width() >= CHAT_MIN - 2.0 * 16.0 - 120.0);
    // The way into the call is on screen, at the stage's foot (design
    // review F21).
    let join = harness
        .query_by_role_and_label(Role::Button, "Beitreten")
        .expect("the way into the call")
        .rect();
    assert!(join.right() < split && join.bottom() < 800.0, "{join:?}");
    // Its history shows and is read, and the choice is the device's.
    wait_for_label(&mut harness, "Wer kommt heute?");
    wait_for(&mut harness, "the read mark", |_| api.saw(&read));
    assert!(layout::sidebars(&harness.ctx).chat_open);
    // The web's insets in the narrow column (design review F12): rows 16
    // in (the text after the avatar 36 and the gap 12), the composer's
    // field 12 from the sides (its text after the button 36 and the gap 6)
    // and the bottom.
    let text = harness.get_by_label("Wer kommt heute?").rect();
    assert_eq!(text.left() - split, 16.0 + 36.0 + 12.0);
    assert_eq!(composer.left() - split, 12.0 + 36.0 + 6.0);
    assert_eq!(800.0 - composer.bottom(), 12.0 + 4.0);

    // The stage's button closes the column again; nothing is unread now.
    press_button(&mut harness);
    wait_for(&mut harness, "the stage alone", |h| !chat_open(h));
    assert!(!layout::sidebars(&harness.ctx).chat_open);
    wait_for(&mut harness, "the read chat's button", |h| {
        button(h).is_some() && button_unread(h).is_none()
    });
}

#[test]
fn the_chats_edge_sets_its_width_and_enter_closes_it() {
    let _config = TempConfig::new("voice-chat-edge");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = open(&api);
    harness.set_size(egui::vec2(1600.0, 800.0));
    harness.run_steps(2);
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    // A page of 1064: the chat at its default width.
    let right = 1600.0 - 248.0;
    assert_eq!(edge(&harness).expect("edge").center().x, right - 340.0);
    harness
        .get_by_role_and_label(Role::Splitter, "Breite des Chats")
        .focus();
    harness.run_steps(2);
    // The edge is the chat's left one: Left widens it.
    harness.key_press(egui::Key::ArrowLeft);
    harness.run_steps(2);
    assert_eq!(layout::sidebars(&harness.ctx).chat, Some(356.0));
    assert_eq!(edge(&harness).expect("edge").center().x, right - 356.0);
    harness.key_press(egui::Key::Home);
    harness.run_steps(2);
    assert_eq!(edge(&harness).expect("edge").center().x, right - CHAT_MIN);
    // Enter closes the chat and hands the focus to its button.
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the stage alone", |h| !chat_open(h));
    harness.run_steps(2);
    assert_eq!(focused_label(&harness).as_deref(), Some("Chat"));
    // The width stays for the next time.
    assert_eq!(layout::sidebars(&harness.ctx).chat, Some(CHAT_MIN));
    assert!(!layout::sidebars(&harness.ctx).chat_open);

    // A drag to the right narrows the chat: a little under its minimum it
    // stays there, far under it the chat closes.
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    let at = edge(&harness).expect("edge").center();
    harness.event(egui::Event::PointerMoved(at));
    harness.run_steps(2);
    harness.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    harness.event(egui::Event::PointerMoved(at + egui::vec2(40.0, 0.0)));
    harness.run_steps(2);
    assert!(chat_open(&harness));
    assert_eq!(edge(&harness).expect("edge").center().x, right - CHAT_MIN);
    harness.event(egui::Event::PointerMoved(at + egui::vec2(100.0, 0.0)));
    wait_for(&mut harness, "the stage alone", |h| !chat_open(h));
    harness.event(egui::Event::PointerButton {
        pos: at + egui::vec2(100.0, 0.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    assert!(!layout::sidebars(&harness.ctx).chat_open);
    assert_eq!(layout::sidebars(&harness.ctx).chat, Some(CHAT_MIN));
}

#[test]
fn on_a_narrow_page_the_chat_takes_the_stages_place() {
    let _config = TempConfig::new("voice-chat-panel");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = open(&api);
    // 1000 wide leaves a page of 464: no room for stage and chat.
    harness.set_size(egui::vec2(1000.0, 800.0));
    harness.run_steps(2);
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    // The stage's header went with the stage; the chat has a button of
    // its own to close it, and its composer the focus.
    assert!(button(&harness).is_none());
    assert!(edge(&harness).is_none());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Chat schließen")
            .is_some()
    );
    assert_eq!(
        focused_label(&harness).as_deref(),
        Some("Nachricht an Wohnzimmer")
    );
    let composer = harness
        .query_by_label("Nachricht an Wohnzimmer")
        .expect("the composer")
        .rect();
    assert!(composer.width() > 464.0 - 2.0 * 24.0 - 120.0);
    // Not the device's choice: a narrow window opens a voice channel on
    // its stage.
    assert!(!layout::sidebars(&harness.ctx).chat_open);

    click(&mut harness, "Chat schließen");
    wait_for(&mut harness, "the stage", |h| button(h).is_some());
    harness.run_steps(2);
    assert!(!chat_open(&harness));
    assert_eq!(focused_label(&harness).as_deref(), Some("Chat"));
}

/// Design review F1: where only the member list's room keeps the chat
/// from standing beside the stage, the open chat folds the list away; the
/// list's button shows it again, and neither is remembered.
#[test]
fn the_open_chat_folds_the_member_list_where_only_its_room_is_missing() {
    let _config = TempConfig::new("voice-chat-fold");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = open(&api);
    // 1200 wide: a page of 664 beside the list, 912 without it.
    harness.set_size(egui::vec2(1200.0, 800.0));
    harness.run_steps(2);
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    // Beside the stage, which keeps its header and the chat's button; the
    // list is folded, its button still there.
    let split = edge(&harness)
        .expect("the chat beside the stage")
        .center()
        .x;
    assert_eq!(split, 1200.0 - 340.0);
    assert!(button(&harness).is_some());
    assert!(
        harness
            .query_by_label("Mitgliederliste einblenden")
            .is_some()
    );
    assert!(layout::members_chosen(&harness.ctx));

    // The list's button shows it again: the chat steps aside.
    click(&mut harness, "Mitgliederliste einblenden");
    wait_for(&mut harness, "the list", |h| {
        h.query_by_label("Mitgliederliste ausblenden").is_some()
    });
    wait_until_idle(&mut harness);
    assert!(!chat_open(&harness));
    // The chat's button folds it again.
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    assert!(
        harness
            .query_by_label("Mitgliederliste einblenden")
            .is_some()
    );

    // Closed, the chat gives the list its room back.
    press_button(&mut harness);
    wait_for(&mut harness, "the stage alone", |h| !chat_open(h));
    wait_for_label(&mut harness, "Mitgliederliste ausblenden");
}

/// Design review F24 (GEL-512): seven people in the room, and the stage
/// beside the chat keeps room for three of their pictures in a row; at 1280
/// the member list makes way for it.
#[test]
fn a_busy_stage_keeps_more_room_beside_the_chat() {
    let _config = TempConfig::new("voice-chat-busy");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = open(&api);
    let snap: Vec<Value> = (1..=7u128)
        .map(|n| json!({"u": uuid::Uuid::from_u128(0x700 + n), "c": LOUNGE}))
        .collect();
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": snap}));
    crate::app::testkit::wait_until(&mut harness, "seven in the room", |h| {
        let app = h.state_mut().app().expect("app");
        app.client().with_state(|s| {
            s.voice_occupants(HOME.parse().unwrap(), LOUNGE.parse().unwrap())
                .len()
                == 7
        })
    });
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    // The list folds: a page of 992, the stage 652 and the chat 340.
    let members = harness
        .query_by_label("Mitgliederliste einblenden")
        .expect("the folded list's button")
        .rect();
    assert_eq!(members.right(), 1280.0 - layout::CHAT_DEFAULT - 12.0);
    let stage = 992.0 - layout::CHAT_DEFAULT;
    assert!(stage >= STAGE_MIN_BUSY, "{stage}");
}

/// Design review F24: outside the call a Live only waits on the stage, so
/// the stage keeps its usual minimum and a wide chat the rest.
#[test]
fn a_live_outside_the_call_keeps_the_stage_narrow() {
    let _config = TempConfig::new("voice-chat-live-outside");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = open(&api);
    let ada = uuid::Uuid::from_u128(0x701);
    let snap = json!([
        {"u": ada, "c": LOUNGE, "s": true},
        {"u": uuid::Uuid::from_u128(0x702), "c": LOUNGE},
    ]);
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": snap}));
    crate::app::testkit::wait_until(&mut harness, "a Live in the room", |h| {
        let app = h.state_mut().app().expect("app");
        app.client()
            .with_state(|s| s.is_live(HOME.parse().unwrap(), LOUNGE.parse().unwrap(), ada))
    });
    layout::set_chat_width(&harness.ctx, Some(layout::CHAT_MAX));
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    let split = edge(&harness).expect("the edge").center().x;
    assert_eq!(split, 1280.0 - 992.0 + STAGE_MIN);
}

/// Design review F2 and F7: where the chat takes the stage's place, it
/// names the channel and keeps the list's button. A narrow window has no
/// column for the list (GEL-259): the button shows it over the page.
#[test]
fn the_chat_over_the_stage_names_the_channel_and_keeps_the_member_list_button() {
    let _config = TempConfig::new("voice-chat-panel-members");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = narrow_with_the_chat_open(&api);
    let title = harness
        .get_by_role_and_label(Role::Heading, "Wohnzimmer Chat")
        .rect();
    // The search makes room for the title, as the web's icon-wide field
    // at this width (`chat.css`, max-width 800). As a field, its input
    // starts 35 into it (padding 11, the icon 16, gap 8).
    let search = harness.get_by_label("Suchen");
    let field_left = match search.accesskit_node().role() {
        Role::Button => search.rect().left(),
        _ => search.rect().left() - 35.0,
    };
    assert!(
        title.right() <= field_left,
        "the title {title:?} runs under the search from {field_left}"
    );
    // Open, the field takes the name's room, as in the column.
    click_role(&mut harness, Role::Button, "Suchen");
    wait_for(&mut harness, "the search field", |h| {
        h.query_by_role_and_label(Role::TextInput, "Suchen")
            .is_some()
    });
    assert!(
        harness
            .query_by_role_and_label(Role::Heading, "Wohnzimmer Chat")
            .is_none()
    );
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the search's button", |h| {
        h.query_by_role_and_label(Role::Button, "Suchen").is_some()
    });
    assert!(chat_open(&harness));
    let close = harness.get_by_label("Chat schließen").rect();
    let members = harness.get_by_label("Mitgliederliste einblenden").rect();
    assert!(close.right() < members.left());
    click(&mut harness, "Mitgliederliste einblenden");
    wait_for(&mut harness, "the list over the page", |h| {
        h.query_by_label("Mitgliederliste ausblenden").is_some()
    });
    wait_until_idle(&mut harness);
    // The page keeps its width under the list: the chat stays.
    assert!(chat_open(&harness));
}

/// Design review F5: an unread voice row leads to the message, a read one
/// to the stage.
#[test]
fn an_unread_voice_row_opens_its_chat_with_the_page() {
    let _config = TempConfig::new("voice-chat-unread-row");
    let rows = unread(json!([chat_row(2, 0)]));
    let api = api(&rows);
    let mut harness = open(&api);
    click(&mut harness, "musik");
    wait_for_label(&mut harness, "Nachricht an #musik");
    wait_until_idle(&mut harness);
    click_role(
        &mut harness,
        Role::Link,
        "Wohnzimmer, Ungelesene Nachrichten",
    );
    wait_for(&mut harness, "the chat", chat_open);
    wait_for_label(&mut harness, "Wer kommt heute?");
    wait_until_idle(&mut harness);

    // Read and closed, the row opens the stage alone.
    press_button(&mut harness);
    wait_for(&mut harness, "the stage alone", |h| !chat_open(h));
    click(&mut harness, "musik");
    wait_for_label(&mut harness, "Nachricht an #musik");
    wait_until_idle(&mut harness);
    // The voice channel's row, not the server's tile of the same name.
    click_node(&mut harness, "the voice channel's row", |h| {
        h.query_all_by_role_and_label(Role::Link, "Wohnzimmer")
            .find(|n| n.rect().left() > layout::RAIL_WIDTH)
            .map(id_of)
    });
    wait_for(&mut harness, "the stage", |h| button(h).is_some());
    wait_until_idle(&mut harness);
    assert!(!chat_open(&harness));
}

/// The server's overview counts an unread voice channel chat as a text
/// channel (GEL-512): a card under its speaker and name, which leads to
/// the page with the chat open; and "Geteilt" asks for the files of voice
/// channel chats too.
#[test]
fn the_overview_counts_an_unread_voice_chat_and_opens_it() {
    let _config = TempConfig::new("voice-chat-overview");
    let api = api(&unread(json!([chat_row(2, 0)])));
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    // The card's name, right of the rail and the channel list, not the
    // server's tile or the voice channel's row of the same name.
    fn card(h: &Harness<'_, Launcher>) -> Option<egui::accesskit::NodeId> {
        h.query_all_by_role_and_label(Role::Link, "Wohnzimmer")
            .find(|n| n.rect().left() > 1280.0 - 248.0 - 744.0)
            .map(id_of)
    }
    wait_for(&mut harness, "the voice chat's card", |h| card(h).is_some());
    wait_for_label(&mut harness, "Wer kommt heute?");
    wait_for_label(&mut harness, "Antworten in Wohnzimmer");
    assert!(api.asked(&format!("GET /api/servers/{HOME}/attachments?limit=12")));
    wait_until_idle(&mut harness);
    click_node(&mut harness, "the voice chat's card", card);
    wait_for(&mut harness, "the chat", chat_open);
    assert!(layout::sidebars(&harness.ctx).chat_open);
}

/// GEL-512: "Geteilt" holds a file of the voice channel's chat; a click on
/// it opens the page with the chat open at the file's message.
#[test]
fn a_voice_chats_file_in_shared_opens_the_chat() {
    let _config = TempConfig::new("voice-chat-overview-file");
    let rows = unread(json!([chat_row(0, 0)]));
    let chat = replies(&rows);
    let api = FakeApi::with_gateway(true, move |method, path, body| {
        if method == "GET" && path == format!("/servers/{HOME}/attachments") {
            return Some(Reply::json(json!([{
                "id": "00000000-0000-4000-8000-0000000003f1",
                "filename": "plan.pdf", "content_type": "application/pdf", "size": 2048,
                "message_id": "00000000-0000-4000-8000-0000000002e1",
                "channel_id": LOUNGE,
                "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
                "created_at": "2026-11-05T16:21:00Z",
            }])));
        }
        chat(method, path, body)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut harness, "plan.pdf");
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "plan.pdf");
    wait_for(&mut harness, "the chat", chat_open);
    // At the file's message: the chat asks for the messages around it.
    wait_for(&mut harness, "the message's context", |_| {
        api.saw(&format!(
            "GET /channels/{LOUNGE}/messages/00000000-0000-4000-8000-0000000002e1/context"
        ))
    });
}

/// GEL-132: "Zur Nachricht springen" of a picture opened from a card of the
/// overview goes to the message's channel.
#[test]
fn a_cards_picture_jumps_to_its_message() {
    let _config = TempConfig::new("voice-chat-overview-jump");
    let mut png = Vec::new();
    image::RgbaImage::new(300, 200)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("png");
    let rows = unread(json!([chat_row(2, 0)]));
    let chat = replies(&rows);
    let api = FakeApi::with_gateway(true, move |method, path, body| {
        if path.starts_with("/attachments/") {
            return Some(Reply::file(png.clone()));
        }
        let mut reply = chat(method, path, body)?;
        if path == format!("/channels/{LOUNGE}/messages") {
            reply.body["messages"][0]["attachments"] = json!([{
                "id": "00000000-0000-4000-8000-0000000003f1", "filename": "strand.png",
                "content_type": "image/png", "size": 2048, "width": 300, "height": 200,
            }]);
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut harness, "strand.png vergrößern");
    wait_until_idle(&mut harness);
    click(&mut harness, "strand.png vergrößern");
    click_role(&mut harness, Role::Button, "Zur Nachricht springen");
    wait_for(&mut harness, "the chat", chat_open);
    assert!(harness.query_by_label("Zur Nachricht springen").is_none());
}

/// Design review F8: C shows and hides the chat, but not while typing.
#[test]
fn c_shows_and_hides_the_chat_but_not_while_typing() {
    let _config = TempConfig::new("voice-chat-key");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = open(&api);
    harness.key_press(egui::Key::C);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    // The composer has the focus: a "c" is text.
    assert_eq!(
        focused_label(&harness).as_deref(),
        Some("Nachricht an Wohnzimmer")
    );
    harness.event(egui::Event::Text("ciao".into()));
    harness.key_press(egui::Key::C);
    harness.run_steps(4);
    assert!(chat_open(&harness));
    // Away from the composer, C closes it.
    harness.ctx.memory_mut(|m| m.stop_text_input());
    harness.run_steps(2);
    harness.key_press(egui::Key::C);
    wait_for(&mut harness, "the stage alone", |h| !chat_open(h));
}

/// Design review F8: Esc in the empty composer goes back to the stage's
/// Chat button; with a draft it stays the composer's.
#[test]
fn esc_in_the_empty_composer_hands_the_focus_to_the_chat_button() {
    let _config = TempConfig::new("voice-chat-esc-column");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = open(&api);
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    click(&mut harness, "Nachricht an Wohnzimmer");
    harness.event(egui::Event::Text("Hallo".into()));
    harness.run_steps(2);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert_ne!(focused_label(&harness).as_deref(), Some("Chat"));
    // Emptied, Esc goes to the button; beside the stage the chat stays.
    click(&mut harness, "Nachricht an Wohnzimmer");
    for _ in 0..5 {
        harness.key_press(egui::Key::Backspace);
    }
    harness.run_steps(2);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(button(&harness).is_some_and(|n| n.accesskit_node().is_focused()));
    assert!(chat_open(&harness));
}

/// Design review F8: covering the stage, Esc in the empty composer closes
/// the chat.
#[test]
fn esc_in_the_empty_composer_closes_the_chat_over_the_stage() {
    let _config = TempConfig::new("voice-chat-esc-panel");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = narrow_with_the_chat_open(&api);
    assert_eq!(
        focused_label(&harness).as_deref(),
        Some("Nachricht an Wohnzimmer")
    );
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the stage", |h| button(h).is_some());
    harness.run_steps(2);
    assert!(!chat_open(&harness));
    assert_eq!(focused_label(&harness).as_deref(), Some("Chat"));
}

/// The page's own path, as the app has it.
fn path(harness: &mut H) -> String {
    harness
        .state_mut()
        .app()
        .expect("the app")
        .nav()
        .route()
        .path()
}

/// The narrow window (a page of 532: up to 1130 the member list takes no
/// column, GEL-259) with the chat over the stage of "Wohnzimmer".
fn narrow_with_the_chat_open(api: &FakeApi) -> H {
    let mut harness = open(api);
    harness.set_size(egui::vec2(820.0, 800.0));
    harness.run_steps(2);
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    wait_until_idle(&mut harness);
    assert!(button(&harness).is_none(), "the chat covers the stage");
    harness
}

#[test]
fn the_chat_over_the_stage_closes_when_the_page_is_left() {
    let _config = TempConfig::new("voice-chat-panel-left");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = narrow_with_the_chat_open(&api);
    let lounge = path(&mut harness);

    click(&mut harness, "musik");
    wait_for_label(&mut harness, "Nachricht an #musik");
    assert!(harness.state_mut().app().expect("the app").back());
    wait_for(&mut harness, "the voice channel's page", |h| {
        h.query_by_label("Mitgliederliste ausblenden").is_some()
            || h.query_by_label("Mitgliederliste einblenden").is_some()
    });
    wait_until_idle(&mut harness);
    assert_eq!(path(&mut harness), lounge);
    // Back on its stage, with the button that opens the chat.
    assert!(button(&harness).is_some());
    assert!(!chat_open(&harness));
}

#[test]
fn the_chat_over_the_stage_closes_when_another_voice_channel_is_opened() {
    let _config = TempConfig::new("voice-chat-panel-other");
    let mut workshop_row = chat_row(0, 0);
    workshop_row["channel_id"] = WORKSHOP.into();
    let inner = replies(&unread(json!([chat_row(0, 0), workshop_row])));
    let api = FakeApi::with_gateway(true, move |method, path, body| {
        let mut reply = inner(method, path, body)?;
        if method == "GET" && path == format!("/servers/{HOME}") {
            let channels = reply.body["channels"].as_array_mut().expect("channels");
            let mut workshop = channels
                .iter()
                .find(|c| c["id"] == LOUNGE)
                .expect("the voice channel")
                .clone();
            workshop["id"] = WORKSHOP.into();
            workshop["name"] = "Werkstatt".into();
            channels.push(workshop);
        }
        Some(reply)
    });
    let mut harness = narrow_with_the_chat_open(&api);
    let lounge = path(&mut harness);

    // From one stage to the next the page never shows anything else.
    let workshop = format!("/s/{HOME}/c/{WORKSHOP}");
    let app = harness.state_mut().app().expect("the app");
    app.navigate(&workshop);
    wait_for(&mut harness, "the other voice channel's stage", |h| {
        button(h).is_some()
    });
    wait_until_idle(&mut harness);
    assert_eq!(path(&mut harness), workshop);
    assert!(harness.query_by_label("Nachricht an Werkstatt").is_none());

    assert!(harness.state_mut().app().expect("the app").back());
    wait_until_idle(&mut harness);
    harness.run_steps(4);
    assert_eq!(path(&mut harness), lounge);
    assert!(button(&harness).is_some());
    assert!(!chat_open(&harness));
}

#[test]
fn a_new_message_shows_over_the_stage_and_opens_the_chat() {
    let _config = TempConfig::new("voice-chat-preview");
    let rows = unread(json!([chat_row(0, 0)]));
    let api = api(&rows);
    let mut harness = open(&api);
    wait_for(&mut harness, "the chat's topic", |_| {
        api.gateway.subscribed(HOME, Some(LOUNGE))
    });
    wait_until_idle(&mut harness);
    // The preview's live region is there before any message (design
    // review F14, GEL-512): a polite status node that says nothing yet.
    let live = |h: &H| {
        h.query_all_by_role(Role::Status)
            .find(|n| n.accesskit_node().live() == egui::accesskit::Live::Polite)
            .map(|n| n.accesskit_node().label().unwrap_or_default())
    };
    assert_eq!(live(&harness).as_deref(), Some(""));
    *rows.lock() = json!([chat_row(1, 0)]);
    api.gateway.push(message_event(1, "Kommt noch wer?", &[]));
    wait_for_label(&mut harness, "Chat öffnen: Jonas: Kommt noch wer?");
    // The same node says the card, so a screen reader announces it.
    assert_eq!(live(&harness).as_deref(), Some("Jonas: Kommt noch wer?"));
    // Over the stage's top right corner, under its header and the Chat
    // button (design review F17). No toast beside it.
    let card = harness
        .get_by_label("Chat öffnen: Jonas: Kommt noch wer?")
        .rect();
    let page_right = 1280.0 - 248.0;
    assert_eq!(
        (card.right(), card.top()),
        (page_right - 12.0, layout::HEADER_HEIGHT + 12.0)
    );
    let chat_button = button(&harness).expect("the Chat button").rect();
    assert!(card.right() > chat_button.right());
    assert!(
        harness
            .query_by_label_contains("Chat in Wohnzimmer")
            .is_none()
    );
    // The message counts on the button and on the channel's row. The rail
    // is drawn before the stage, so the row may show it one frame later.
    wait_for(
        &mut harness,
        "the unread chat on the button and the row",
        |h| {
            button_unread(h).as_deref() == Some("Ungelesene Nachrichten")
                && h.query_by_role_and_label(Role::Link, "Wohnzimmer, Ungelesene Nachrichten")
                    .is_some()
        },
    );

    // Opened by the stage's button, the chat takes the preview with it:
    // closed again at once, the stage is clear.
    press_button(&mut harness);
    wait_for(&mut harness, "the chat", chat_open);
    press_button(&mut harness);
    wait_for(&mut harness, "the stage alone", |h| !chat_open(h));
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label_contains("Chat öffnen: Jonas")
            .is_none()
    );

    // The next message shows again, and a click on it opens the chat.
    *rows.lock() = json!([chat_row(1, 0)]);
    api.gateway
        .push(message_event(2, "Wer bringt Chips mit?", &[]));
    wait_for_label(&mut harness, "Chat öffnen: Jonas: Wer bringt Chips mit?");
    click(&mut harness, "Chat öffnen: Jonas: Wer bringt Chips mit?");
    wait_for(&mut harness, "the chat", chat_open);
    assert!(
        harness
            .query_by_label_contains("Chat öffnen: Jonas")
            .is_none()
    );
    // Open, the chat is the conversation in front: a message is drawn in
    // it and announced nowhere.
    api.gateway.push(message_event(3, "Bin gleich da", &[]));
    wait_for_label(&mut harness, "Bin gleich da");
    harness.run_steps(4);
    assert!(
        harness
            .query_by_label_contains("Chat öffnen: Jonas")
            .is_none()
    );
    assert!(
        harness
            .query_by_label_contains("Chat in Wohnzimmer")
            .is_none()
    );
}

/// Design review F17 (GEL-512): with the member list folded away the
/// window's message toasts reach over the stage's top right corner, and
/// the card starts under them; "Vorschau ausschalten" on it turns the
/// setting off.
#[test]
fn the_preview_keeps_under_the_toasts_and_turns_itself_off() {
    let _config = TempConfig::new("voice-chat-preview-off");
    let rows = unread(json!([chat_row(0, 0)]));
    let api = api(&rows);
    let mut harness = open(&api);
    click(&mut harness, "Mitgliederliste ausblenden");
    wait_for(&mut harness, "the chat's topic", |_| {
        api.gateway.subscribed(HOME, Some(LOUNGE))
    });
    wait_until_idle(&mut harness);
    let allgemein = crate::app::testkit::ALLGEMEIN;
    api.gateway
        .push(message_event_in(allgemein, 1, "Hallo zusammen", &[]));
    wait_for(&mut harness, "the toast", |h| {
        crate::screens::shell::overlays::message_toasts::bottom(&h.ctx).is_some()
    });
    *rows.lock() = json!([chat_row(1, 0)]);
    api.gateway.push(message_event(2, "Kommt noch wer?", &[]));
    wait_for_label(&mut harness, "Chat öffnen: Jonas: Kommt noch wer?");
    harness.run_steps(2);
    let toasts =
        crate::screens::shell::overlays::message_toasts::bottom(&harness.ctx).expect("the toast");
    let card = harness
        .get_by_label("Chat öffnen: Jonas: Kommt noch wer?")
        .rect();
    assert_eq!(card.top(), (toasts + 12.0).ceil());
    assert_eq!(card.right(), 1280.0 - 12.0);

    click(&mut harness, "Vorschau ausschalten");
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label_contains("Chat öffnen: Jonas")
            .is_none()
    );
    assert!(!prefs::get(&harness.ctx).voice_chat_preview);
}

/// Design review F3: the preview counts a burst and stays while the
/// pointer is on it, as a toast does.
#[test]
fn the_preview_counts_a_burst_and_stays_under_the_pointer() {
    let _config = TempConfig::new("voice-chat-preview-hold");
    let rows = unread(json!([chat_row(0, 0)]));
    let api = api(&rows);
    let mut harness = open(&api);
    wait_for(&mut harness, "the chat's topic", |_| {
        api.gateway.subscribed(HOME, Some(LOUNGE))
    });
    wait_until_idle(&mut harness);
    api.gateway.push(message_event(1, "Kommt noch wer?", &[]));
    api.gateway.push(message_event(2, "Ich bin gleich da", &[]));
    let label = "Chat öffnen: Jonas, 2 neu: Ich bin gleich da";
    wait_for_label(&mut harness, label);
    let at = harness.get_by_label(label).rect().center();
    harness.event(egui::Event::PointerMoved(at));
    // Longer than a toast stays (6 s at 60 frames a second).
    harness.run_steps(420);
    assert!(harness.query_by_label(label).is_some());
    // Let go, it goes after a moment.
    harness.event(egui::Event::PointerMoved(egui::pos2(640.0, 700.0)));
    wait_for(&mut harness, "the preview gone", |h| {
        h.query_by_label(label).is_none()
    });
}

#[test]
fn a_mention_counts_on_the_button_and_the_preview_can_be_turned_off() {
    let _config = TempConfig::new("voice-chat-preview-off");
    let rows = unread(json!([chat_row(0, 0)]));
    let api = api(&rows);
    let mut harness = open(&api);
    prefs::update(&harness.ctx, |p| p.voice_chat_preview = false);
    wait_for(&mut harness, "the chat's topic", |_| {
        api.gateway.subscribed(HOME, Some(LOUNGE))
    });
    wait_until_idle(&mut harness);
    *rows.lock() = json!([chat_row(1, 1)]);
    api.gateway
        .push(message_event(1, "Schau mal", &[crate::app::testkit::LENA]));
    // The badge comes with the message; the preview stays away, and no
    // toast takes its place.
    wait_for(&mut harness, "the mention on the button", |h| {
        button_unread(h).as_deref() == Some("1 ungelesene Benachrichtigung")
    });
    harness.run_steps(4);
    assert!(harness.query_by_label_contains("Chat öffnen").is_none());
    assert!(
        harness
            .query_by_label_contains("Chat in Wohnzimmer")
            .is_none()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Link, "Wohnzimmer, 1 ungelesene Benachrichtigung")
            .is_some()
    );
}

/// A message of the voice chat while another channel is open is a toast
/// that says where it landed; opening it opens the chat, not only the
/// stage.
#[test]
fn a_toast_of_the_voice_chat_opens_that_chat() {
    use crate::app::testkit::ALLGEMEIN;
    let _config = TempConfig::new("voice-chat-toast");
    let api = api(&unread(json!([chat_row(0, 0)])));
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the chat's topic", |_| {
        api.gateway.subscribed(HOME, Some(LOUNGE))
    });
    wait_until_idle(&mut harness);
    api.gateway.push(message_event(1, "Kommt noch wer?", &[]));
    // The chat, then its server (GEL-514): both are called Wohnzimmer here.
    let toast = "Öffnen: Chat in Wohnzimmer · Wohnzimmer, Jonas: Kommt noch wer?";
    wait_for(&mut harness, "the toast", |h| {
        h.query_by_label_contains("Chat in Wohnzimmer").is_some()
    });
    let label = harness
        .get_by_label_contains("Chat in Wohnzimmer")
        .accesskit_node()
        .label()
        .unwrap_or_default();
    assert_eq!(label, toast);
    click(&mut harness, toast);
    wait_for(&mut harness, "the voice channel's chat", chat_open);
    assert!(layout::sidebars(&harness.ctx).chat_open);
}

#[test]
fn a_notifications_path_opens_the_chat() {
    let _config = TempConfig::new("voice-chat-path");
    let api = api(&unread(json!([chat_row(1, 0)])));
    // Where a system notification of the chat's message leads
    // (`voice::chat::path`): the channel's page with its chat open.
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{LOUNGE}#chat"));
    wait_for(&mut harness, "the chat", chat_open);
    wait_for_label(&mut harness, "Wer kommt heute?");
    assert!(layout::sidebars(&harness.ctx).chat_open);
}
