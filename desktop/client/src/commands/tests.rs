use super::*;
use crate::gateway::{GatewayEvent, GatewayStatus};
use crate::store::{AccountClosed, SessionEnd, View};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Answers every request with a body nothing decodes from.
fn broken_server() -> (String, Arc<parking_lot::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let log = log.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                log.lock()
                    .push(head.lines().next().unwrap_or("").to_owned());
                let _ = stream.write_all(
                    b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            });
        }
    });
    (format!("http://{addr}"), seen)
}

pub(super) fn signed_in(client: &Client, dm: Uuid) {
    client.write(|s| {
        s.session = Session::Authenticated(Box::new(
            serde_json::from_value(serde_json::json!({
                "id": Uuid::from_u128(1), "email": "ich@example.test", "name": "Ich", "username": "ich", "username_chosen": true,
                "created_at": "2026-10-01T00:00:00Z", "locale": "de", "time_format": "auto",
            }))
            .unwrap(),
        ));
        s.view = View {
            server: None,
            channel: Some(dm),
        };
        let h = s.channel_mut(dm);
        h.loaded = true;
    });
}

/// GEL-510: the page's voice channel with its chat closed is no
/// conversation in front, so the server pushes a mention there; open,
/// it is the one in front, as on the web (`useViewedConversation`).
#[test]
fn a_voice_channel_with_its_chat_closed_is_not_claimed_as_in_front() {
    let client = Client::new("http://127.0.0.1:9").unwrap();
    let voice = Uuid::from_u128(7);
    client.write(|s| {
        s.view = View {
            server: Some(Uuid::from_u128(6)),
            channel: Some(voice),
        }
    });
    let claimed = || client.inner.local.lock().claimed.and_then(|c| c.channel);
    client.set_focused(true);
    assert_eq!(claimed(), Some(voice));
    client.set_closed_voice_chat(Some(voice));
    assert_eq!(claimed(), None);
    // Another channel's closed chat says nothing about this one.
    client.set_closed_voice_chat(Some(Uuid::from_u128(8)));
    assert_eq!(claimed(), Some(voice));
    client.set_closed_voice_chat(None);
    assert_eq!(claimed(), Some(voice));
}

/// The visible conversation's refetch failed: it is stale, so opening
/// it fetches again instead of keeping the hole.
#[test]
fn a_failed_recovery_leaves_the_visible_history_stale() {
    let (url, _) = broken_server();
    let client = Client::new(&url).unwrap();
    let dm = Uuid::from_u128(5);
    signed_in(&client, dm);
    let ok = client.block_on(client.recover());
    assert!(!ok);
    assert!(client.with_state(|s| s.channels[&dm].stale));
}

/// Leaving again after a failed leave is pending from the call on: the
/// old failure is not read as the new request's end.
#[test]
fn a_second_leave_is_pending_at_once() {
    let (url, _seen) = broken_server();
    let client = Client::new(&url).unwrap();
    let id = Uuid::from_u128(5);
    let key = format!("leave:{id}");
    client.leave_server(id);
    let start = std::time::Instant::now();
    while !client.with_state(|s| matches!(s.op(&key), Some(OpState::Failed(_)))) {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
    client.leave_server(id);
    assert!(client.with_state(|s| matches!(s.op(&key), Some(OpState::Pending))));
}

/// A level this client does not know is never written back: muting a
/// conversation that has one fails instead of saving "all".
#[test]
fn an_unknown_level_is_not_saved_back() {
    let (url, seen) = broken_server();
    let client = Client::new(&url).unwrap();
    client.set_notifications(
        SettingTarget::Channel(Uuid::from_u128(5)),
        NotificationSettingBody {
            level: Some(NotificationLevel::Unknown),
            muted: true,
            mute_minutes: None,
            voice: None,
            live: None,
            suppress_everyone: None,
        },
    );
    let start = std::time::Instant::now();
    while !client.with_state(|s| matches!(s.op("notifications"), Some(OpState::Failed(_)))) {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        seen.lock().iter().all(|l| !l.starts_with("PUT")),
        "{:?}",
        seen.lock()
    );
}

/// A row menu's confirmation (GEL-195) shows once its change is saved,
/// and a refused change keeps its error toast without it.
#[test]
fn a_menu_change_confirms_only_once_saved() {
    let (url, _) = routes(|line| {
        if line.starts_with("PUT /api/channels/00000000-0000-0000-0000-000000000005/") {
            (
                "200 OK",
                serde_json::json!({
                    "scope": "channel", "id": Uuid::from_u128(5), "level": null,
                    "muted": true, "muted_until": null, "voice": false, "live": null,
                    "suppress_everyone": false,
                })
                .to_string(),
            )
        } else if line.starts_with("GET ") {
            ("200 OK", "[]".to_owned())
        } else {
            (
                "403 Forbidden",
                r#"{"error":"forbidden","message":"nein"}"#.to_owned(),
            )
        }
    });
    let client = Client::new(&url).unwrap();
    let before = |id| NotificationSetting {
        scope: SettingScope::Channel,
        id,
        level: None,
        muted: false,
        muted_until: None,
        voice: false,
        live: None,
        suppress_everyone: false,
    };
    let mute = NotificationSettingBody {
        level: None,
        muted: true,
        mute_minutes: None,
        voice: None,
        live: None,
        suppress_everyone: None,
    };
    let done = |id| Notice::Undoable {
        text: "#spiele stummgeschaltet, bis du es aufhebst".into(),
        undo: crate::Undo::Notifications(before(id)),
    };
    let notices = parking_lot::Mutex::new(Vec::new());
    for (count, id) in [(1, Uuid::from_u128(6)), (2, Uuid::from_u128(5))] {
        client.set_notifications_from_menu(
            SettingTarget::Channel(id),
            mute.clone(),
            Some(done(id)),
        );
        wait("the answer's notice", || {
            notices.lock().extend(client.take_notices());
            notices.lock().len() == count
        });
    }
    let notices = notices.into_inner();
    assert!(
        matches!(
            notices.as_slice(),
            [Notice::Failed { failed: "Nicht gespeichert.", .. }, saved]
                if *saved == done(Uuid::from_u128(5))
        ),
        "{notices:?}"
    );
}

/// A read row as `GET /messages/unread` and the marks answer it.
fn read_row(channel: u128, read: Option<i64>, joined: &str) -> serde_json::Value {
    serde_json::json!({
        "channel_id": Uuid::from_u128(channel), "server_id": Uuid::from_u128(6),
        "read_message_id": read.map(|r| Uuid::from_u128(1000 + r as u128)),
        "read_at": "2026-12-17T10:00:00Z", "read_order": read,
        "membership_at": joined, "latest_order": 10,
        "suppress_everyone": false, "content_hidden": false,
        "unread_count": read.map_or(10, |r| 10 - r), "mention_count": 0,
    })
}

const JOINED: &str = "2026-10-01T00:00:00Z";
const REJOINED: &str = "2026-12-01T00:00:00Z";

/// "Als gelesen markieren" with "Rückgängig" (GEL-225): the notice holds
/// the positions the answer moved, as they were before; undone, they come
/// back as the server answers, even though they are behind.
#[test]
fn a_mark_read_is_undone_to_the_positions_before() {
    let (url, seen) = routes(|line| {
        if line.starts_with("PUT /api/servers/00000000-0000-0000-0000-000000000006/read ") {
            let rows = [
                read_row(2, Some(10), JOINED),
                // Joined again since: no position to go back to.
                read_row(3, Some(10), REJOINED),
                // Not known here: left as it is.
                read_row(4, Some(10), JOINED),
                // Did not move.
                read_row(5, Some(9), JOINED),
            ];
            ("200 OK", serde_json::json!(rows).to_string())
        } else if line.starts_with("PUT /api/messages/read-restore ") {
            (
                "200 OK",
                serde_json::json!([read_row(2, Some(3), JOINED)]).to_string(),
            )
        } else {
            ("200 OK", "[]".to_owned())
        }
    });
    let client = Client::new(&url).unwrap();
    let cached = [
        read_row(2, Some(3), JOINED),
        read_row(3, Some(8), JOINED),
        read_row(5, Some(9), JOINED),
    ];
    client.write(|s| {
        s.replace_read_states(cached.map(|r| serde_json::from_value(r).unwrap()).to_vec())
    });
    client.mark_read_with_undo(
        ReadTarget::Server(Uuid::from_u128(6)),
        "Wohnzimmer als gelesen markiert".into(),
    );
    let notices = parking_lot::Mutex::new(Vec::new());
    wait("the notice", || {
        notices.lock().extend(client.take_notices());
        !notices.lock().is_empty()
    });
    let position = |channel, read_order| ReadPosition {
        channel_id: Uuid::from_u128(channel),
        read_order,
    };
    let before = vec![position(2, Some(3)), position(3, None)];
    assert_eq!(
        notices.into_inner(),
        [Notice::Undoable {
            text: "Wohnzimmer als gelesen markiert".into(),
            undo: crate::Undo::Read(before.clone()),
        }]
    );
    let read = |channel| client.with_state(|s| s.read[&Uuid::from_u128(channel)].read_order);
    assert_eq!(read(2), Some(10));

    client.restore_read(&before);
    wait("the position back", || read(2) == Some(3));
    assert!(
        seen.lock()
            .iter()
            .any(|l| l.starts_with("PUT /api/messages/read-restore ")),
        "{:?}",
        seen.lock()
    );
    // Nothing to put back: no request.
    let asked = seen.lock().len();
    client.restore_read(&[]);
    assert_eq!(seen.lock().len(), asked);
}

/// "Als ungelesen markieren" (GEL-225) takes the answer as it is, behind
/// the position held; a refusal says the read status was not saved.
#[test]
fn mark_unread_moves_the_position_back() {
    let (url, _) = routes(|line| {
        if line.starts_with("PUT /api/channels/00000000-0000-0000-0000-000000000002/unread ") {
            ("200 OK", read_row(2, Some(3), JOINED).to_string())
        } else {
            (
                "404 Not Found",
                r#"{"error":"not_found","message":"weg"}"#.to_owned(),
            )
        }
    });
    let client = Client::new(&url).unwrap();
    client.write(|s| {
        s.replace_read_states(vec![
            serde_json::from_value(read_row(2, Some(10), JOINED)).unwrap(),
        ])
    });
    client.mark_unread(Uuid::from_u128(2), Uuid::from_u128(1004));
    let read = || client.with_state(|s| s.read[&Uuid::from_u128(2)].read_order);
    wait("the position back", || read() == Some(3));

    client.mark_unread(Uuid::from_u128(9), Uuid::from_u128(1004));
    let notices = parking_lot::Mutex::new(Vec::new());
    wait("the error", || {
        notices.lock().extend(client.take_notices());
        !notices.lock().is_empty()
    });
    assert!(
        matches!(
            notices.lock().as_slice(),
            [Notice::Failed {
                failed: "Lesestatus nicht gespeichert.",
                ..
            }]
        ),
        "{:?}",
        notices.lock()
    );
}

/// Waiting to retry a failed round is not `busy` (the sidebar's retry
/// button would read "Wird geladen…") and does not keep the client alive.
#[test]
fn a_recovery_retry_waits_idle_and_lets_the_client_go() {
    let (url, seen) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.ensure_gateway();
    client.schedule_recovery(false);
    let start = std::time::Instant::now();
    while seen.lock().is_empty() || client.busy() {
        assert!(start.elapsed() < Duration::from_secs(2), "still busy");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(client.inner.recovery.lock().retry > 1, "no retry waiting");
    let weak = client.weak();
    drop(client);
    // The finished round's task lets go a moment after `busy` drops;
    // the retry waits a whole second.
    let start = std::time::Instant::now();
    while weak.upgrade().is_some() {
        assert!(start.elapsed() < Duration::from_millis(500), "still alive");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `err server_blocked` (`applyServerBlocked`): the server stays listed,
/// marked, its view goes, and a toast says why; a repeat says nothing.
#[test]
fn a_blocked_server_is_marked_with_one_notice() {
    let (url, _) = broken_server();
    let client = Client::new(&url).unwrap();
    let server = Uuid::from_u128(7);
    signed_in(&client, Uuid::from_u128(5));
    client.write(|s| {
        s.servers = vec![
            serde_json::from_value(serde_json::json!({
                "id": server, "name": "Wohnzimmer", "owner_id": Uuid::from_u128(9),
                "icon_url": null, "created_at": "2026-10-01T00:00:00Z", "role": "member",
                "default_notify_level": "all", "afk_timeout_s": 900,
                "description": "", "join_approval": false, "join_message_required": false,
                "role_choice": false, "needs_rules": false,
                "adult": false, "adult_notice": false, "channel_notices": [],
                "permissions": [], "blocked": false, "member_permissions": [],
            }))
            .unwrap(),
        ];
        s.view = View {
            server: Some(server),
            channel: None,
        };
    });
    let blocked = || {
        client.on_gateway(GatewayEvent::Frame(ServerFrame::Err {
            e: "server_blocked".into(),
            r: None,
            s: Some(server),
            c: None,
        }))
    };
    blocked();
    assert!(client.with_state(|s| s.server(server).is_some_and(|v| v.blocked)));
    assert_eq!(client.with_state(|s| s.view), View::default());
    let notices = client.take_notices();
    assert_eq!(
        notices,
        [Notice::Blocked {
            server,
            text: "Dieser Server wurde vom Betreiber gesperrt.".into(),
        }]
    );
    blocked();
    assert!(client.take_notices().is_empty());
    assert_eq!(client.with_state(|s| s.servers.len()), 1);
}

/// `err kicked` / `err banned` (GEL-539): the toast names the server as
/// listed before it went; one the list never held keeps the general
/// sentence.
#[test]
fn a_removal_notice_names_the_server() {
    let german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let (url, _) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let listed = |id: u128, name: &str| -> crate::models::Server {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id), "name": name, "owner_id": Uuid::from_u128(9),
            "icon_url": null, "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "blocked": false, "member_permissions": [],
        }))
        .unwrap()
    };
    client.write(|s| s.servers = vec![listed(7, "Lounge"), listed(8, "Filmclub")]);
    let removed = |e: &str, server: u128| {
        client.on_gateway(GatewayEvent::Frame(ServerFrame::Err {
            e: e.into(),
            r: None,
            s: Some(Uuid::from_u128(server)),
            c: None,
        }))
    };
    removed("kicked", 7);
    removed("banned", 8);
    removed("kicked", 6);
    assert!(client.with_state(|s| s.servers.is_empty()));
    assert_eq!(
        client.take_notices(),
        [
            Notice::Kicked {
                server: Uuid::from_u128(7),
                text: "Du wurdest aus Lounge entfernt.".into(),
            },
            Notice::Banned {
                server: Uuid::from_u128(8),
                text: "Du wurdest in Filmclub gesperrt.".into(),
            },
            Notice::Kicked {
                server: Uuid::from_u128(6),
                text: "Du wurdest vom Server entfernt.".into(),
            },
        ]
    );
    drop(german);
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    client.write(|s| s.servers = vec![listed(7, "Lounge"), listed(8, "Filmclub")]);
    removed("kicked", 7);
    removed("banned", 8);
    assert_eq!(
        client.take_notices(),
        [
            Notice::Kicked {
                server: Uuid::from_u128(7),
                text: "You were removed from Lounge.".into(),
            },
            Notice::Banned {
                server: Uuid::from_u128(8),
                text: "You were banned from Filmclub.".into(),
            },
        ]
    );
}

/// A failed round is tried again while the socket is wanted.
#[test]
fn a_failed_recovery_round_is_retried() {
    let (url, seen) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.ensure_gateway();
    client.schedule_recovery(false);
    std::thread::sleep(Duration::from_millis(2_500));
    client.stop_gateway();
    let rounds = seen
        .lock()
        .iter()
        .filter(|l| l.starts_with("GET /api/servers "))
        .count();
    assert!(rounds >= 2, "{rounds} rounds");
}
/// Answers `GET /api/servers` with `list`, everything else with 500.
fn server_list(list: serde_json::Value) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = list.to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let body = body.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let answer = if head.starts_with("GET /api/servers ") {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                };
                let _ = stream.write_all(answer.as_bytes());
            });
        }
    });
    format!("http://{addr}")
}

/// A send the user's own block refuses (#619): the row goes without a
/// word and the DMs are read again, so the "blocked" bar shows.
#[test]
fn a_send_refused_by_the_users_block_leaves_no_failed_row() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let log = log.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let line = head.lines().next().unwrap_or("").to_owned();
                log.lock().push(line.clone());
                let json = |status: &str, body: &str| {
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let answer = if line.starts_with("GET /api/auth/session ") {
                    json("200 OK", r#"{"user":null,"csrf_token":"t"}"#)
                } else if line.starts_with("POST /api/channels/") {
                    json(
                        "403 Forbidden",
                        r#"{"error":"blocked","message":"blocked"}"#,
                    )
                } else {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                };
                let _ = stream.write_all(answer.as_bytes());
            });
        }
    });
    let client = Client::new(&format!("http://{addr}")).unwrap();
    let dm = Uuid::from_u128(5);
    signed_in(&client, dm);
    client.send_message(dm, "Hallo", None);
    let start = std::time::Instant::now();
    while !seen.lock().iter().any(|l| l.starts_with("GET /api/dms ")) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            seen.lock()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(client.with_state(|s| s.channels[&dm].pending.is_empty()));
}

fn listed(id: Uuid, name: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "name": name, "owner_id": Uuid::from_u128(9),
        "icon_url": null, "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "blocked": false, "member_permissions": [],
    })
}

/// `jn` (`applyDirectoryFrame`): the list is read again and a toast
/// names the new server.
#[test]
fn an_accepted_request_reads_the_list_and_names_the_server() {
    let keller = Uuid::from_u128(7);
    let url = server_list(serde_json::json!([
        listed(Uuid::from_u128(6), "Wohnzimmer"),
        listed(keller, "Modellbau-Keller"),
    ]));
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.on_gateway(GatewayEvent::Frame(ServerFrame::Joined { s: keller }));
    let start = std::time::Instant::now();
    let notices = loop {
        let notices = client.take_notices();
        if !notices.is_empty() {
            break notices;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "no notice");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(
        notices,
        [Notice::Joined {
            server: keller,
            text: "Du bist jetzt Mitglied von Modellbau-Keller.".into(),
        }]
    );
    assert!(client.with_state(|s| s.server(keller).is_some()));
}

/// A list without the server (or a failed read) says nothing.
#[test]
fn a_join_the_list_does_not_hold_says_nothing() {
    let url = server_list(serde_json::json!([listed(
        Uuid::from_u128(6),
        "Wohnzimmer"
    )]));
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.on_gateway(GatewayEvent::Frame(ServerFrame::Joined {
        s: Uuid::from_u128(7),
    }));
    let start = std::time::Instant::now();
    while !client.with_state(|s| s.servers_loaded) {
        assert!(start.elapsed() < Duration::from_secs(5), "list not read");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(50));
    assert!(client.take_notices().is_empty());
}

/// `jq`: the count is set and every frame counts as a change; no toast.
#[test]
fn a_queue_frame_sets_the_count() {
    let (url, seen) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let (home, other) = (Uuid::from_u128(7), Uuid::from_u128(8));
    let queue = |n| {
        client.on_gateway(GatewayEvent::Frame(ServerFrame::JoinRequests {
            s: home,
            n,
            w: None,
        }));
    };
    queue(3);
    queue(3);
    let count = client.with_state(|s| s.join_requests.get(&home).copied());
    assert_eq!(
        count,
        Some(crate::store::QueueCount {
            pending: 3,
            changes: 2
        })
    );
    assert!(client.with_state(|s| !s.join_requests.contains_key(&other)));
    assert!(client.take_notices().is_empty());
    assert!(seen.lock().is_empty(), "{:?}", seen.lock());
    // A server that goes takes its count along.
    client.write(|s| s.forget_server(home));
    assert!(client.with_state(|s| s.join_requests.is_empty()));
}

/// `jq` with `w` announces new requests to join, once to each who asks
/// (GEL-146); one without only counts. Only who answers them counts them.
#[test]
fn a_queue_frame_announces_new_requests() {
    let (url, _seen) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let home = Uuid::from_u128(7);
    for text in [
        r#"{"op":"jq","s":"00000000-0000-0000-0000-000000000007","n":0}"#,
        r#"{"op":"jq","s":"00000000-0000-0000-0000-000000000007","n":1,"w":{"n":1,"u":{"id":"00000000-0000-0000-0000-000000000003","name":"Kai","username":"kai","avatar_url":null}}}"#,
        r#"{"op":"jq","s":"00000000-0000-0000-0000-000000000007","n":4,"w":{"n":3}}"#,
    ] {
        client.on_gateway(GatewayEvent::Frame(serde_json::from_str(text).unwrap()));
    }
    let mut seen = 0;
    let arrived = client.with_state(|s| s.join_requests_arrived.since(&mut seen));
    let said: Vec<_> = arrived
        .iter()
        .map(|(server, w)| (*server, w.n, w.u.as_ref().map(|u| u.name.as_str())))
        .collect();
    assert_eq!(said, [(home, 1, Some("Kai")), (home, 3, None)]);
    // No rights are known for the server: nothing waits for this account.
    assert_eq!(client.with_state(|s| s.open_join_requests(home)), 0);
}

/// `jd` announces the decline of the account's own request to join, once to
/// each who asks (GEL-150).
#[test]
fn a_decline_frame_announces_the_own_request() {
    let (url, _seen) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let frame = r#"{"op":"jd","s":"00000000-0000-0000-0000-000000000007","n":"Keller","u":"2026-12-29T10:00:00Z"}"#;
    client.on_gateway(GatewayEvent::Frame(serde_json::from_str(frame).unwrap()));
    let mut seen = 0;
    let arrived = client.with_state(|s| s.joins_declined.since(&mut seen));
    assert_eq!(arrived.len(), 1);
    assert_eq!(arrived[0].server, Uuid::from_u128(7));
    assert_eq!(arrived[0].name, "Keller");
    assert!(
        client
            .with_state(|s| s.joins_declined.since(&mut seen))
            .is_empty()
    );
}

/// `fl` sets a server's open-flag count, as `jq` does, without a toast;
/// `rh` adds its notice first in the list and toasts it once, even when
/// the frame comes twice (GEL-136).
#[test]
fn report_frames_set_the_flag_count_and_add_a_notice() {
    let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let (url, seen) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let home = Uuid::from_u128(7);
    client.on_gateway(GatewayEvent::Frame(ServerFrame::Flags { s: home, n: 2 }));
    assert_eq!(
        client.with_state(|s| s.flags.get(&home).copied()),
        Some(crate::store::QueueCount {
            pending: 2,
            changes: 1
        })
    );
    assert!(client.take_notices().is_empty());

    let notice = |id: u128, kind: &str, name: &str| -> ReportNotice {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id), "target_kind": kind, "target_name": name,
            "created_at": "2026-12-16T10:00:00Z"
        }))
        .unwrap()
    };
    client.write(|s| s.report_notices = vec![notice(20, "server", "Filmclub")]);
    let handled = notice(21, "message", "Jonas");
    for _ in 0..2 {
        client.on_gateway(GatewayEvent::Frame(ServerFrame::ReportHandled {
            n: handled.clone(),
        }));
    }
    let ids: Vec<Uuid> = client.with_state(|s| s.report_notices.iter().map(|n| n.id).collect());
    assert_eq!(ids, [Uuid::from_u128(21), Uuid::from_u128(20)]);
    let toasts = client.take_notices();
    assert!(
        matches!(toasts.as_slice(), [Notice::Info(text)]
            if text == "Deine Meldung zur Nachricht von Jonas wurde bearbeitet."),
        "{toasts:?}"
    );
    assert!(seen.lock().is_empty(), "{:?}", seen.lock());
    client.write(|s| s.forget_server(home));
    assert!(client.with_state(|s| s.flags.is_empty()));
}

/// A fake API: the session route hands out a CSRF token, `answer`
/// gives status and body for the rest by request line, which is kept.
pub(super) fn routes(
    answer: impl Fn(&str) -> (&'static str, String) + Send + Sync + 'static,
) -> (String, Arc<parking_lot::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let answer = Arc::new(answer);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let (log, answer) = (log.clone(), answer.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let line = head.lines().next().unwrap_or("").to_owned();
                let (status, body) = if line.starts_with("GET /api/auth/session ") {
                    ("200 OK", r#"{"user":null,"csrf_token":"t"}"#.to_owned())
                } else {
                    log.lock().push(line.clone());
                    answer(&line)
                };
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            });
        }
    });
    (format!("http://{addr}"), seen)
}

pub(super) fn wait(what: &str, done: impl Fn() -> bool) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(5), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A message from someone blocked raises no notice; anyone else's does.
#[test]
fn a_blocked_author_raises_no_notice() {
    let (url, _) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let (home, channel) = (Uuid::from_u128(7), Uuid::from_u128(8));
    let blocked = Uuid::from_u128(2);
    client.write(|s| {
        s.blocks = Some(vec![BlockedUser {
            id: blocked,
            name: "Bob".into(),
            avatar_url: None,
            created_at: "2026-11-01T00:00:00Z".parse().unwrap(),
        }]);
    });
    let created = |n: u64, author: Uuid| EventFrame {
        t: EventKind::C,
        s: home,
        c: Some(channel),
        n,
        ep: None,
        i: Some(Uuid::from_u128(100 + n as u128)),
        d: Some(serde_json::json!({
            "id": Uuid::from_u128(100 + n as u128), "channel_id": channel,
            "author": {"id": author, "name": "Wer"},
            "content": "@everyone", "created_at": "2026-11-01T00:00:00Z",
            "mention_everyone": true, "revision": 1, "created_order": n,
        })),
        r: None,
        personal: crate::Personal::No,
    };
    client.on_gateway(GatewayEvent::Event(created(1, blocked)));
    assert!(client.take_notices().is_empty());
    client.on_gateway(GatewayEvent::Event(created(2, Uuid::from_u128(3))));
    let notices = client.take_notices();
    assert!(
        matches!(notices.as_slice(), [Notice::Message { .. }]),
        "{notices:?}"
    );
}

/// GEL-217: an edit that mentions me for the first time raises a notice as
/// a new mention does; any other edit raises none.
#[test]
fn an_edit_that_mentions_me_anew_raises_a_notice() {
    let (url, _) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let me = Uuid::from_u128(1);
    let (home, channel, message) = (Uuid::from_u128(7), Uuid::from_u128(8), Uuid::from_u128(9));
    let edited = |n: u64, now: &[Uuid]| EventFrame {
        t: EventKind::E,
        s: home,
        c: Some(channel),
        n,
        ep: None,
        i: Some(message),
        d: Some(serde_json::json!({
            "id": message, "channel_id": channel,
            "author": {"id": Uuid::from_u128(3), "name": "Ada"},
            "content": format!("<@{me}> hallo"), "created_at": "2026-11-01T00:00:00Z",
            "edited_at": "2026-11-01T00:05:00Z", "mentions": [me],
            "mention_everyone": false, "revision": n, "created_order": 1,
            "mentioned_now": now,
        })),
        r: None,
        personal: crate::Personal::No,
    };
    client.on_gateway(GatewayEvent::Event(edited(1, &[Uuid::from_u128(4)])));
    assert!(client.take_notices().is_empty());
    client.on_gateway(GatewayEvent::Event(edited(2, &[me])));
    let notices = client.take_notices();
    assert!(
        matches!(notices.as_slice(), [Notice::Message { message: m, .. }] if m.id == message),
        "{notices:?}"
    );
}

/// `k: "o"` (`isOwnerChange`): the list and that server's detail are
/// read again, since the caller's role may have moved too.
#[test]
fn an_ownership_move_reads_the_server_again() {
    let (url, seen) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let home = Uuid::from_u128(7);
    let event = |k: &str| EventFrame {
        t: EventKind::E,
        s: home,
        c: None,
        n: 1,
        ep: None,
        i: None,
        d: Some(serde_json::json!({"k": k, "owner_id": Uuid::from_u128(1)})),
        r: None,
        personal: crate::Personal::No,
    };
    client.on_gateway(GatewayEvent::Event(event("o")));
    let detail = format!("GET /api/servers/{home} HTTP/1.1");
    wait("no refetch", || {
        let seen = seen.lock();
        seen.iter().any(|l| l == "GET /api/servers HTTP/1.1") && seen.contains(&detail)
    });
    // Another server-level edit reads nothing here.
    seen.lock().clear();
    client.on_gateway(GatewayEvent::Event(EventFrame { n: 2, ..event("z") }));
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !seen
            .lock()
            .iter()
            .any(|l| l.starts_with("GET /api/servers")),
        "{:?}",
        seen.lock()
    );
}

/// An "Alle Mitglieder" refusal raises its notice in the client, with
/// no page to say it: unless a newer write of the server was taken,
/// which holds its change; a write whose outcome is unknown says so
/// even then (GEL-452).
#[test]
fn a_member_permissions_refusal_is_said_unless_a_newer_write_was_taken() {
    let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let client = Client::new("http://127.0.0.1:9").unwrap();
    let server = Uuid::from_u128(1);
    let refused = || ApiError::Api {
        status: 403,
        code: "forbidden".into(),
        message: "x".into(),
        fields: serde_json::Value::Null,
        retry_after: None,
        request_id: None,
        scope: None,
        limit: None,
        measure: None,
    };
    let said = |client: &Client| {
        client
            .take_notices()
            .into_iter()
            .filter(|n| matches!(n, Notice::Failed { failed, .. } if *failed == "Server nicht gespeichert."))
            .count()
    };
    client.member_permissions_answered(server, 1, Err(refused()));
    assert_eq!(said(&client), 1, "a refusal alone");
    client.member_permissions_answered(server, 3, Ok(()));
    client.member_permissions_answered(server, 2, Err(refused()));
    assert_eq!(said(&client), 0, "older than one taken");
    client.member_permissions_answered(server, 2, Err(ApiError::timeout("10 s")));
    assert_eq!(said(&client), 1, "of unknown outcome");
    client.member_permissions_answered(server, 4, Err(refused()));
    assert_eq!(said(&client), 1, "newer than the one taken");
    assert!(client.with_state(|s| matches!(
        s.op(&format!("member_permissions:{server}:2")),
        Some(OpState::Failed(_))
    )));
}

/// Holds all of the client's workers until it drops, so no task runs
/// meanwhile; a failing test lets them go as well.
struct HeldWorkers(Arc<std::sync::Barrier>);

impl HeldWorkers {
    fn hold(client: &Client) -> Self {
        let workers = client.runtime().metrics().num_workers();
        let (started, held) = std::sync::mpsc::channel();
        let release = Arc::new(std::sync::Barrier::new(workers + 1));
        for _ in 0..workers {
            let (started, release) = (started.clone(), release.clone());
            client.runtime().spawn(async move {
                started.send(()).unwrap();
                release.wait();
            });
        }
        for _ in 0..workers {
            held.recv().unwrap();
        }
        Self(release)
    }
}

impl Drop for HeldWorkers {
    fn drop(&mut self) {
        self.0.wait();
    }
}

/// A role write reuses its op key (`delete_role:<id>`): it is pending
/// before its task runs, so a failure left from an earlier write is
/// never read as its answer (GEL-452).
#[test]
fn a_role_write_is_pending_before_its_task_runs() {
    let client = Client::new("http://127.0.0.1:9").unwrap();
    let (server, role) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let key = format!("delete_role:{role}");
    client.fail_op(
        &key,
        ApiError::network(crate::NetworkFault::Interrupted, "earlier"),
    );
    let _held = HeldWorkers::hold(&client);
    client.delete_role(server, role);
    let state = client.with_state(|s| s.op(&key).cloned());
    assert!(matches!(state, Some(OpState::Pending)), "{state:?}");
}

/// A friend request is pending before its task runs: the form takes a
/// request that is not pending for answered, and would never show the
/// refusal that comes later (GEL-650).
#[test]
fn a_friend_request_is_pending_before_its_task_runs() {
    let client = Client::new("http://127.0.0.1:9").unwrap();
    let _held = HeldWorkers::hold(&client);
    client.send_friend_request(crate::api::FriendTarget::Username("jonas".into()));
    let state = client.with_state(|s| s.op("friend_send").cloned());
    assert!(matches!(state, Some(OpState::Pending)), "{state:?}");
}

/// Commands whose op a form or a page waits for are pending when they
/// return: the failure of an earlier try is never read as the answer to
/// the new one (GEL-730).
#[test]
fn a_new_try_is_pending_before_its_task_runs() {
    use crate::friends::FriendAction;
    let (id, server) = (Uuid::from_u128(1), Uuid::from_u128(2));
    type Try<'a> = (String, &'a dyn Fn(&Client));
    let tries: [Try; 14] = [
        ("create_server".into(), &|c| {
            c.create_server("Werkstatt", None, None);
        }),
        ("dm".into(), &|c| c.start_dm(id)),
        ("join".into(), &|c| c.join_invite("abc")),
        ("login".into(), &|c| c.login("ada@example.org", "x")),
        ("register".into(), &|c| {
            c.register("ada@example.org", "x", "Ada", "ada");
        }),
        ("password".into(), &|c| c.change_password("x", "y", None)),
        (crate::SET_SERVER_TAG.into(), &|c| c.set_server_tag(None)),
        (format!("server:{server}"), &|c| c.refresh_server(server)),
        (format!("dm_load:{id}"), &|c| c.load_dm(id)),
        (format!("kick:{id}"), &|c| c.kick(server, id, String::new())),
        (format!("delete:{id}"), &|c| c.delete_message(id)),
        (format!("nickname:{id}"), &|c| c.remove_nickname(id)),
        (FriendAction::Accept.op(id), &|c| {
            c.friend_action(FriendAction::Accept, id);
        }),
        (format!("block:{id}"), &|c| c.block_user(id, "Ada")),
    ];
    let mut late = Vec::new();
    for (key, again) in tries {
        let client = Client::new("http://127.0.0.1:9").unwrap();
        client.fail_op(
            &key,
            ApiError::network(crate::NetworkFault::Interrupted, "earlier"),
        );
        let _held = HeldWorkers::hold(&client);
        again(&client);
        if !client.with_state(|s| matches!(s.op(&key), Some(OpState::Pending))) {
            late.push(key);
        }
    }
    assert!(late.is_empty(), "not pending on return: {late:?}");
}

/// A form forgets the last answer and sends again: the forgetting never
/// comes after the new try and takes its state away (GEL-730).
#[test]
fn a_cleared_op_is_gone_at_once() {
    let client = Client::new("http://127.0.0.1:9").unwrap();
    client.finish_op("create_server");
    let _held = HeldWorkers::hold(&client);
    client.clear_op("create_server");
    assert!(client.with_state(|s| s.op("create_server").is_none()));
}

/// A new role order is in the detail by the time its op is done, in the
/// positions the server answered, before the detail is read again
/// (GEL-317).
#[test]
fn a_role_order_is_in_the_detail_when_its_op_is_done() {
    let (url, seen) = routes(|line| {
        if line.starts_with("PUT /api/servers/") {
            let role = |n: u128, position: i32| {
                serde_json::json!({
                    "id": Uuid::from_u128(n), "server_id": Uuid::from_u128(7),
                    "name": format!("r{n}"), "color": "blue", "permissions": [],
                    "position": position, "created_at": "2026-10-01T00:00:00Z",
                })
            };
            (
                "200 OK",
                serde_json::json!([role(3, 0), role(2, 1)]).to_string(),
            )
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let server = Uuid::from_u128(7);
    let detail: ServerDetail = serde_json::from_value(serde_json::json!({
        "id": server, "name": "Filmclub", "owner_id": Uuid::from_u128(1), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "owner",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "member_permissions": [], "blocked": false,
        "categories": [], "channels": [], "members": [],
        "roles": ([2u128, 3].map(|n| serde_json::json!({
            "id": Uuid::from_u128(n), "server_id": server, "name": format!("r{n}"),
            "color": "blue", "permissions": [], "position": n as i32 - 2,
            "created_at": "2026-10-01T00:00:00Z",
        }))), "emoji": [],
    }))
    .unwrap();
    client.write(|s| {
        s.server_details.insert(server, detail);
    });
    let (a, b) = (Uuid::from_u128(2), Uuid::from_u128(3));
    client.reorder_roles(server, vec![b, a], 4);
    let key = format!("role_order:{server}:4");
    wait("the order's answer", || {
        client.with_state(|s| matches!(s.op(&key), Some(OpState::Done)))
    });
    let order = client.with_state(|s| crate::rank::role_order(s.detail(server).unwrap()));
    assert_eq!(order, [b, a]);
    assert!(
        seen.lock()
            .iter()
            .any(|l| l.starts_with(&format!("PUT /api/servers/{server}/roles/order "))),
        "{:?}",
        seen.lock()
    );
}

/// A role's copy is in the detail right below its source by the time its
/// op is done, before the detail is read again: the roles under the
/// source move down one place, as the server moves them (GEL-323).
#[test]
fn a_duplicate_is_in_the_detail_below_its_source() {
    let (url, _seen) = routes(|line| {
        if line.starts_with("POST /api/roles/") {
            (
                "201 Created",
                serde_json::json!({
                    "id": Uuid::from_u128(4), "server_id": Uuid::from_u128(7),
                    "name": "r2 (Kopie)", "color": "blue", "permissions": [],
                    "position": 1, "created_at": "2026-10-01T00:00:00Z",
                })
                .to_string(),
            )
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let server = Uuid::from_u128(7);
    let detail: ServerDetail = serde_json::from_value(serde_json::json!({
        "id": server, "name": "Filmclub", "owner_id": Uuid::from_u128(1), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "owner",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "member_permissions": [], "blocked": false,
        "categories": [], "channels": [], "members": [],
        "roles": ([2u128, 3].map(|n| serde_json::json!({
            "id": Uuid::from_u128(n), "server_id": server, "name": format!("r{n}"),
            "color": "blue", "permissions": [], "position": n as i32 - 2,
            "created_at": "2026-10-01T00:00:00Z",
        }))), "emoji": [],
    }))
    .unwrap();
    client.write(|s| {
        s.server_details.insert(server, detail);
    });
    client.duplicate_role(server, Uuid::from_u128(2), "r2 (Kopie)".into());
    let key = format!("create_role:{server}");
    wait("the copy's answer", || {
        client.with_state(|s| matches!(s.op(&key), Some(OpState::Done)))
    });
    let order = client.with_state(|s| crate::rank::role_order(s.detail(server).unwrap()));
    assert_eq!(order, [2, 4, 3].map(Uuid::from_u128));
}

/// Several members get a role in one write: the answer's holders are in
/// the detail's members by the time its op is done, before the detail is
/// read again, and someone the answer leaves out no longer holds it
/// (GEL-88).
#[test]
fn a_role_members_write_puts_the_holders_into_the_detail() {
    let (url, seen) = routes(|line| {
        if line.starts_with("POST /api/roles/") {
            (
                "200 OK",
                serde_json::json!({
                    "role_id": Uuid::from_u128(2),
                    "user_ids": [Uuid::from_u128(11), Uuid::from_u128(12)],
                })
                .to_string(),
            )
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let server = Uuid::from_u128(7);
    let role = Uuid::from_u128(2);
    let member = |n: u128, roles: &[u128]| {
        serde_json::json!({
            "user_id": Uuid::from_u128(n), "name": format!("m{n}"), "username": format!("m{n}"), "deactivated": false, "bot": false,
            "avatar_url": null,
            "joined_at": "2026-10-01T00:00:00Z", "status_text": null, "accent_color": null,
            "avatar_decoration": null, "role": "member",
            "role_ids": roles.iter().map(|r| Uuid::from_u128(*r)).collect::<Vec<_>>(),
        })
    };
    let detail: ServerDetail = serde_json::from_value(serde_json::json!({
        "id": server, "name": "Filmclub", "owner_id": Uuid::from_u128(1), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "owner",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "member_permissions": [], "blocked": false,
        "categories": [], "channels": [],
        "members": [member(11, &[]), member(12, &[3]), member(13, &[2, 3])],
        "roles": ([2u128, 3].map(|n| serde_json::json!({
            "id": Uuid::from_u128(n), "server_id": server, "name": format!("r{n}"),
            "color": "blue", "permissions": [], "position": n as i32 - 2,
            "created_at": "2026-10-01T00:00:00Z",
        }))), "emoji": [],
    }))
    .unwrap();
    client.write(|s| {
        s.server_details.insert(server, detail);
    });
    let (eleven, twelve) = (Uuid::from_u128(11), Uuid::from_u128(12));
    client.set_role_members(
        server,
        role,
        vec![eleven, twelve],
        vec![Uuid::from_u128(13)],
        6,
    );
    let key = format!("role_members:{role}:6");
    wait("the write's answer", || {
        client.with_state(|s| matches!(s.op(&key), Some(OpState::Done)))
    });
    let held: Vec<(u128, bool, usize)> = client.with_state(|s| {
        s.detail(server)
            .unwrap()
            .members
            .iter()
            .map(|m| {
                (
                    m.user_id.as_u128(),
                    m.role_ids.contains(&role),
                    m.role_ids.len(),
                )
            })
            .collect()
    });
    assert_eq!(held, [(11, true, 1), (12, true, 2), (13, false, 1)]);
    let line = format!("POST /api/roles/{role}/members ");
    assert!(
        seen.lock().iter().any(|l| l.starts_with(&line)),
        "{:?}",
        seen.lock()
    );
}

/// GEL-163: a role picked and handed back again before the first answer.
/// The two go one after the other, the role shows as last chosen all the
/// while, and that choice stands.
#[test]
fn the_last_choice_of_a_role_stands() {
    let (url, seen) = routes(|line| {
        let held = if line.starts_with("PUT /api/servers/") {
            vec![Uuid::from_u128(2)]
        } else {
            vec![]
        };
        if line.contains("/members/me/roles/") {
            (
                "200 OK",
                serde_json::json!({"user_id": Uuid::from_u128(5), "role_ids": held}).to_string(),
            )
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let (server, role) = (Uuid::from_u128(7), Uuid::from_u128(2));
    client.choose_role(server, role, true);
    client.choose_role(server, role, false);
    assert_eq!(
        client.with_state(|s| s.role_choices.get(&role).copied()),
        Some(false)
    );
    let key = format!("choose_role:{role}");
    wait("the last answer", || {
        client.with_state(|s| matches!(s.op(&key), Some(OpState::Done)))
    });
    assert!(client.with_state(|s| s.role_choices.is_empty()));
    let path = format!("/api/servers/{server}/members/me/roles/{role} HTTP/1.1");
    let sent: Vec<String> = seen
        .lock()
        .iter()
        .filter(|line| line.contains("/members/me/"))
        .cloned()
        .collect();
    assert_eq!(sent, [format!("PUT {path}"), format!("DELETE {path}")]);
}

/// A refused choice goes back to what the server says.
#[test]
fn a_refused_choice_of_a_role_goes_back() {
    let (url, seen) = routes(|line| {
        if line.contains("/members/me/roles/") {
            ("403 Forbidden", r#"{"error":"forbidden"}"#.to_owned())
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let (server, role) = (Uuid::from_u128(7), Uuid::from_u128(2));
    client.choose_role(server, role, true);
    let key = format!("choose_role:{role}");
    wait("the refusal", || {
        client.with_state(|s| matches!(s.op(&key), Some(OpState::Failed(_))))
    });
    assert!(client.with_state(|s| s.role_choices.is_empty()));
    let detail = format!("GET /api/servers/{server} ");
    wait("the server read again", || {
        seen.lock().iter().any(|line| line.starts_with(&detail))
    });
}

/// Request lines with the Cookie header the stand-in got for each.
type Seen = Arc<parking_lot::Mutex<Vec<(String, String)>>>;

/// A stand-in API for the late-401 tests: the session and sign-out
/// answer, the request whose line starts with `held` waits for the
/// returned sender, and every other request answers 401. It keeps each
/// request line with the Cookie header the server got.
fn held_stub(held: &'static str) -> (std::net::SocketAddr, Seen, std::sync::mpsc::Sender<()>) {
    use std::io::{Read, Write};
    use std::sync::mpsc;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    // Cookie header per request line, as the server got it.
    let seen = Arc::new(parking_lot::Mutex::new(Vec::<(String, String)>::new()));
    let log = seen.clone();
    let (release, gate) = mpsc::channel::<()>();
    let gate = Arc::new(parking_lot::Mutex::new(gate));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let (log, gate) = (log.clone(), gate.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let line = head.lines().next().unwrap_or("").to_owned();
                let cookie = head
                    .lines()
                    .find_map(|l| l.strip_prefix("cookie: "))
                    .unwrap_or("")
                    .to_owned();
                log.lock().push((line.clone(), cookie));
                let (status, body) = if line.starts_with("GET /api/auth/session ") {
                    ("200 OK", r#"{"user":null,"csrf_token":"t"}"#)
                } else if line.starts_with("POST /api/auth/logout ") {
                    ("200 OK", r#"{"csrf_token":"n"}"#)
                } else {
                    if line.starts_with(held) {
                        let _ = gate.lock().recv();
                    }
                    (
                        "401 Unauthorized",
                        r#"{"error":"unauthenticated","message":"x"}"#,
                    )
                };
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            });
        }
    });
    (addr, seen, release)
}

/// GEL-422: a request of a signed-out account whose 401 comes back
/// after the next account signed in leaves that account signed in; a
/// 401 to the next account's own request still ends its session.
#[test]
fn a_late_401_of_a_signed_out_account_spares_the_next_one() {
    let (addr, seen, release) = held_stub("GET /api/slow ");
    let client = Client::new(&format!("http://{addr}")).unwrap();
    // The client's own hook, counting the 401s the HTTP layer reports;
    // it reports before the request's answer is handed back.
    let reported = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (count, weak) = (reported.clone(), Arc::downgrade(&client.inner));
    client.http().set_unauthenticated_hook(Arc::new(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(inner) = weak.upgrade() {
            Client { inner }.signed_out_by_server();
        }
    }));
    let reports = || reported.load(std::sync::atomic::Ordering::SeqCst);
    let cookie_of = |path: &str| {
        seen.lock()
            .iter()
            .find(|(line, _)| line.starts_with(path))
            .map(|(_, cookie)| cookie.clone())
    };
    // Account A sends a request; its answer waits.
    client.http().restore_session_cookie("a");
    signed_in(&client, Uuid::from_u128(5));
    let http = client.http().clone();
    let late = client
        .runtime()
        .spawn(async move { http.get::<serde_json::Value>("/slow").await });
    wait("slow request not sent", || {
        cookie_of("GET /api/slow ").is_some()
    });
    assert_eq!(
        cookie_of("GET /api/slow ").as_deref(),
        Some("gelabber_session=a")
    );
    // A signs out, B signs in.
    client.logout();
    wait("not signed out", || {
        client.with_state(|s| matches!(s.op("logout"), Some(OpState::Done)))
    });
    client.http().restore_session_cookie("b");
    signed_in(&client, Uuid::from_u128(6));
    // Now A's request answers 401.
    release.send(()).unwrap();
    let answer = client.runtime().block_on(late).unwrap();
    assert!(answer.unwrap_err().is_unauthenticated());
    assert_eq!(reports(), 0, "the late 401 was reported for B");
    client.with_state(|s| {
        assert!(s.me().is_some(), "B was signed out");
        assert_eq!(s.session_ended, None);
    });
    // A 401 to B's own request is B's session ending.
    let http = client.http().clone();
    let own = client
        .runtime()
        .block_on(async move { http.get::<serde_json::Value>("/me").await });
    assert!(own.unwrap_err().is_unauthenticated());
    assert_eq!(reports(), 1);
    assert_eq!(
        cookie_of("GET /api/me ").as_deref(),
        Some("gelabber_session=b")
    );
    wait("B not signed out", || {
        client.with_state(|s| s.session_ended == Some(SessionEnd::Expired))
    });
    assert!(client.with_state(|s| s.me().is_none()));
}

/// GEL-422: account A asks for its deletion, signs out and B signs in
/// before the deletion's 401 comes back: that 401 was A's, and B stays
/// signed in.
#[test]
fn a_late_401_of_a_deletion_spares_the_next_account() {
    let (addr, seen, release) = held_stub("DELETE /api/me ");
    let client = Client::new(&format!("http://{addr}")).unwrap();
    client.http().restore_session_cookie("a");
    signed_in(&client, Uuid::from_u128(5));
    client.delete_account(
        DeleteConfirmation::Password("pw".into()),
        None,
        Deletion {
            keep_messages: true,
            due: None,
        },
    );
    wait("deletion not sent", || {
        seen.lock()
            .iter()
            .any(|(line, _)| line.starts_with("DELETE /api/me "))
    });
    client.logout();
    wait("not signed out", || {
        client.with_state(|s| matches!(s.op("logout"), Some(OpState::Done)))
    });
    client.http().restore_session_cookie("b");
    signed_in(&client, Uuid::from_u128(6));
    release.send(()).unwrap();
    // The deletion's task and whatever it starts are done.
    wait("the deletion's answer", || !client.busy());
    client.with_state(|s| {
        assert!(s.me().is_some(), "B was signed out");
        assert_eq!(s.session_ended, None);
    });
}

/// A deletion that went through signs this client out and asks the
/// login page for its notice; a 401 meanwhile is no expired session.
#[test]
fn a_deleted_account_signs_out_with_its_notice() {
    let (url, seen) = routes(|line| {
        if line.starts_with("DELETE /api/me ") {
            ("202 Accepted", r#"{"csrf_token":"n"}"#.to_owned())
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.write(|s| s.ops.insert("delete_account".into(), OpState::Pending));
    client.signed_out_by_server();
    std::thread::sleep(Duration::from_millis(50));
    assert!(client.with_state(|s| s.me().is_some() && s.session_ended.is_none()));
    // GEL-291: with a grace period the login page names its end.
    let due = chrono::DateTime::parse_from_rfc3339("2027-01-01T09:00:00Z")
        .unwrap()
        .to_utc();
    client.delete_account(
        DeleteConfirmation::Password("pw".into()),
        None,
        Deletion {
            keep_messages: true,
            due: Some(due),
        },
    );
    wait("not deleted", || {
        client.with_state(|s| s.account_closed == Some(AccountClosed::Deleted))
    });
    client.with_state(|s| {
        assert!(matches!(s.session, Session::Anonymous));
        assert!(s.session_ended.is_none());
        assert!(matches!(s.op("delete_account"), Some(OpState::Done)));
        assert_eq!(s.deletion_due, Some(due));
    });
    assert!(seen.lock().contains(&"DELETE /api/me HTTP/1.1".to_owned()));
}

/// GEL-287: a deactivation that went through signs this client out as a
/// deletion does, and the login page says the account is deactivated; a
/// 401 meanwhile is no expired session.
#[test]
fn a_deactivated_account_signs_out_with_its_notice() {
    let (url, seen) = routes(|line| {
        if line.starts_with("POST /api/me/deactivate ") {
            ("200 OK", r#"{"csrf_token":"n"}"#.to_owned())
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.write(|s| s.ops.insert("deactivate_account".into(), OpState::Pending));
    client.signed_out_by_server();
    std::thread::sleep(Duration::from_millis(50));
    assert!(client.with_state(|s| s.me().is_some() && s.session_ended.is_none()));
    client.deactivate_account(DeleteConfirmation::Password("pw".into()), None);
    wait("not deactivated", || {
        client.with_state(|s| s.account_closed == Some(AccountClosed::Deactivated))
    });
    client.with_state(|s| {
        assert!(matches!(s.session, Session::Anonymous));
        assert!(s.session_ended.is_none());
        assert!(matches!(s.op("deactivate_account"), Some(OpState::Done)));
    });
    assert!(
        seen.lock()
            .contains(&"POST /api/me/deactivate HTTP/1.1".to_owned())
    );
}

/// GEL-111: a status another device set in place of one whose end has
/// passed shows here with its own end; its removal takes the end along. A
/// member event, which names no end, leaves my account as it is.
#[test]
fn my_status_follows_another_device_with_its_end() {
    let (url, _) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let at = |hour: u32| -> crate::models::Timestamp {
        format!("2026-12-21T{hour}:00:00Z").parse().unwrap()
    };
    client.write(|s| {
        if let Session::Authenticated(me) = &mut s.session {
            me.status_text = Some("Im Zug".into());
            me.status_until = Some(at(18));
        }
    });
    let profile = |text: Option<&str>| {
        serde_json::json!({
            "user_id": Uuid::from_u128(1), "name": "Ich", "username": "ich", "avatar_url": null,
            "status_text": text, "status_emoji": null, "accent_color": null,
            "avatar_decoration": null,
        })
    };
    let shown = || client.with_state(|s| s.me().unwrap().status_at(at(19)));
    let send = |text: Option<&str>, until: Option<crate::models::Timestamp>| {
        let frame = serde_json::json!({"op": "pf", "p": profile(text), "u": until});
        client.on_gateway(GatewayEvent::Frame(serde_json::from_value(frame).unwrap()));
    };

    client.write(|s| s.apply_profile(&serde_json::from_value(profile(Some("Im Bus"))).unwrap()));
    assert_eq!(
        client.with_state(|s| s.me().unwrap().status_text.clone()),
        Some("Im Zug".to_owned())
    );

    for until in [Some(at(20)), None] {
        send(Some("Im Bus"), until);
        assert_eq!(shown().as_deref(), Some("Im Bus"), "{until:?}");
        assert_eq!(client.with_state(|s| s.me().unwrap().status_until), until);
    }
    send(None, None);
    assert_eq!(shown(), None);
}

/// GEL-102: a change while a profile is being read drops the answer from
/// before it, and the profile is read once more: for a change from a DM
/// (`pf`) and from a shared server (`k: "m"`).
#[test]
fn a_profile_changed_while_it_is_read_is_read_again() {
    let change = serde_json::json!({
        "user_id": Uuid::from_u128(2), "name": "Jonas", "username": "jonas", "avatar_url": null,
        "status_text": null, "status_emoji": null, "accent_color": null,
        "avatar_decoration": null,
    });
    let from_dm = serde_json::json!({"op": "pf", "p": change});
    rereads_after(GatewayEvent::Frame(
        serde_json::from_value(from_dm).unwrap(),
    ));
    rereads_after(GatewayEvent::Event(EventFrame {
        s: Uuid::from_u128(1),
        c: None,
        ep: None,
        n: 1,
        t: EventKind::E,
        i: Some(Uuid::from_u128(2)),
        d: Some(serde_json::json!({"k": "m", "profile": change})),
        r: None,
        personal: crate::Personal::No,
    }));
}

fn rereads_after(changed: GatewayEvent) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let client = Client::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let jonas = Uuid::from_u128(2);
    let (asked, reads) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap();
            if String::from_utf8_lossy(&buf[..n]).starts_with("GET /api/users/") {
                asked.send(stream).unwrap();
            } else {
                stream
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .unwrap();
            }
        }
    });
    let next = || reads.recv_timeout(Duration::from_secs(10)).unwrap();
    let answer = |mut stream: std::net::TcpStream, bio: Option<&str>| {
        let body = serde_json::json!({
            "id": jonas, "name": "Jonas", "username": "jonas", "deactivated": false,
            "avatar_url": null, "created_at": "2026-10-01T00:00:00Z", "bio": bio,
            "pronouns": null, "status_text": null, "accent_color": null, "banner_color": null,
            "banner_url": null, "avatar_decoration": null,
            "can_message": true, "can_friend": true, "operator": false, "mutual_servers": {"items": [], "more": 0},
            "mutual_friends": {"items": [], "more": 0},
        })
        .to_string();
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all((head + &body).as_bytes()).unwrap();
    };

    client.load_profile(jonas, None);
    let first = next();
    client.on_gateway(changed);
    answer(first, Some("Baut Brücken aus Holz."));
    let second = next();
    assert!(client.with_state(|s| s.profiles.is_empty()));
    answer(second, None);
    let done = Instant::now() + Duration::from_secs(10);
    while client.with_state(|s| s.profiles.is_empty()) {
        assert!(Instant::now() < done, "the second answer");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        client.with_state(|s| s.profiles[&(jonas, None)].bio.clone()),
        None
    );
}

/// GEL-111: a status set on another device while this one was offline
/// arrives with the next connection.
#[test]
fn a_reconnect_reads_the_account_again() {
    let (url, _) = routes(|request| {
        if request.starts_with("GET /api/me ") {
            (
                "200 OK",
                r#"{"id":"00000000-0000-0000-0000-000000000001","email":"ich@example.test","name":"Ich","username":"ich","username_chosen":true,"created_at":"2026-10-01T00:00:00Z","locale":"de","time_format":"auto","status_text":"Im Bus","status_emoji":"🚌","status_until":null}"#
                    .to_owned(),
            )
        } else {
            (
                "404 Not Found",
                r#"{"error":"not_found","message":"x"}"#.to_owned(),
            )
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.on_gateway(GatewayEvent::Ready);
    wait("the status set meanwhile", || {
        client.with_state(|s| {
            s.me()
                .is_some_and(|me| me.status_text.as_deref() == Some("Im Bus"))
        })
    });
}

/// The 401 that ends the session takes the reason the gateway's close
/// frame gave (GEL-83); a socket that opened again since forgets it,
/// and without one the session expired.
#[test]
fn a_session_end_keeps_the_reason_the_gateway_gave() {
    let (url, _) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.on_gateway(GatewayEvent::SessionEnded("password_changed".into()));
    client.signed_out_by_server();
    wait("signed out", || {
        client.with_state(|s| matches!(s.session, Session::Anonymous))
    });
    assert_eq!(
        client.with_state(|s| s.session_ended),
        Some(SessionEnd::PasswordChanged)
    );

    signed_in(&client, Uuid::from_u128(5));
    client.on_gateway(GatewayEvent::SessionEnded("signed_out".into()));
    // Another sign-in replaced the cookie: the socket opened again.
    client.on_gateway(GatewayEvent::Ready);
    client.signed_out_by_server();
    wait("signed out", || {
        client.with_state(|s| matches!(s.session, Session::Anonymous))
    });
    assert_eq!(
        client.with_state(|s| s.session_ended),
        Some(SessionEnd::Expired)
    );
}

/// `409 owns_servers` keeps the session and names the servers.
#[test]
fn a_deletion_refused_for_owned_servers_names_them() {
    let (url, _) = routes(|_| {
        (
            "409 Conflict",
            r#"{"error":"owns_servers","message":"x","servers":[{"id":"00000000-0000-0000-0000-000000000007","name":"Wohnzimmer","member_count":5}]}"#
                .to_owned(),
        )
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.delete_account(
        DeleteConfirmation::Password("pw".into()),
        None,
        Deletion {
            keep_messages: true,
            due: None,
        },
    );
    wait("not refused", || {
        client.with_state(|s| matches!(s.op("delete_account"), Some(OpState::Failed(_))))
    });
    client.with_state(|s| {
        let Some(OpState::Failed(error)) = s.op("delete_account") else {
            unreachable!()
        };
        assert_eq!(error.code(), "owns_servers");
        let owned = s.owned_servers.as_ref().unwrap();
        assert_eq!(owned[0].name, "Wohnzimmer");
        assert_eq!(owned[0].member_count, Some(5));
        assert!(s.me().is_some() && s.account_closed.is_none());
    });
}

/// "Abmelden" on another device: a row that is gone already only
/// refreshes the list. The export lands in the state.
#[test]
fn devices_and_the_export_land_in_the_state() {
    let (url, seen) = routes(|line| {
        if line.starts_with("DELETE /api/auth/sessions/") {
            (
                "404 Not Found",
                r#"{"error":"not_found","message":"x"}"#.to_owned(),
            )
        } else if line.starts_with("GET /api/auth/sessions ") {
            (
                "200 OK",
                r#"{"sessions":[{"id":"00000000-0000-0000-0000-000000000001","client":"desktop","os":"linux","created_at":"2026-11-01T18:00:00Z","last_used_at":"2026-11-10T19:02:00Z","current":true,"new":false}]}"#
                    .to_owned(),
            )
        } else if line.starts_with("POST /api/me/export ") {
            (
                "202 Accepted",
                r#"{"export":{"state":"pending","requested_at":"2026-11-11T10:00:00Z","finished_at":null,"expires_at":null,"size_bytes":null,"options":{"account":true,"messages":true,"files":true,"servers":true},"failure":null,"can_request_at":null},"mail":false,"max_bytes":1}"#
                    .to_owned(),
            )
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let other = Uuid::from_u128(2);
    client.revoke_device(other, "pw".into());
    let key = format!("revoke_device:{other}");
    wait("not revoked", || {
        client.with_state(|s| matches!(s.op(&key), Some(OpState::Done)))
    });
    client.with_state(|s| assert_eq!(s.devices.as_ref().unwrap().len(), 1));
    client.request_export(ExportOptions::default());
    wait("no export", || client.with_state(|s| s.export.is_some()));
    assert!(client.with_state(|s| s.export.as_ref().unwrap().building()));
    assert_eq!(
        seen.lock().clone(),
        [
            format!("DELETE /api/auth/sessions/{other} HTTP/1.1"),
            "GET /api/auth/sessions HTTP/1.1".to_owned(),
            "POST /api/me/export HTTP/1.1".to_owned(),
        ]
    );
}

/// "Beitreten" (`useJoinListing`): the server is in the list once the
/// op is done, and the list is read again after it.
#[test]
fn a_directory_join_puts_the_server_in_the_list() {
    use std::io::{Read, Write};
    let filmclub = Uuid::from_u128(7);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Arc<parking_lot::Mutex<Vec<String>>> = Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let log = log.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let line = head.lines().next().unwrap_or("").to_owned();
                log.lock().push(line.clone());
                let body = if line.starts_with("POST /api/directory/listings/") {
                    listed(filmclub, "Filmclub").to_string()
                } else if line.starts_with("GET /api/servers ") {
                    serde_json::json!([listed(filmclub, "Filmclub")]).to_string()
                } else {
                    "[]".to_owned()
                };
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            });
        }
    });
    let client = Client::new(&format!("http://{addr}")).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.join_listing(filmclub);
    let key = format!("join_listing:{filmclub}");
    let start = std::time::Instant::now();
    while !client.with_state(|s| matches!(s.op(&key), Some(OpState::Done))) {
        assert!(start.elapsed() < Duration::from_secs(5), "not joined");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(client.with_state(|s| s.server(filmclub).is_some()));
    while !seen
        .lock()
        .iter()
        .any(|l| l.starts_with("GET /api/servers "))
    {
        assert!(start.elapsed() < Duration::from_secs(5), "list not read");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        seen.lock()
            .iter()
            .any(|l| l == &format!("POST /api/directory/listings/{filmclub}/join HTTP/1.1"))
    );
}

/// GEL-114: a call that starts deafened over an open microphone opens
/// it again on undeafen, whatever an earlier call left muted.
#[test]
fn a_join_takes_the_mute_choice_under_deafen_along() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let tap = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
        if let ClientFrame::Sig { t, on, .. } = frame {
            tap.lock().push((*t, *on));
        }
    })));
    let wait_for = |count: usize| {
        let start = std::time::Instant::now();
        while sent.lock().len() < count {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                sent.lock()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let (server, channel) = (Uuid::from_u128(1), Uuid::from_u128(2));
    client.voice_join_flags(server, channel, Some((true, false)), false, false);
    client.voice_leave();
    wait_for(3);
    sent.lock().clear();
    client.voice_join_flags(server, channel, Some((false, true)), false, false);
    client.set_voice_deafened(false);
    // The leave goes through the same queue: once it is sent, nothing
    // the join or the undeafen asked for is still on its way.
    client.voice_leave();
    wait_for(6);
    assert_eq!(
        *sent.lock(),
        [
            (SigKind::J, None),
            (SigKind::M, Some(true)),
            (SigKind::D, Some(true)),
            (SigKind::M, Some(false)),
            (SigKind::D, Some(false)),
            (SigKind::L, None),
        ]
    );
    let me = client.with_state(|s| s.voice_self);
    assert!(!me.muted && !me.deafened);
}

/// GEL-84: a server that takes `speak` away while deafened mutes the
/// call; undeafening keeps the microphone closed.
#[test]
fn muted_while_deafened_stays_muted_after_undeafen() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let tap = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
        if let ClientFrame::Sig { t, on, .. } = frame {
            tap.lock().push((*t, *on));
        }
    })));
    let (server, channel) = (Uuid::from_u128(1), Uuid::from_u128(2));
    client.voice_join_flags(server, channel, Some((false, true)), false, false);
    client.set_voice_muted(true);
    client.set_voice_deafened(false);
    client.voice_leave();
    let start = std::time::Instant::now();
    while sent.lock().len() < 5 {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            sent.lock()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        *sent.lock(),
        [
            (SigKind::J, None),
            (SigKind::M, Some(true)),
            (SigKind::D, Some(true)),
            (SigKind::D, Some(false)),
            (SigKind::L, None),
        ]
    );
}

/// GEL-170: the microphone test mutes the seat for the others and leaves
/// the own choice alone. Only a change the others hear is sent: not a test
/// while muted anyway, nor an undeafen during it. A seat taken meanwhile
/// is muted too.
#[test]
fn a_microphone_test_mutes_the_seat_and_gives_it_back() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let tap = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
        if let ClientFrame::Sig { t, on, .. } = frame {
            tap.lock().push((*t, *on));
        }
    })));
    // A leave goes through the same queue: once it is sent, so is all that
    // was asked for before it.
    let until_left = || {
        client.voice_leave();
        let start = std::time::Instant::now();
        while sent.lock().last().is_none_or(|(t, _)| *t != SigKind::L) {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                sent.lock()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        std::mem::take(&mut *sent.lock())
    };
    let (server, channel) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let (join, leave) = ((SigKind::J, None), (SigKind::L, None));
    let muted = |on| (SigKind::M, Some(on));
    let deafened = |on| (SigKind::D, Some(on));

    client.voice_join_flags(server, channel, Some((false, false)), false, false);
    client.set_voice_test_muted(true);
    assert_eq!(until_left(), [join, muted(true), leave]);
    assert!(!client.with_state(|s| s.voice_self.muted), "the own choice");
    client.voice_join_flags(server, channel, None, false, false);
    client.set_voice_test_muted(false);
    assert_eq!(until_left(), [join, muted(true), muted(false), leave]);

    client.voice_join_flags(server, channel, Some((true, false)), false, false);
    client.set_voice_test_muted(true);
    client.set_voice_test_muted(false);
    assert_eq!(until_left(), [join, muted(true), leave], "muted anyway");

    client.voice_join_flags(server, channel, Some((false, true)), false, false);
    client.set_voice_test_muted(true);
    client.set_voice_deafened(false);
    client.set_voice_test_muted(false);
    assert_eq!(
        until_left(),
        [
            join,
            muted(true),
            deafened(true),
            deafened(false),
            muted(false),
            leave
        ]
    );
}

/// GEL-304: "Hierher holen" says `x` on its own join frame only, not on
/// the join a new socket sends again. A `vm` lets the seat go without
/// a leave and says where the call is; outside a call it says nothing.
#[test]
fn only_the_asked_join_takes_the_call_over_and_a_move_sends_no_leave() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let tap = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
        if let ClientFrame::Sig { t, c, x, .. } = frame {
            tap.lock().push((*t, *c, *x));
        }
    })));
    let wait_for = |count: usize| {
        let start = std::time::Instant::now();
        while sent.lock().len() < count {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                sent.lock()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let (server, sofa, kino) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
    let moved = GatewayEvent::Frame(ServerFrame::VoiceMoved { s: server, c: kino });

    // Outside a call: noted, no notice.
    client.on_gateway(moved.clone());
    let start = std::time::Instant::now();
    while !client.with_state(|s| s.voice_moved) {
        assert!(start.elapsed() < Duration::from_secs(5), "the move noted");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(client.take_notices().is_empty());

    client.voice_join_flags(server, sofa, None, true, false);
    wait_for(1);
    client.on_gateway(GatewayEvent::Ready);
    wait_for(2);
    client.on_gateway(moved);
    // The next join runs after the move: a seat still held would be
    // left first.
    client.voice_join(server, kino);
    wait_for(3);
    assert_eq!(
        *sent.lock(),
        [
            (SigKind::J, sofa, true),
            (SigKind::J, sofa, false),
            (SigKind::J, kino, false),
        ]
    );
    assert_eq!(
        client.take_notices(),
        [Notice::Info(gelabber_i18n::voice::call_moved_away().into())]
    );
}

/// GEL-322: "Anrufen" rings with its own join frame only, not with the join
/// a new socket sends again. How the others answer is kept for this call,
/// and `call_closed` ends it without a leave and says so.
#[test]
fn a_call_rings_once_and_ends_when_the_server_closes_it() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let tap = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
        if let ClientFrame::Sig { t, s, c, ring, .. } = frame {
            tap.lock().push((*t, *s, *c, *ring));
        }
    })));
    let dm = Uuid::from_u128(1);
    let answers = GatewayEvent::Frame(ServerFrame::CallAnswers {
        c: dm,
        left: 30_000,
        people: [(Uuid::from_u128(2), CallAnswer::Ringing)].into(),
    });
    let answered = || client.with_state(|s| s.call_answers(dm).map(|a| a.people.len()));

    client.voice_join_flags(dm, dm, None, false, true);
    wait("the call", || sent.lock().len() == 1);
    client.on_gateway(answers.clone());
    assert_eq!(answered(), Some(1));
    client.on_gateway(GatewayEvent::Ready);
    wait("the seat again", || sent.lock().len() == 2);

    client.on_gateway(GatewayEvent::Frame(ServerFrame::VoiceRemoved {
        s: dm,
        c: dm,
        to: None,
        r: Some(RemovalReason::CallClosed),
    }));
    wait("the end", || {
        client.with_state(|s| s.voice_self.channel.is_none())
    });
    assert_eq!(answered(), None);
    // Joined again without calling: the last call's answers are gone, and
    // a seat still held would have been left first.
    client.voice_join(dm, dm);
    wait("the next join", || sent.lock().len() == 3);
    assert_eq!(answered(), None);
    assert_eq!(
        *sent.lock(),
        [true, false, false].map(|ring| (SigKind::J, dm, dm, ring))
    );
    assert_eq!(
        client.take_notices(),
        [Notice::Info(gelabber_i18n::voice::call_closed().into())]
    );
}

/// GEL-145: a moderator's `vr` lets this device's seat go without a
/// leave and says why; a rejoin is not held back, and a `vr` for a seat
/// this device no longer holds says nothing.
#[test]
fn a_moderator_taking_the_seat_sends_no_leave_and_says_so() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let tap = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
        if let ClientFrame::Sig { t, c, .. } = frame {
            tap.lock().push((*t, *c));
        }
    })));
    let wait_for = |count: usize| {
        let start = std::time::Instant::now();
        while sent.lock().len() < count {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                sent.lock()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let (server, sofa, kino) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
    let voice = |id: Uuid, name: &str| {
        serde_json::json!({"id": id, "server_id": server, "limited": false,
            "role_ids": [], "category_id": null, "name": name, "kind": "voice",
            "created_at": "2026-10-01T00:00:00Z"})
    };
    let detail: ServerDetail = serde_json::from_value(serde_json::json!({
        "id": server, "name": "Filmclub", "owner_id": Uuid::from_u128(9), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "member_permissions": [], "blocked": false,
        "categories": [], "members": [], "roles": [],
        "channels": [voice(sofa, "Sofa"), voice(kino, "Kino")], "emoji": [],
    }))
    .unwrap();
    client.write(|s| {
        s.server_details.insert(server, detail);
    });
    let removed = |c, to| {
        GatewayEvent::Frame(ServerFrame::VoiceRemoved {
            s: server,
            c,
            to,
            r: None,
        })
    };

    client.voice_join(server, sofa);
    wait_for(1);
    // Not this device's seat: nothing changes.
    client.on_gateway(removed(kino, None));
    client.on_gateway(removed(sofa, None));
    let start = std::time::Instant::now();
    while client.with_state(|s| s.voice_self.channel.is_some()) {
        assert!(start.elapsed() < Duration::from_secs(5), "the seat goes");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!client.with_state(|s| s.voice_moved), "a rejoin may follow");
    // Moved: the call joins the new room after the seat went, no leave.
    client.voice_join(server, sofa);
    wait_for(2);
    client.on_gateway(removed(sofa, Some(kino)));
    client.voice_join(server, kino);
    wait_for(3);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        *sent.lock(),
        [(SigKind::J, sofa), (SigKind::J, sofa), (SigKind::J, kino)]
    );
    assert_eq!(
        client.take_notices(),
        [
            Notice::Info(gelabber_i18n::voice::moderator_disconnected_you("Sofa")),
            Notice::Info(gelabber_i18n::voice::moderator_moved_you("Kino")),
        ]
    );
}

/// GEL-198: moved as idle the user is away before the call joins the AFK
/// channel, and that channel does not keep them online.
#[test]
fn an_idle_move_goes_away_and_says_why() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let tap = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| match frame {
        // The pulses of the call come on their own clock.
        ClientFrame::Presence {
            st: Some(crate::models::PresenceStatus::Idle),
            ..
        } => tap.lock().push(frame.clone()),
        ClientFrame::Sig {
            t: SigKind::J, c, ..
        } => tap.lock().push(ClientFrame::Unsubscribe { s: *c, c: None }),
        _ => {}
    })));
    let (server, sofa, pause) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
    let listed: crate::models::Server = serde_json::from_value(serde_json::json!({
        "id": server, "name": "Filmclub", "owner_id": Uuid::from_u128(9), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_channel_id": pause, "afk_timeout_s": 300,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "member_permissions": [], "blocked": false,
    }))
    .unwrap();
    client.write(|s| s.servers = vec![listed]);
    let wait_for = |channel: Option<Uuid>| {
        let start = std::time::Instant::now();
        while client.with_state(|s| s.voice_self.channel) != channel {
            assert!(start.elapsed() < Duration::from_secs(5), "{channel:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    client.voice_join(server, sofa);
    wait_for(Some(sofa));
    assert!(client.with_state(State::call_keeps_online));
    client.on_gateway(GatewayEvent::Frame(ServerFrame::VoiceRemoved {
        s: server,
        c: sofa,
        to: Some(pause),
        r: Some(crate::models::RemovalReason::Afk),
    }));
    client.voice_join(server, pause);
    wait_for(Some(pause));
    assert!(!client.with_state(State::call_keeps_online));
    let start = std::time::Instant::now();
    while sent.lock().len() < 3 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    // The joins stand here as frames that name their channel.
    let join = |s| ClientFrame::Unsubscribe { s, c: None };
    assert_eq!(
        *sent.lock(),
        [
            join(sofa),
            ClientFrame::Presence {
                st: Some(crate::models::PresenceStatus::Idle),
                a: Some(false),
            },
            join(pause),
        ]
    );
    assert_eq!(
        client.take_notices(),
        [Notice::Info(gelabber_i18n::voice::call_moved_idle(
            gelabber_i18n::voice::call_voice_channel()
        ))]
    );
}

/// A watch between a dropped socket and the next one's join is not sent:
/// the gateway would refuse it as a failed join. The call resends its
/// watches once the join is confirmed.
#[test]
fn a_watch_waits_for_the_new_sockets_join() {
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let sent = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let tap = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
        if let ClientFrame::Sig { t, o, .. } = frame {
            tap.lock().push((*t, *o));
        }
    })));
    let wait_for = |count: usize| {
        let start = std::time::Instant::now();
        while sent.lock().len() < count {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                sent.lock()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let (server, channel) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let (early, late) = (Uuid::from_u128(3), Uuid::from_u128(4));
    client.voice_join(server, channel);
    wait_for(1);
    client.on_gateway(GatewayEvent::Status(GatewayStatus::Reconnecting));
    client.voice_watch(early, true);
    client.on_gateway(GatewayEvent::Status(GatewayStatus::Open));
    client.voice_watch(early, false);
    // The queue has run both before the new socket's join.
    std::thread::sleep(Duration::from_millis(100));
    client.on_gateway(GatewayEvent::Ready);
    client.voice_watch(late, true);
    wait_for(3);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        *sent.lock(),
        [
            (SigKind::J, None),
            (SigKind::J, None),
            (SigKind::W, Some(late))
        ]
    );
}

/// A conversation opened just before a sign-out leaves nothing in the
/// next account's state: its history is not fetched for it, and no
/// answer of the first account lands there (GEL-376). The server's
/// detail is held until the sign-out; the history would come after it.
#[test]
fn a_conversation_still_opening_at_sign_out_stays_out_of_the_next_account() {
    use std::io::{Read, Write};
    let server = Uuid::from_u128(7);
    let channel = Uuid::from_u128(8);
    let detail = format!("GET /api/servers/{server} ");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let (held_tx, held_rx) = std::sync::mpsc::channel::<()>();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let release_rx = Arc::new(parking_lot::Mutex::new(release_rx));
    {
        let seen = seen.clone();
        let detail = detail.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (seen, detail) = (seen.clone(), detail.clone());
                let (held_tx, release_rx) = (held_tx.clone(), release_rx.clone());
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let line = String::from_utf8_lossy(&buf[..n])
                        .lines()
                        .next()
                        .unwrap_or("")
                        .to_owned();
                    seen.lock().push(line.clone());
                    if line.starts_with(&detail) {
                        let _ = held_tx.send(());
                        let _ = release_rx.lock().recv();
                    }
                    let _ = stream.write_all(
                        b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                });
            }
        });
    }
    let client = Client::new(&format!("http://{addr}")).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.open_server_channel(server, channel);
    held_rx.recv().unwrap();
    client.write(|s| {
        s.reset_account();
        s.session = Session::Anonymous;
    });
    release_tx.send(()).unwrap();
    // The opening ends with the conversation's task.
    while !client.inner.opening.lock().is_empty() {
        std::thread::yield_now();
    }
    let history = format!("GET /api/channels/{channel}/messages");
    assert!(
        !seen.lock().iter().any(|line| line.starts_with(&history)),
        "history fetched for the next account: {:?}",
        seen.lock()
    );
    client.with_state(|s| {
        assert!(s.messages(channel).is_none(), "{:?}", s.messages(channel));
        assert_eq!(s.view, View::default());
    });
}

/// A view opened for an account that signed out before the view's task
/// ran stays out of the next account's state (GEL-376).
#[test]
fn a_view_queued_before_sign_out_is_not_shown_to_the_next_account() {
    let (url, _) = broken_server();
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let epoch = client.epoch();
    client.write(|s| {
        s.reset_account();
        s.session = Session::Anonymous;
    });
    let view = View {
        server: Some(Uuid::from_u128(7)),
        channel: Some(Uuid::from_u128(8)),
    };
    let shown = client.change_view(view, epoch);
    client.with_state(|s| {
        assert_eq!(s.view, View::default());
        assert!(s.last_server.is_none());
    });
    assert!(!shown);
}

/// A server's detail asked for by an account that signed out meanwhile
/// is neither requested nor recorded for the next one (GEL-376).
#[test]
fn an_op_of_a_signed_out_account_neither_runs_nor_records() {
    let (url, seen) = broken_server();
    let client = Client::new(&url).unwrap();
    let epoch = client.epoch();
    client.write(|s| s.reset_account());
    let id = Uuid::from_u128(7);
    let key = format!("server:{id}");
    let answer = client.block_on(client.op_in(epoch, &key, client.reload_server(id)));
    assert!(answer.is_none());
    assert!(client.with_state(|s| s.op(&key).is_none()));
    assert!(seen.lock().is_empty(), "{:?}", seen.lock());
}

/// Answers every write with the refusal for a role deleted or a member
/// gone in the meantime (`422`, `{field}: invalid`), the session with its
/// CSRF token and every other read with 500; keeps the request lines.
fn refusing_stale_ids(field: &'static str) -> (String, Arc<parking_lot::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let log = log.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let line = head.lines().next().unwrap_or("").to_owned();
                log.lock().push(line.clone());
                let answer = if line.starts_with("GET /api/auth/session ") {
                    let body = r#"{"user":null,"csrf_token":"t"}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else if line.starts_with("GET ") {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                } else {
                    let body = format!(
                        r#"{{"error":"validation_failed","message":"{field} invalid","fields":{{"{field}":"invalid"}}}}"#
                    );
                    format!(
                        "HTTP/1.1 422 Unprocessable Entity\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let _ = stream.write_all(answer.as_bytes());
            });
        }
    });
    (format!("http://{addr}"), seen)
}

/// A channel's access or a member's roles naming a role another admin
/// deleted in the meantime, or a channel's access naming a member who left
/// (GEL-99): the server is read again, so it no longer offers them
/// (GEL-135).
#[test]
fn a_refusal_for_a_deleted_role_reads_the_server_again() {
    let server = Uuid::from_u128(3);
    let gone = Uuid::from_u128(4);
    let channel = Uuid::from_u128(6);
    let user = Uuid::from_u128(7);
    type Send = Box<dyn Fn(&Client)>;
    let limited = |roles: Vec<Uuid>, members: Vec<Uuid>| ChannelLists {
        limited: Some(true),
        role_ids: Some(roles),
        member_ids: Some(members),
        ..ChannelLists::default()
    };
    let writes: [(&str, &'static str, Send); 4] = [
        (
            "PATCH /api/channels/",
            "role_ids",
            Box::new(move |c: &Client| {
                c.update_channel(
                    server,
                    channel,
                    ChannelPatch {
                        lists: limited(vec![gone], Vec::new()),
                        ..ChannelPatch::default()
                    },
                )
            }),
        ),
        (
            "PATCH /api/channels/",
            "member_ids",
            Box::new(move |c: &Client| {
                c.update_channel(
                    server,
                    channel,
                    ChannelPatch {
                        lists: limited(Vec::new(), vec![user]),
                        ..ChannelPatch::default()
                    },
                )
            }),
        ),
        (
            "POST /api/servers/",
            "role_ids",
            Box::new(move |c: &Client| {
                let client = c.clone();
                let new = NewChannel {
                    name: "neu".to_owned(),
                    kind: ChannelKind::Text,
                    category: None,
                    lists: limited(vec![gone], Vec::new()),
                    topic: None,
                    user_limit: None,
                    audio_quality: AudioQuality::Standard,
                    content_warning: None,
                    require_tag: false,
                    tags: Default::default(),
                };
                c.spawn(async move {
                    client.create_channel(server, new).await;
                })
            }),
        ),
        (
            "PUT /api/servers/",
            "role_ids",
            Box::new(move |c: &Client| c.set_member_roles(server, user, vec![gone], 1)),
        ),
    ];
    for (write, field, send) in writes {
        let (url, seen) = refusing_stale_ids(field);
        let client = Client::new(&url).unwrap();
        signed_in(&client, Uuid::from_u128(5));
        send(&client);
        let reload = format!("GET /api/servers/{server} ");
        let start = std::time::Instant::now();
        while !seen.lock().iter().any(|l| l.starts_with(&reload)) {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{write}: {:?}",
                seen.lock()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            seen.lock().iter().any(|l| l.starts_with(write)),
            "{:?}",
            seen.lock()
        );
    }
}

/// Holds the first read of `path` until `release` sends, after saying
/// on `held` that it arrived, and answers it with `stale`; every later
/// read gets `fresh`. Deletes answer `204`, the session its CSRF token, a
/// join by invite the server of `join.json`.
fn holding_first_read(
    path: &str,
    stale: String,
    fresh: String,
) -> (
    String,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (held_tx, held) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel::<()>();
    let first = Arc::new(parking_lot::Mutex::new(Some((held_tx, release_rx))));
    let read = format!("GET {path} ");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let (first, read) = (first.clone(), read.clone());
            let (stale, fresh) = (stale.clone(), fresh.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let line = head.lines().next().unwrap_or("").to_owned();
                let ok = |body: &str| {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let answer = if line.starts_with("GET /api/auth/session ") {
                    ok(r#"{"user":null,"csrf_token":"t"}"#)
                } else if line.starts_with(&read) {
                    let held = first.lock().take();
                    if let Some((held_tx, release_rx)) = held {
                        held_tx.send(()).unwrap();
                        release_rx.recv().unwrap();
                        ok(&stale)
                    } else {
                        ok(&fresh)
                    }
                } else if line.starts_with("POST /api/invites/") {
                    ok(include_str!("../../tests/fixtures/join.json"))
                } else if line.starts_with("DELETE ") {
                    "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".to_owned()
                } else {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                };
                let _ = stream.write_all(answer.as_bytes());
            });
        }
    });
    (format!("http://{addr}"), held, release)
}

/// A read of the server that reached the database before a delete was
/// saved (the gateway reads every loaded server after it connects) and
/// answers after the delete's own read does not bring the deleted
/// channel back (GEL-469).
#[test]
fn a_read_that_left_before_a_delete_does_not_bring_the_channel_back() {
    let raw = include_str!("../../tests/fixtures/server_detail.json");
    let with: ServerDetail = serde_json::from_str(raw).unwrap();
    let server = with.server.id;
    let channel = with.channels[0].id;
    let mut without: serde_json::Value = serde_json::from_str(raw).unwrap();
    without["channels"]
        .as_array_mut()
        .unwrap()
        .retain(|ch| ch["id"] != channel.to_string());
    let path = format!("/api/servers/{server}");
    let (url, held, release) = holding_first_read(&path, raw.to_owned(), without.to_string());
    let client = Client::new(&url).unwrap();
    client.write(|s| {
        s.server_details.insert(server, with);
    });
    let shows = |c: &Client| {
        c.with_state(|s| {
            s.server_details[&server]
                .channels
                .iter()
                .any(|ch| ch.id == channel)
        })
    };

    let reader = client.clone();
    let stale = std::thread::spawn(move || {
        let _ = reader.block_on(reader.reload_server(server));
    });
    held.recv_timeout(Duration::from_secs(5)).unwrap();

    client.delete_channel(server, channel);
    let start = Instant::now();
    while shows(&client) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "the delete's own read never answered"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    release.send(()).unwrap();
    stale.join().unwrap();
    assert!(!shows(&client), "the deleted channel came back");
}

/// A server left, lost or banned from while a read of it was on its way
/// does not come back when that read answers.
#[test]
fn a_read_that_left_before_the_server_was_forgotten_does_not_bring_it_back() {
    let raw = include_str!("../../tests/fixtures/server_detail.json");
    let detail: ServerDetail = serde_json::from_str(raw).unwrap();
    let server = detail.server.id;
    let path = format!("/api/servers/{server}");
    let (url, held, release) = holding_first_read(&path, raw.to_owned(), raw.to_owned());
    let client = Client::new(&url).unwrap();
    client.write(|s| {
        s.servers.push(detail.server.clone());
        s.server_details.insert(server, detail);
    });

    let reader = client.clone();
    let stale = std::thread::spawn(move || {
        let _ = reader.block_on(reader.reload_server(server));
    });
    held.recv_timeout(Duration::from_secs(5)).unwrap();
    client.write(|s| s.forget_server(server));

    release.send(()).unwrap();
    stale.join().unwrap();
    client.with_state(|s| {
        assert!(
            !s.server_details.contains_key(&server),
            "its detail came back"
        );
        assert!(
            !s.servers.iter().any(|v| v.id == server),
            "it is listed again"
        );
    });
}

/// What reads a list, for the failure message, and how it is started.
type ListRead = (&'static str, fn(&Client));

/// The read of every list after the gateway (re)connects.
fn recover(client: &Client) {
    signed_in(client, Uuid::from_u128(5));
    let this = client.clone();
    client.spawn(async move {
        this.recover().await;
    });
}

const THEMES: &str = "/api/me/themes/v2";

fn themes(revision: i64, active: &str) -> ThemeDocument {
    ThemeDocument {
        revision,
        active: active.into(),
        ..Default::default()
    }
}

fn themes_json(revision: i64, active: &str) -> String {
    serde_json::to_string(&themes(revision, active)).unwrap()
}

fn active_theme(client: &Client) -> String {
    client.with_state(|s| s.themes.as_ref().unwrap().active.clone())
}

/// Another device changed the themes while the socket was down: its `th`
/// reached nobody here, so the reconnect reads them (GEL-220).
#[test]
fn a_reconnect_shows_the_themes_changed_meanwhile() {
    let (url, _held, release) =
        holding_first_read(THEMES, themes_json(3, "nord"), themes_json(3, "nord"));
    release.send(()).unwrap();
    let client = Client::new(&url).unwrap();
    client.write(|s| s.themes = Some(themes(2, "dark")));
    recover(&client);
    wait("the themes were not read again", || {
        active_theme(&client) == "nord"
    });
}

/// A reconnect during a save does not replace what is being saved; a save
/// that fails, as on a conflict with the missed change, then shows it.
#[test]
fn a_reconnect_waits_for_a_themes_save_on_its_way() {
    let (url, held, release) =
        holding_first_read(THEMES, themes_json(3, "nord"), themes_json(3, "nord"));
    release.send(()).unwrap();
    let client = Client::new(&url).unwrap();
    client.write(|s| {
        s.themes = Some(themes(2, "dark"));
        s.ops.insert("themes".into(), OpState::Pending);
    });
    recover(&client);
    wait("the reconnect never ended", || !client.busy());
    assert!(held.try_recv().is_err(), "read during the save");
    assert_eq!(active_theme(&client), "dark");

    // This server answers every PUT with an error.
    client.save_themes(themes(2, "gruvbox"));
    wait("the missed change was never read", || {
        active_theme(&client) == "nord"
    });
}

/// A save that ended while the reconnect's read was on its way stays.
#[test]
fn a_reconnects_late_themes_do_not_undo_a_newer_save() {
    let (url, held, release) =
        holding_first_read(THEMES, themes_json(2, "dark"), themes_json(3, "nord"));
    let client = Client::new(&url).unwrap();
    client.write(|s| s.themes = Some(themes(2, "dark")));
    recover(&client);
    held.recv_timeout(Duration::from_secs(5)).unwrap();
    client.write(|s| s.themes = Some(themes(3, "nord")));
    release.send(()).unwrap();
    wait("the held read never ended", || !client.busy());
    assert_eq!(active_theme(&client), "nord");
}

/// A read of the server list that left before a join and answers after
/// the join's own read does not take the joined server off the list,
/// whichever read it was (GEL-642).
#[test]
fn a_list_read_that_left_before_a_join_does_not_drop_the_joined_server() {
    let joined: Server =
        serde_json::from_str(include_str!("../../tests/fixtures/join.json")).unwrap();
    let before = listed(Uuid::from_u128(6), "Wohnzimmer");
    let after = serde_json::json!([before, listed(joined.id, &joined.name)]);
    let reads: [ListRead; 3] = [
        ("the start", Client::bootstrap),
        ("a refresh", Client::refresh_servers),
        ("a connect", recover),
    ];
    let mut dropped = Vec::new();
    for (which, read) in reads {
        let stale = serde_json::json!([before]).to_string();
        let (url, held, release) = holding_first_read("/api/servers", stale, after.to_string());
        let client = Client::new(&url).unwrap();
        let shown = || client.with_state(|s| s.server(joined.id).is_some());
        read(&client);
        held.recv_timeout(Duration::from_secs(5)).unwrap();

        client.join_invite("abc");
        wait("the join's own read never answered", shown);

        release.send(()).unwrap();
        wait("the held read never ended", || !client.busy());
        if !shown() {
            dropped.push(which);
        }
    }
    assert!(dropped.is_empty(), "dropped by the read of {dropped:?}");
}

/// The same for the DM list: the older answer does not take a DM off it
/// that a later read brought (GEL-642).
#[test]
fn a_dm_list_read_answered_late_does_not_drop_a_newer_dm() {
    let after = include_str!("../../tests/fixtures/dms.json");
    let reads: [ListRead; 4] = [
        ("the start", Client::bootstrap),
        ("a connect", recover),
        ("a block", Client::blocks_changed),
        ("an accepted request", |client| {
            client.dm_requests_changed(Some(RequestNotice {
                k: RequestEvent::Accepted,
                u: FriendPerson {
                    id: Uuid::from_u128(5),
                    name: "Jonas".into(),
                    username: "jonas".into(),
                    avatar_url: None,
                    style: Default::default(),
                },
                c: None,
            }));
        }),
    ];
    let mut dropped = Vec::new();
    for (which, read) in reads {
        let (url, held, release) = holding_first_read("/api/dms", "[]".into(), after.into());
        let client = Client::new(&url).unwrap();
        let shown = || client.with_state(|s| !s.dms.is_empty());
        read(&client);
        held.recv_timeout(Duration::from_secs(5)).unwrap();

        client.blocks_changed();
        wait("the later read never answered", shown);

        release.send(()).unwrap();
        wait("the held read never ended", || !client.busy());
        if !shown() {
            dropped.push(which);
        }
    }
    assert!(dropped.is_empty(), "dropped by the read of {dropped:?}");
}

/// The instance caps a send or an edit met are said in one notice
/// (GEL-154); a send without them says nothing.
#[test]
fn dropped_mentions_are_said_after_a_send_and_an_edit() {
    let (url, _) = routes(|line| {
        let message = |content: &str, dropped: &str| {
            format!(
                r#"{{"id":"00000000-0000-0000-0000-000000000009","channel_id":"00000000-0000-0000-0000-000000000005","author":{{"id":"00000000-0000-0000-0000-000000000001","name":"Ich"}},"content":"{content}","created_at":"2026-11-01T00:00:00Z","edited_at":null,"revision":1,"created_order":1{dropped}}}"#
            )
        };
        if line.starts_with("POST /api/channels/") {
            (
                "201 Created",
                message("@everyone", r#","dropped_mentions":["everyone"]"#),
            )
        } else if line.starts_with("PATCH /api/messages/") {
            (
                "200 OK",
                message("viele", r#","dropped_mentions":["everyone","named"]"#),
            )
        } else {
            ("200 OK", message("still", ""))
        }
    });
    let client = Client::new(&url).unwrap();
    let dm = Uuid::from_u128(5);
    signed_in(&client, dm);
    client.send_message(dm, "@everyone", None);
    wait("the send's notice", || {
        !client.inner.notices.lock().is_empty()
    });
    assert_eq!(
        client.take_notices(),
        [Notice::Info(
            gelabber_i18n::chat::send_dropped_everyone().into()
        )]
    );
    client.edit_message(Uuid::from_u128(9), "viele", &Default::default());
    wait("the edit", || {
        client.with_state(|s| {
            s.op("edit:00000000-0000-0000-0000-000000000009") == Some(&OpState::Done)
        })
    });
    assert_eq!(
        client.take_notices(),
        [Notice::Info(format!(
            "{} {}",
            gelabber_i18n::chat::send_dropped_named(),
            gelabber_i18n::chat::send_dropped_everyone()
        ))]
    );
}

/// A mention as `GET /me/mentions` lists it (GEL-221).
fn mention(order: i64, kind: &str) -> serde_json::Value {
    let dm = kind == "dm";
    serde_json::json!({
        "message": {
            "id": Uuid::from_u128(500 + order as u128), "channel_id": Uuid::from_u128(7),
            "author": {"id": Uuid::from_u128(2), "name": "Jonas"},
            "content": format!("<@{}> Nummer {order}", Uuid::from_u128(1)),
            "created_at": "2026-12-17T10:00:00Z", "revision": 1, "created_order": order,
            "mentions": [Uuid::from_u128(1)],
        },
        "server_id": (!dm).then(|| Uuid::from_u128(6)),
        "server_name": (!dm).then_some("Wohnzimmer"),
        "channel_name": (!dm).then_some("allgemein"),
        "channel_kind": kind,
    })
}

/// The inbox's mentions (GEL-221): the newest page, then the next one
/// before the last entry's `created_order` until the server has no more;
/// opening again reads the newest page anew.
#[test]
fn mentions_page_on_before_the_last_entry() {
    let (url, seen) = routes(|line| {
        if line.starts_with("GET /api/me/mentions?limit=30 ") {
            let page = serde_json::json!({
                "mentions": [mention(9, "text"), mention(8, "voice")],
                "has_more": true,
            });
            ("200 OK", page.to_string())
        } else if line.starts_with("GET /api/me/mentions?before=8&limit=30 ") {
            let page = serde_json::json!({"mentions": [mention(3, "dm")], "has_more": false});
            ("200 OK", page.to_string())
        } else {
            ("404 Not Found", "{}".to_owned())
        }
    });
    let client = Client::new(&url).unwrap();
    client.load_mentions();
    wait("the first page", || {
        client.with_state(|s| s.mentions.loaded && s.mentions.loading.is_none())
    });
    let first = client.with_state(|s| {
        let m = &s.mentions.entries;
        (
            m.len(),
            m[0].server_name.clone(),
            m[1].channel_kind,
            m[0].message.created_order,
        )
    });
    assert_eq!(first, (2, Some("Wohnzimmer".into()), ChannelKind::Voice, 9));
    assert_eq!(client.with_state(|s| s.mentions.next_before()), Some(8));

    client.load_older_mentions();
    wait("the older page", || {
        client.with_state(|s| s.mentions.entries.len() == 3 && s.mentions.loading.is_none())
    });
    let dm = client.with_state(|s| s.mentions.entries[2].clone());
    assert_eq!((dm.channel_kind, dm.server_id), (ChannelKind::Dm, None));
    assert_eq!(client.with_state(|s| s.mentions.next_before()), None);
    // No more: nothing is asked.
    let asked = seen.lock().len();
    client.load_older_mentions();
    assert_eq!(seen.lock().len(), asked);
    assert!(client.with_state(|s| s.mentions.loading.is_none()));

    client.load_mentions();
    wait("the newest page again", || {
        client.with_state(|s| s.mentions.entries.len() == 2 && s.mentions.loading.is_none())
    });
    assert_eq!(
        seen.lock()
            .iter()
            .filter(|l| l.starts_with("GET /api/me/mentions?limit=30 "))
            .count(),
        2
    );
}

/// A failed read says which page to try again; what was read stays.
#[test]
fn a_failed_mentions_read_keeps_the_entries() {
    let (url, _) = routes(|line| {
        if line.starts_with("GET /api/me/mentions?limit=30 ") {
            let page = serde_json::json!({"mentions": [mention(9, "text")], "has_more": true});
            ("200 OK", page.to_string())
        } else {
            ("500 Internal Server Error", "{}".to_owned())
        }
    });
    let client = Client::new(&url).unwrap();
    client.load_mentions();
    wait("the first page", || {
        client.with_state(|s| s.mentions.loaded)
    });
    client.load_older_mentions();
    wait("the failure", || {
        client.with_state(|s| s.mentions.failed == Some(crate::store::MentionRead::Older))
    });
    assert_eq!(client.with_state(|s| s.mentions.entries.len()), 1);
}

/// GEL-281: another signed-in account takes over without a word to the
/// server: the jar holds its cookie, the last account's data is gone and
/// the session waits for its check; with none, the sign-in of one more
/// starts from an empty jar, so it ends no session of the others.
#[test]
fn another_account_takes_over_the_jar_and_nothing_else() {
    let (origin, seen) = broken_server();
    let client = Client::new(&origin).unwrap();
    client.http().restore_session_cookie("first");
    signed_in(&client, Uuid::from_u128(5));
    let epoch = client.with_state(|s| s.epoch());

    client.use_session(Some("second"));
    assert_eq!(client.http().session_cookie().as_deref(), Some("second"));
    client.with_state(|s| {
        assert_eq!(s.session, Session::Unknown);
        assert!(s.me().is_none());
        assert!(
            s.epoch() > epoch,
            "answers for the last account are dropped"
        );
    });

    client.use_session(None);
    assert_eq!(client.http().session_cookie(), None);
    assert_eq!(client.with_state(|s| s.session.clone()), Session::Anonymous);
    assert!(seen.lock().is_empty(), "the server is not asked");
}

/// GEL-351: a star shows at once; turned down, the list is again what the
/// server has.
#[test]
fn a_star_turned_down_goes_again() {
    let (url, seen) = routes(|line| {
        if line.starts_with("PUT ") {
            let full = r#"{"error":"gif_favourites_full","message":"Full"}"#;
            ("409 Conflict", full.to_owned())
        } else {
            ("200 OK", r#"{"gifs":[],"max":100}"#.to_owned())
        }
    });
    let client = Client::new(&url).unwrap();
    client.load_gif_favourites();
    wait("the list", || {
        client.with_state(|s| s.gif_favourites.is_some())
    });
    let gif: Gif = serde_json::from_value(serde_json::json!({
        "provider": "klipy", "slug": "katze--a1", "width": 200, "height": 150,
        "url": "https://static.klipy.com/katze.gif",
    }))
    .unwrap();
    client.star_gif(&gif, true);
    let kept = || client.with_state(|s| s.gif_favourites.as_ref().unwrap().kept(&gif).is_some());
    assert!(kept(), "the star waits for nobody");
    wait("the list again", || !kept());
    assert!(client.with_state(|s| matches!(s.op("gif_star"), Some(OpState::Failed(_)))));
    assert!(
        seen.lock()
            .contains(&"PUT /api/gifs/favourites/katze--a1 HTTP/1.1".to_owned())
    );
}

/// The dialog opens the newest server of the list once the server is
/// created, so the new one is in the list by then (GEL-115).
#[test]
fn a_created_server_is_listed_before_its_operation_is_done() {
    const NEW: Uuid = Uuid::from_u128(9);
    let (url, _) = routes(|_| {
        let detail = serde_json::json!({
            "id": NEW, "name": "Werkstatt", "owner_id": Uuid::from_u128(1), "icon_url": null,
            "created_at": "2026-12-22T00:00:00Z", "role": "owner", "default_notify_level": "all",
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "afk_timeout_s": 900, "permissions": [], "blocked": false, "member_permissions": [],
            "roles": [], "categories": [], "channels": [], "members": [], "emoji": [],
        });
        ("201 Created", detail.to_string())
    });
    let client = Client::new(&url).unwrap();
    // After each write: whether the new server is listed, once it is done.
    let done = Arc::new(parking_lot::Mutex::new(None));
    let (first, seen) = (done.clone(), client.clone());
    client.set_repaint(Arc::new(move || {
        let listed = seen.with_state(|s| {
            matches!(s.op("create_server"), Some(OpState::Done)).then(|| s.server(NEW).is_some())
        });
        let mut first = first.lock();
        *first = first.or(listed);
    }));
    client.create_server("Werkstatt", None, None);
    wait("the server", || done.lock().is_some());
    assert_eq!(*done.lock(), Some(true));
}
