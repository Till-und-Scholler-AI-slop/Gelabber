//! The room model against hand-built states: the gateway's roster plus a
//! running call (gelabber_call's `testing` setter), as voice-joined has it.

use gelabber_call::{CallState, CallStatus, Participant, VideoKey};
use gelabber_client::{ServerDetail, Session, State, User, VoiceOccupant};
use serde_json::json;
use uuid::Uuid;

use super::session;
use super::stage::Kind;

const SERVER: Uuid = Uuid::from_u128(0x10);
const SOFA: Uuid = Uuid::from_u128(0x20);
const KINO: Uuid = Uuid::from_u128(0x21);
// Lena's id sorts first, as in the fixture.
const LENA: Uuid = Uuid::from_u128(0x37);
const JONAS: Uuid = Uuid::from_u128(0x7c);
const MIRA: Uuid = Uuid::from_u128(0xb8);

fn member(id: Uuid, name: &str) -> serde_json::Value {
    json!({
        "user_id": id, "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
        "avatar_url": null,
        "role_ids": [], "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
        "accent_color": null, "avatar_decoration": null, "role": "member"
    })
}

fn channel(id: Uuid, name: &str) -> serde_json::Value {
    json!({
        "id": id, "server_id": SERVER, "limited": false, "role_ids": [], "category_id": null, "name": name,
        "kind": "voice", "created_at": "2026-01-01T00:00:00Z"
    })
}

/// Wohnzimmer with Jonas and Mira (muted) in Sofa; Lena signed in.
fn state() -> State {
    let server = json!({
        "id": SERVER, "name": "Wohnzimmer", "owner_id": LENA, "icon_url": null,
        "created_at": "2026-01-01T00:00:00Z", "role": "member",
        "permissions": ["join_voice", "go_live", "create_invites"], "blocked": false,
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "member_permissions": []
    });
    let mut detail = server.clone();
    detail["categories"] = json!([]);
    detail["roles"] = json!([]);
    detail["emoji"] = json!([]);
    detail["channels"] = json!([channel(SOFA, "Sofa"), channel(KINO, "Kino")]);
    detail["members"] = json!([
        member(LENA, "Lena"),
        member(JONAS, "Jonas"),
        member(MIRA, "Mira")
    ]);
    let detail: ServerDetail = serde_json::from_value(detail).expect("detail");
    let user: User = serde_json::from_value(json!({
        "id": LENA, "email": "lena@example.test", "name": "Lena", "username": "lena", "username_chosen": true,
        "avatar_url": null,
        "created_at": "2026-01-01T00:00:00Z", "bio": null, "pronouns": null,
        "status_text": null, "accent_color": null, "banner_color": null,
        "banner_url": null, "avatar_decoration": null, "locale": "de", "time_format": "auto"
    }))
    .expect("user");
    let mut s = State::default();
    s.session = Session::Authenticated(Box::new(user));
    s.servers = vec![serde_json::from_value(server).expect("server")];
    s.server_details.insert(SERVER, detail);
    let seat = |muted| VoiceOccupant {
        channel_id: SOFA,
        muted,
        deafened: false,
        moderator_muted: false,
        moderator_deafened: false,
        camera: false,
        seat: None,
    };
    s.voice
        .insert(SERVER, [(JONAS, seat(false)), (MIRA, seat(true))].into());
    s
}

/// The call of voice-joined: Lena and Jonas speak, Mira is muted.
fn joined() -> CallState {
    CallState {
        status: CallStatus::Connected,
        server: Some(SERVER),
        channel: Some(SOFA),
        quality: 4,
        participants: vec![
            Participant {
                user: LENA,
                me: true,
                speaking: true,
                ..Participant::default()
            },
            Participant {
                user: JONAS,
                speaking: true,
                ..Participant::default()
            },
            Participant {
                user: MIRA,
                muted: true,
                speaking: true,
                ..Participant::default()
            },
        ],
        ..CallState::default()
    }
}

#[test]
fn outside_the_room() {
    let room = session::build(&state(), &CallState::default(), SERVER, SOFA).expect("room");
    assert!(!room.here && !room.elsewhere && room.allowed);
    let names: Vec<&str> = room.occupants.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Jonas", "Mira"]);
    assert_eq!(room.occupants[1].status(), "Stumm");
    assert!(!room.staged());
    let empty = session::build(&state(), &CallState::default(), SERVER, KINO).expect("room");
    assert!(empty.occupants.is_empty());
}

/// GEL-165: the own camera in the channel list is the call's, ahead of the
/// gateway's word.
#[test]
fn the_own_seat_has_the_calls_camera() {
    for camera in [true, false] {
        let call = CallState { camera, ..joined() };
        let seats = session::occupants(&state(), &call, SERVER, SOFA, true);
        let on: Vec<_> = seats.iter().map(|(u, o)| (*u, o.camera)).collect();
        assert_eq!(on, [(JONAS, false), (LENA, camera), (MIRA, false)]);
    }
}

#[test]
fn inside_the_room() {
    let call = joined();
    let room = session::build(&state(), &call, SERVER, SOFA).expect("room");
    assert!(room.here);
    // The local join shows before its echo, in the roster's order.
    let names: Vec<&str> = room.occupants.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Lena", "Jonas", "Mira"]);
    assert!(room.occupants[0].me && room.occupants[0].speaking);
    assert_eq!(room.occupants[0].status(), "Spricht");
    // Muted people never speak, whatever the detector says.
    assert!(!room.occupants[2].speaking);
    // The sidebar lists Lena among them too; the call's other room sees
    // the switch.
    let s = state();
    let sidebar = session::occupants(&s, &call, SERVER, SOFA, true);
    assert_eq!(sidebar.len(), 3);
    let other = session::build(&s, &call, SERVER, KINO).expect("room");
    assert!(other.elsewhere);
    assert_eq!(other.elsewhere_name.as_deref(), Some("Sofa"));
}

#[test]
fn pictures_of_the_call() {
    let mut call = joined();
    call.camera = true;
    call.participants[1].camera = Some(VideoKey(7));
    call.participants[2].live = Some(VideoKey(8));
    let mut s = state();
    s.live.insert(SERVER, [(SOFA, vec![MIRA])].into());
    let room = session::build(&s, &call, SERVER, SOFA).expect("room");
    assert!(room.staged());
    assert_eq!(room.shares.len(), 1);
    assert_eq!(room.shares[0].label, "Mira — Live");
    assert_eq!(room.shares[0].id.kind, Kind::Live);
    let cams: Vec<&str> = room.cameras.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(cams, ["Lena (du)", "Jonas"]);
    assert!(room.cameras[0].mirror && !room.cameras[1].mirror);
    assert_eq!(room.cameras[1].key, Some(VideoKey(7)));
    assert!(room.outside.is_empty());
    // Outside the call no pictures run: a Live hangs there to be joined.
    let outside = session::build(&s, &CallState::default(), SERVER, SOFA).expect("room");
    assert!(!outside.staged());
    let lives: Vec<_> = outside.outside.iter().map(|p| (p.id.user, p.key)).collect();
    assert_eq!(lives, [(MIRA, None)]);
}

#[test]
fn who_watches_each_live() {
    let mut call = joined();
    call.live = true;
    call.participants[2].live = Some(VideoKey(8));
    let mut s = state();
    s.live.insert(SERVER, [(SOFA, vec![MIRA, LENA])].into());
    // The gateway's sets: Jonas watches both Lives; its echo still says
    // Lena watches nobody.
    s.watches.insert(
        SERVER,
        [(SOFA, [(JONAS, vec![MIRA, LENA]), (LENA, vec![])].into())].into(),
    );
    let room = session::build(&s, &call, SERVER, SOFA).expect("room");
    assert_eq!(room.watchers.len(), 2, "one entry per Live");
    assert_eq!(room.watchers[&LENA], (vec![JONAS], vec![MIRA]));
    assert_eq!(room.watchers[&MIRA], (vec![JONAS], vec![LENA]));
    // The own watch comes from the call, before the gateway's echo.
    call.participants[2].watching = true;
    let room = session::build(&s, &call, SERVER, SOFA).expect("room");
    assert_eq!(room.watchers[&MIRA], (vec![JONAS, LENA], vec![]));
    // And only from the call: a set naming Lena does not count.
    call.participants[2].watching = false;
    s.watches
        .get_mut(&SERVER)
        .unwrap()
        .get_mut(&SOFA)
        .unwrap()
        .insert(LENA, vec![MIRA]);
    let room = session::build(&s, &call, SERVER, SOFA).expect("room");
    assert_eq!(room.watchers[&MIRA], (vec![JONAS], vec![LENA]));
    // Outside the call: the roster's Live, without Lena.
    let outside = session::build(&s, &CallState::default(), SERVER, SOFA).expect("room");
    assert_eq!(outside.watchers.len(), 1);
    assert_eq!(outside.watchers[&MIRA], (vec![JONAS], vec![]));
}

/// GEL-145: the owner with `moderate_members` may moderate the others in
/// the room, never herself; without the flag nobody. A moderator's mute
/// and deafen read on the tile apart from the person's own.
#[test]
fn who_may_be_moderated_and_how_it_reads() {
    let mut s = state();
    let room = session::build(&s, &joined(), SERVER, SOFA).expect("room");
    assert!(room.occupants.iter().all(|p| !p.moderate), "no flag");
    s.server_details
        .get_mut(&SERVER)
        .unwrap()
        .server
        .permissions
        .push(gelabber_client::Permission::ModerateMembers);
    let mira = s.voice.get_mut(&SERVER).unwrap().get_mut(&MIRA).unwrap();
    mira.moderator_muted = true;
    let room = session::build(&s, &joined(), SERVER, SOFA).expect("room");
    let moderated: Vec<(&str, bool)> = room
        .occupants
        .iter()
        .map(|p| (p.name.as_str(), p.moderate))
        .collect();
    assert_eq!(
        moderated,
        [("Lena", false), ("Jonas", true), ("Mira", true)]
    );
    let mira = room.person(MIRA).unwrap();
    assert_eq!(mira.status(), "Von einem Moderator stummgeschaltet");
    assert!(mira.mic_off() && !mira.speaking);
    // The own seat reads the call's flags.
    let call = CallState {
        moderator_deafened: true,
        ..joined()
    };
    let room = session::build(&s, &call, SERVER, SOFA).expect("room");
    let lena = room.person(LENA).unwrap();
    assert!(lena.headset_off() && !lena.deafened);
    assert_eq!(lena.status(), "Von einem Moderator taub geschaltet");
}

/// A picture at `rect`, not on its way anywhere.
fn show_picture(
    ui: &mut egui::Ui,
    app: &mut crate::app::AppCtx,
    rect: egui::Rect,
    pic: &session::Picture,
    person: Option<&session::Person>,
    place: super::tile::Place,
    watchers: Option<usize>,
) -> super::tile::PictureOut {
    let shown = super::tile::Shown {
        place,
        rect,
        target: rect,
        radius: 8.0,
    };
    super::tile::picture(ui, app, pic, person, shown, watchers)
}

// The interface in egui_kittest: the call bar, tiles and the overview.
#[path = "tests_drawn.rs"]
mod drawn;

// What the server allows in a call: speak, camera, voice activity (GEL-84).
#[path = "tests_rights.rs"]
mod rights;

// What each person leaves out of the stage for themselves, and the stage in
// full screen (GEL-180).
#[path = "tests_stage_options.rs"]
mod stage_options;

// "Hierher holen" before a join (GEL-304).
#[path = "tests_move.rs"]
mod moving;

// The question before joining a channel someone blocked is in (GEL-155).
#[path = "tests_blocked.rs"]
mod blocked;

// Disconnect, mute, deafen and move by a moderator (GEL-145).
#[path = "tests_moderation.rs"]
mod moderation;

// Why a Live stutters, on its picture (GEL-226).
#[path = "tests_picture_hint.rs"]
mod picture_hint;

// "Leute holen" and a ring's card (GEL-202).
#[path = "tests_ring.rs"]
mod ring;

// GEL-205: the room view.
#[path = "tests_room_view.rs"]
mod room_view;

// The floating view off the call's page (GEL-147).
#[path = "tests_floating.rs"]
mod floating;

// The sound of one watched Live (GEL-215).
#[path = "tests_live_sound.rs"]
mod live_sound;

// The application the own Live's sound comes from (GEL-230).
#[path = "tests_sound_app.rs"]
mod sound_app;

#[path = "tests_picture_stats.rs"]
mod picture_stats;

// The drawn app in a real call against the seeded stack (GEL-437).
#[cfg(feature = "media")]
#[path = "tests_live.rs"]
mod live;

// The ways to go live, end it and watch (GEL-234).
#[path = "tests_go_live.rs"]
mod go_live;

// The volume in the profile of someone in the own call (GEL-275).
#[path = "tests_profile_volume.rs"]
mod profile_volume;

// The picture of a Live before joining it (GEL-222).
#[path = "tests_live_preview.rs"]
mod live_preview;

// "Beitreten" without an audio device (GEL-505).
#[cfg(all(feature = "media", target_os = "linux"))]
#[path = "tests_no_audio.rs"]
mod no_audio;

// Before others hear and see one: the microphone test and the camera's
// preview (GEL-170).
#[path = "tests_before_air.rs"]
mod before_air;

// Zoom and pan inside a watched Live (GEL-218).
#[path = "tests_zoom.rs"]
mod zoomed;
