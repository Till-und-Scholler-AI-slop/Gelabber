use super::*;

pub(super) fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

pub(super) fn message(n: u128, secs: i64, revision: i64) -> Message {
    Message {
        id: id(n),
        channel_id: id(100),
        author: Author {
            id: id(1),
            name: "Jonas".into(),
            avatar_url: None,
            deleted: false,
            bot: false,
            webhook: false,
        },
        content: format!("m{n}"),
        created_at: chrono::DateTime::from_timestamp(secs, 0).unwrap(),
        edited_at: None,
        revision,
        created_order: n as i64,
        attachments: vec![],
        reactions: vec![],
        gif: None,
        mentions: vec![],
        mention_everyone: false,
        mention_roles: vec![],
        reply: None,
        previews: vec![],
        nonce: None,
        poll: None,
        system: None,
        forward: None,
    }
}

#[test]
fn upsert_keeps_order_and_newest_revision() {
    let mut c = ChannelMessages::default();
    c.upsert(message(2, 20, 2));
    c.upsert(message(1, 10, 1));
    c.upsert(message(3, 30, 3));
    assert_eq!(
        c.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![id(1), id(2), id(3)]
    );
    let mut edited = message(2, 20, 5);
    edited.content = "neu".into();
    c.upsert(edited);
    let stale = message(2, 20, 4);
    c.upsert(stale);
    assert_eq!(c.get(id(2)).unwrap().content, "neu");
}

#[test]
fn nonce_confirms_pending_and_delete_marks_replies() {
    let mut c = ChannelMessages::default();
    let nonce = id(77);
    c.pending.push(PendingMessage {
        nonce,
        ..PendingMessage::new(id(100), "x".into(), chrono::Utc::now())
    });
    let mut original = message(1, 10, 1);
    original.nonce = Some(nonce);
    c.upsert(original);
    assert!(c.pending.is_empty());
    let mut reply = message(2, 20, 2);
    reply.reply = Some(Reply {
        id: id(1),
        deleted: false,
        author: Some(ReplyAuthor {
            id: id(1),
            name: "Jonas".into(),
            deleted: false,
            bot: false,
            webhook: false,
        }),
        excerpt: Some("m1".into()),
        has_attachment: false,
        voice_ms: None,
        has_gif: false,
        has_poll: false,
        joined: false,
    });
    c.upsert(reply);
    let mut edit = message(1, 10, 3);
    edit.content = "geändert ||geheim||".into();
    c.upsert(edit);
    assert_eq!(
        c.get(id(2))
            .unwrap()
            .reply
            .as_ref()
            .unwrap()
            .excerpt
            .as_deref(),
        Some("geändert ▒▒▒")
    );
    assert!(c.remove(id(1)));
    let quoted = c.get(id(2)).unwrap().reply.clone().unwrap();
    assert!(quoted.deleted && quoted.author.is_none());
}

fn page(messages: Vec<Message>) -> MessagePage {
    serde_json::from_value(serde_json::json!({
        "messages": messages,
        "has_more": false,
    }))
    .unwrap()
}

#[test]
fn live_rows_survive_a_racing_page() {
    let mut s = State::default();
    s.channel_mut(id(100)).loading = true;
    // Created live while the first page was requested.
    s.apply_message(message(3, 30, 3));
    s.channel_mut(id(100))
        .replace(page(vec![message(1, 10, 1), message(2, 20, 2)]));
    let ids = |s: &State| {
        s.channels[&id(100)]
            .messages
            .iter()
            .map(|m| m.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&s), vec![id(1), id(2), id(3)]);
    // A stale refetch read before 4 arrived: 2 was deleted meanwhile.
    s.apply_message(message(4, 40, 4));
    s.channel_mut(id(100))
        .merge_latest(page(vec![message(1, 10, 1), message(3, 30, 3)]));
    assert_eq!(ids(&s), vec![id(1), id(3), id(4)]);
    // Without overlap the page replaces everything but newer live rows.
    s.channel_mut(id(100))
        .merge_latest(page(vec![message(5, 50, 5)]));
    assert_eq!(ids(&s), vec![id(5)]);
}

/// Rows 1 and 2, then missed events, then 9 live: what the newest page
/// makes of them.
fn after_missed(newest: Vec<Message>) -> ChannelMessages {
    let mut c = ChannelMessages::default();
    c.replace(page(vec![message(1, 10, 1), message(2, 20, 2)]));
    c.missed();
    c.upsert(message(9, 90, 9));
    let mut newest = page(newest);
    newest.has_more = true;
    c.merge_latest(newest);
    c
}

fn shown(c: &ChannelMessages) -> Vec<Uuid> {
    c.messages.iter().map(|m| m.id).collect()
}

/// A row that came live after missed events does not show that the page
/// reaches the rows from before: with a hole between, those go.
#[test]
fn a_live_row_hides_no_hole_behind_missed_events() {
    let mut c = after_missed(vec![message(7, 70, 7), message(8, 80, 8)]);
    assert_eq!(shown(&c), [id(7), id(8), id(9)]);
    assert!(c.has_more, "3 to 6 load by scrolling up");
    // It all joins now: the next page keeps what is held.
    c.upsert(message(10, 100, 10));
    c.merge_latest(more(vec![message(9, 90, 9), message(10, 100, 10)]));
    assert_eq!(shown(&c), [id(7), id(8), id(9), id(10)]);

    let c = after_missed(vec![message(2, 20, 2), message(8, 80, 8)]);
    assert_eq!(shown(&c), [id(1), id(2), id(8), id(9)], "it reaches them");
    assert!(!c.has_more);
}

/// In a conversation without rows the page brings the older ones, and a
/// message still being sent stays.
#[test]
fn missed_events_in_an_empty_conversation_leave_older_rows_to_load() {
    let mut c = ChannelMessages::default();
    c.replace(page(vec![]));
    c.missed();
    c.upsert(message(9, 90, 9));
    let sending = PendingMessage::new(id(100), "x".into(), chrono::Utc::now());
    c.pending.push(sending);
    let mut newest = page(vec![message(8, 80, 8), message(9, 90, 9)]);
    newest.has_more = true;
    c.merge_latest(newest);
    assert_eq!(shown(&c), [id(8), id(9)]);
    assert!(c.has_more);
    assert_eq!(c.pending.len(), 1);
}

/// An older page whose messages a newer server shaped beyond reading
/// stops paging with the error row instead of asking for it forever.
#[test]
fn an_unreadable_older_page_stops_paging() {
    let mut c = ChannelMessages {
        loaded: true,
        has_more: true,
        loading_older: true,
        ..Default::default()
    };
    c.upsert(message(5, 50, 5));
    c.prepend(MessagePage {
        messages: vec![],
        has_more: true,
    });
    assert!(!c.loading_older);
    assert!(c.error.is_some());
    // A readable page goes on as before.
    c.error = None;
    c.prepend(page(vec![message(1, 10, 1)]));
    assert_eq!(c.oldest_cursor(), Some(message(1, 10, 1).cursor()));
    assert!(c.error.is_none() && !c.has_more);
}

/// An edit of a message older than the loaded window stays out while
/// older pages exist: paging would skip what lies between.
#[test]
fn an_edit_older_than_the_window_stays_out() {
    let mut s = State::default();
    let more = |messages| MessagePage {
        messages,
        has_more: true,
    };
    s.channel_mut(id(100)).loading = true;
    // Arrives while the first page is on its way.
    s.apply_message(message(1, 10, 2));
    s.channel_mut(id(100))
        .replace(more(vec![message(5, 50, 5), message(6, 60, 6)]));
    s.apply_message(message(2, 20, 3));
    let ids: Vec<Uuid> = s.channels[&id(100)].messages.iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![id(5), id(6)]);
    assert_eq!(
        s.channels[&id(100)].oldest_cursor(),
        Some(message(5, 50, 5).cursor())
    );
    // Without older pages it is simply part of the history.
    s.channel_mut(id(100)).has_more = false;
    s.apply_message(message(2, 20, 3));
    assert_eq!(s.channels[&id(100)].messages.len(), 3);
}

#[test]
fn a_voice_message_has_no_text_to_edit() {
    let mut voice = message(1, 1, 1);
    voice.content.clear();
    voice.attachments = vec![crate::Attachment::default()];
    assert!(voice.text_editable(), "a text can join a file");
    voice.attachments[0].voice = Some(crate::Voice::new(1_000, &[0; 100]));
    assert!(!voice.text_editable());
}

/// A delete that came before the page holding the message (first page
/// or an older one in flight) keeps it away.
#[test]
fn a_deleted_message_does_not_come_back_with_a_page() {
    let mut s = State::default();
    s.channel_mut(id(100)).loading = true;
    s.apply_delete(id(100), id(2));
    let ids = |s: &State| {
        s.channels[&id(100)]
            .messages
            .iter()
            .map(|m| m.id)
            .collect::<Vec<_>>()
    };
    s.channel_mut(id(100))
        .replace(page(vec![message(2, 20, 2), message(3, 30, 3)]));
    assert_eq!(ids(&s), vec![id(3)]);
    s.apply_delete(id(100), id(1));
    s.channel_mut(id(100))
        .prepend(page(vec![message(1, 10, 1)]));
    s.apply_message(message(2, 20, 4));
    assert_eq!(ids(&s), vec![id(3)]);
}

/// A server with voice channels Lounge (10), Kino (11) and Werkstatt
/// (12) and the members Ada … Eve (1 … 5), for the rail's calls.
fn calls_state() -> State {
    let mut s = State::default();
    let member = |n: u128, name: &str| {
        serde_json::json!({"user_id": id(n), "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
            "avatar_url": null,
            "joined_at": "2026-10-01T00:00:00Z", "role": "member", "role_ids": []})
    };
    let voice = |n: u128, name: &str| {
        serde_json::json!({"id": id(n), "server_id": id(1), "limited": false,
            "role_ids": [], "category_id": null, "name": name, "kind": "voice",
            "created_at": "2026-10-01T00:00:00Z"})
    };
    let detail: ServerDetail = serde_json::from_value(serde_json::json!({
        "id": id(1), "name": "Wohnzimmer", "owner_id": id(9), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "blocked": false, "member_permissions": [],
        "roles": [], "categories": [],
        "channels": [voice(10, "Lounge"), voice(11, "Kino"), voice(12, "Werkstatt")],
        "members": [member(1, "Ada"), member(2, "Bo"), member(3, "Cy"),
            member(4, "Dee"), member(5, "Eve")], "emoji": [],
    }))
    .unwrap();
    s.servers.push(detail.server.clone());
    s.server_details.insert(id(1), detail);
    s
}

fn seat(s: &mut State, user: u128, channel: u128) {
    s.voice
        .entry(id(1))
        .or_default()
        .insert(id(user), seat_in(id(channel)));
}

/// `railCalls`: one per occupied channel, a Live first, then the fuller.
#[test]
fn a_servers_calls_put_a_live_first_and_then_the_fuller_channel() {
    let mut s = calls_state();
    assert!(s.rail_calls(id(1)).is_empty());
    for user in 1..=3 {
        seat(&mut s, user, 10);
    }
    seat(&mut s, 4, 11);
    seat(&mut s, 5, 12);
    s.live.entry(id(1)).or_default().insert(id(12), vec![id(5)]);
    let calls = s.rail_calls(id(1));
    let channels: Vec<Uuid> = calls.iter().map(|c| c.channel).collect();
    assert_eq!(channels, [id(12), id(10), id(11)]);
    let live: Vec<bool> = calls.iter().map(|c| c.live).collect();
    assert_eq!(live, [true, false, false]);
    assert_eq!(calls[1].users, [id(1), id(2), id(3)]);
    // A Live left over from someone no longer seated marks nothing.
    s.live.entry(id(1)).or_default().insert(id(11), vec![id(1)]);
    assert!(!s.rail_calls(id(1))[2].live);
    // Another server's seats are not this one's.
    assert!(s.rail_calls(id(2)).is_empty());
}

/// `railCallLines`: the channel, up to three names sorted like the
/// sidebar, and the others counted.
#[test]
fn a_calls_line_names_three_people_and_counts_the_others() {
    let mut s = calls_state();
    for user in [5, 4, 3, 2, 1] {
        seat(&mut s, user, 10);
    }
    let calls = s.rail_calls(id(1));
    let (lines, more) = s.rail_call_lines(id(1), &calls);
    assert_eq!(
        lines,
        [RailCallLine {
            channel: "Lounge".into(),
            live_names: vec![],
            you_live: false,
            names: vec!["Ada".into(), "Bo".into(), "Cy".into()],
            more: 2,
            live: false,
        }]
    );
    assert_eq!(more, 0);
}

/// Who is live is named first, before the others (GEL-173); the
/// viewer only as `you_live`, which takes one of the three names.
#[test]
fn a_calls_line_names_who_is_live_first() {
    let mut s = calls_state();
    for user in [1, 2, 4, 5] {
        seat(&mut s, user, 10);
    }
    s.live.entry(id(1)).or_default().insert(id(10), vec![id(5)]);
    let calls = s.rail_calls(id(1));
    assert_eq!(calls[0].live_users, [id(5)]);
    let (lines, _) = s.rail_call_lines(id(1), &calls);
    assert_eq!(
        lines,
        [RailCallLine {
            channel: "Lounge".into(),
            live_names: vec!["Eve".into()],
            you_live: false,
            names: vec!["Ada".into(), "Bo".into()],
            more: 1,
            live: true,
        }]
    );

    // Bo is the one signed in, and live too.
    s.session = Session::Authenticated(Box::new(
        serde_json::from_value(serde_json::json!({
            "id": id(2), "email": "bo@example.test", "name": "Bo", "username": "bo", "username_chosen": true,
            "email_verified": true, "created_at": "2026-10-01T00:00:00Z",
            "locale": "de", "time_format": "auto",
        }))
        .unwrap(),
    ));
    s.live
        .entry(id(1))
        .or_default()
        .insert(id(10), vec![id(2), id(5)]);
    let calls = s.rail_calls(id(1));
    let (lines, _) = s.rail_call_lines(id(1), &calls);
    assert_eq!(
        (
            &lines[0].live_names,
            lines[0].you_live,
            &lines[0].names,
            lines[0].more
        ),
        (&vec!["Eve".to_owned()], true, &vec!["Ada".to_owned()], 1)
    );
}

#[test]
fn a_tooltip_lists_two_calls_and_counts_the_others() {
    let mut s = calls_state();
    seat(&mut s, 1, 10);
    seat(&mut s, 2, 11);
    seat(&mut s, 3, 12);
    s.live.entry(id(1)).or_default().insert(id(11), vec![id(2)]);
    let calls = s.rail_calls(id(1));
    let (lines, more) = s.rail_call_lines(id(1), &calls);
    let shown: Vec<(&str, bool)> = lines.iter().map(|l| (l.channel.as_str(), l.live)).collect();
    assert_eq!(shown, [("Kino", true), ("Lounge", false)]);
    assert_eq!(more, 1);
}

/// Without the server's detail there is nothing to name; a channel it
/// does not list has no line, a person it does not list is counted.
#[test]
fn a_calls_line_waits_for_the_detail_and_skips_what_it_does_not_list() {
    let mut s = calls_state();
    seat(&mut s, 1, 10);
    seat(&mut s, 77, 10);
    seat(&mut s, 2, 99);
    let calls = s.rail_calls(id(1));
    assert_eq!(calls.len(), 2);
    let (lines, more) = s.rail_call_lines(id(1), &calls);
    assert_eq!(
        lines,
        [RailCallLine {
            channel: "Lounge".into(),
            live_names: vec![],
            you_live: false,
            names: vec!["Ada".into()],
            more: 1,
            live: false,
        }]
    );
    assert_eq!(more, 0);
    s.server_details.clear();
    assert_eq!(s.rail_call_lines(id(1), &calls), (Vec::new(), 0));
}

/// GEL-173: the gateway sends a server's voice roster only to sockets
/// subscribed to it, so every listed server is, also one never opened.
#[test]
fn every_listed_server_is_subscribed_for_its_calls() {
    let mut s = calls_state();
    let mut other = s.servers[0].clone();
    other.id = id(2);
    s.servers.push(other);
    let keys: Vec<String> = s.desired_topics().iter().map(Topic::key).collect();
    assert!(keys.contains(&Topic::server(id(1)).key()));
    assert!(keys.contains(&Topic::server(id(2)).key()));
    // Its server topic only: channels are subscribed where it is open.
    assert_eq!(keys.len(), 2);
}

#[test]
fn last_server_stays_subscribed_and_reset_bumps_the_epoch() {
    let mut s = State::default();
    let (server, dm) = (id(1), id(2));
    s.last_server = Some(server);
    s.view = View {
        server: None,
        channel: Some(dm),
    };
    let keys: Vec<String> = s.desired_topics().iter().map(Topic::key).collect();
    assert!(keys.contains(&Topic::server(server).key()));
    assert!(keys.contains(&Topic::dm(dm).key()));
    s.forget_server(server);
    assert_eq!(s.last_server, None);
    let epoch = s.epoch;
    s.reset_account();
    assert_eq!(s.epoch, epoch + 1);
}

/// A voice channel has a chat (GEL-211): its events come like a text
/// channel's, whether or not the user sits in the room.
#[test]
fn every_channel_of_the_server_is_subscribed() {
    let mut s = State::default();
    let channel = |n: u128, kind: &str| {
        serde_json::json!({"id": id(n), "server_id": id(1), "limited": false,
            "role_ids": [], "category_id": null, "name": "kanal", "kind": kind,
            "created_at": "2026-10-01T00:00:00Z"})
    };
    let detail: ServerDetail = serde_json::from_value(serde_json::json!({
        "id": id(1), "name": "Wohnzimmer", "owner_id": id(9), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "blocked": false, "member_permissions": [],
        "roles": [], "categories": [], "members": [],
        "channels": [channel(100, "text"), channel(200, "voice")], "emoji": [],
    }))
    .unwrap();
    s.server_details.insert(id(1), detail);
    s.view = View {
        server: Some(id(1)),
        channel: None,
    };
    let keys: Vec<String> = s.desired_topics().iter().map(Topic::key).collect();
    assert!(keys.contains(&Topic::channel(id(1), id(100)).key()));
    assert!(keys.contains(&Topic::channel(id(1), id(200)).key()));
}

/// A blocked server stays listed, marked, without anything else of it;
/// a second block is no news.
#[test]
fn a_blocked_server_stays_listed_and_marked() {
    let mut s = State::default();
    let server = |n: u128, name: &str| -> Server {
        serde_json::from_value(serde_json::json!({
            "id": id(n), "name": name, "owner_id": id(9), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "blocked": false, "member_permissions": [],
        }))
        .unwrap()
    };
    s.servers = vec![server(1, "Wohnzimmer"), server(2, "Spieleabend")];
    let blocked = id(1);
    s.view = View {
        server: Some(blocked),
        channel: None,
    };
    s.last_server = Some(blocked);
    s.voice_self.server = Some(blocked);
    s.voice.insert(blocked, HashMap::new());
    assert!(s.mark_server_blocked(blocked));
    let names: Vec<&str> = s.servers.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["Wohnzimmer", "Spieleabend"]);
    assert!(s.servers[0].blocked && !s.servers[1].blocked);
    assert_eq!(s.view, View::default());
    assert_eq!(s.last_server, None);
    assert_eq!(s.voice_self, VoiceSelf::default());
    assert!(!s.voice.contains_key(&blocked));
    assert!(
        !s.desired_topics()
            .iter()
            .any(|t| t.key() == Topic::server(blocked).key())
    );
    assert!(!s.mark_server_blocked(blocked));
    // Not listed (yet): still news.
    assert!(s.mark_server_blocked(id(3)));
    assert_eq!(s.servers.len(), 2);
}

fn api(status: u16, code: &str, fields: serde_json::Value) -> ApiError {
    ApiError::api(status, code, String::new(), fields)
}

/// GEL-306: a send the missing connection stopped waits for it, a bind
/// whose answer was lost too (the server drops a repeated nonce), and an
/// answer is final.
#[test]
fn a_send_without_connection_waits_and_an_answer_is_final() {
    let at = chrono::Utc::now();
    let none = serde_json::Value::Null;
    for error in [
        ApiError::network(crate::NetworkFault::Interrupted, "connection reset"),
        ApiError::network(crate::NetworkFault::Unreachable, "connection refused"),
        api(408, "internal", none.clone()),
        api(502, "internal", none.clone()),
        api(503, "internal", none.clone()),
        api(504, "internal", none.clone()),
    ] {
        assert_eq!(
            SendStatus::after(error.clone(), at),
            SendStatus::Queued,
            "{error:?}"
        );
    }
    for (status, code) in [
        (403, "forbidden"),
        (422, "validation_failed"),
        (429, "rate_limited"),
        (500, "internal"),
        // The API asks the GIF service before it saves anything.
        (502, "upstream_unavailable"),
        (503, "upstream_quota"),
    ] {
        let error = api(status, code, none.clone());
        assert_eq!(
            SendStatus::after(error.clone(), at),
            SendStatus::Failed(SendError::Request { error, at }),
            "{status} {code}"
        );
    }
}

/// GEL-306: what the app keeps across a restart comes back queued (a
/// bind on its way too: the server recognises the nonce), failed ones as
/// they were, and one with files failed, naming them, with its text.
#[test]
fn a_kept_send_comes_back_queued_or_as_it_was_and_without_its_files() {
    let at = chrono::Utc::now();
    let jonas = ReplyAuthor {
        id: id(60),
        name: "Jonas".into(),
        deleted: false,
        bot: false,
        webhook: false,
    };
    let row = |n: u128, status: SendStatus| PendingMessage {
        nonce: id(n),
        status,
        reply: Some(ReplyTo {
            id: id(50),
            mention: n != 2,
            author: jonas.clone(),
        }),
        ..PendingMessage::new(id(100), format!("Nachricht {n}"), at)
    };
    let forbidden = api(403, "forbidden", serde_json::Value::Null);
    let mut with_files = row(3, SendStatus::Queued);
    with_files.stage = SendStage::Upload;
    with_files.files = ["a.png", "b.pdf"]
        .map(|name| OutgoingFile {
            filename: name.into(),
            content_type: "application/octet-stream".into(),
            data: std::sync::Arc::new(vec![1, 2, 3]),
            description: None,
            voice: None,
            spoiler: false,
        })
        .to_vec();
    let rows = [
        row(1, SendStatus::Queued),
        row(2, SendStatus::Sending),
        with_files,
        row(
            4,
            SendStatus::Failed(SendError::Request {
                error: forbidden.clone(),
                at,
            }),
        ),
    ];
    let kept: Vec<StoredSend> = rows.iter().map(PendingMessage::stored).collect();
    let json = serde_json::to_string(&kept).unwrap();
    let back: Vec<StoredSend> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, kept);
    let again: Vec<PendingMessage> = back.into_iter().map(PendingMessage::restored).collect();
    let files_lost = SendStatus::Failed(SendError::FilesLost(vec!["a.png".into(), "b.pdf".into()]));
    let refused = SendStatus::Failed(SendError::Request {
        error: forbidden,
        at,
    });
    assert_eq!(
        again.iter().map(|p| p.status.clone()).collect::<Vec<_>>(),
        [SendStatus::Queued, SendStatus::Queued, files_lost, refused]
    );
    assert_eq!(again[2].content, "Nachricht 3");
    assert!(again[2].files.is_empty());
    assert_eq!(
        (again[0].nonce, again[0].reply.clone(), again[0].channel_id),
        (
            id(1),
            Some(ReplyTo {
                id: id(50),
                mention: true,
                author: jonas.clone(),
            }),
            id(100)
        )
    );
    // GEL-228: the reply bar's switch comes back as it was, and a reply
    // kept before it existed mentions, as the server takes it.
    assert_eq!(again[1].reply.as_ref().map(|r| r.mention), Some(false));
    let mut before = serde_json::to_value(&kept[0]).unwrap();
    before.as_object_mut().unwrap().remove("reply_mention");
    before.as_object_mut().unwrap().remove("reply_author");
    let before: StoredSend = serde_json::from_value(before).unwrap();
    assert!(PendingMessage::restored(before).reply.unwrap().mention);
}

/// GEL-351: an unsent GIF keeps its text and what it shows.
#[test]
fn an_unsent_gif_survives_a_restart() {
    let gif: Gif = serde_json::from_value(serde_json::json!({
        "provider": "klipy", "slug": "katze--a1", "width": 200, "height": 150,
        "url": "https://static.klipy.com/katze.gif",
    }))
    .unwrap();
    let pick = GifPick {
        slug: "katze--a1".into(),
        query: "katze".into(),
    };
    let row = PendingMessage {
        gif: Some(PickedGif { pick, gif }),
        ..PendingMessage::new(id(100), "Schau mal".into(), chrono::Utc::now())
    };
    let json = serde_json::to_string(&row.stored()).unwrap();
    let back = PendingMessage::restored(serde_json::from_str(&json).unwrap());
    assert_eq!((back.content, back.gif), (row.content, row.gif));
}

/// The live echo of my own message settles the queued send it names.
#[test]
fn a_live_echo_settles_a_queued_send() {
    let mut c = ChannelMessages::default();
    c.pending.push(PendingMessage {
        nonce: id(77),
        status: SendStatus::Queued,
        ..PendingMessage::new(id(100), "x".into(), chrono::Utc::now())
    });
    let mut echo = message(1, 10, 1);
    echo.nonce = Some(id(77));
    c.upsert(echo);
    assert!(c.pending.is_empty());
}

#[test]
fn a_pending_send_names_its_stage_and_its_uploads() {
    let none = serde_json::Value::Null;
    assert_eq!(SendStage::Bind.failed(), "Nachricht nicht gespeichert.");

    let mut p = PendingMessage::new(id(100), "x".into(), chrono::Utc::now());
    p.files = vec![
        OutgoingFile {
            filename: "a.txt".into(),
            content_type: "text/plain".into(),
            data: Default::default(),
            description: None,
            voice: None,
            spoiler: false,
        };
        3
    ];
    p.stage = SendStage::Upload;
    p.uploaded = vec![id(1)];
    p.percent = 40;
    assert_eq!(p.upload_state(0), UploadState::Done);
    assert_eq!(p.upload_state(1), UploadState::Uploading { percent: 40 });
    assert_eq!(p.upload_state(2), UploadState::Waiting);
    assert!(p.uploading());
    // Waiting for the next try nothing goes up.
    p.status = SendStatus::Queued;
    assert_eq!(p.upload_state(0), UploadState::Done);
    assert_eq!(p.upload_state(1), UploadState::Waiting);
    assert!(p.uploading());
    // Failed on the second file: it stays going up, the third waits.
    p.status = SendStatus::Failed(SendError::Request {
        error: api(500, "internal", none.clone()),
        at: chrono::Utc::now(),
    });
    assert_eq!(p.upload_state(1), UploadState::Uploading { percent: 40 });
    assert_eq!(p.upload_state(2), UploadState::Waiting);
    assert!(!p.uploading());
    // A retry that uploads again keeps those that arrived before done.
    p.status = SendStatus::Sending;
    p.arrived = 2;
    p.uploaded.clear();
    p.stage = SendStage::Presign;
    p.percent = 0;
    assert_eq!(p.upload_state(0), UploadState::Uploading { percent: 0 });
    assert_eq!(p.upload_state(1), UploadState::Done);
    assert_eq!(p.upload_state(2), UploadState::Waiting);
    // All up, the message itself goes: too late to stop it.
    p.uploaded = vec![id(1), id(2), id(3)];
    p.stage = SendStage::Bind;
    assert!(!p.uploading());

    let rejected = api(
        422,
        "validation_failed",
        serde_json::json!({"attachment_ids.1": "mismatch"}),
    );
    assert_eq!(
        rejected_uploads(&rejected),
        Some(vec![(
            Some(1),
            "attachment_ids.1".into(),
            "mismatch".into()
        )])
    );
    let content = api(
        422,
        "validation_failed",
        serde_json::json!({"content": "too_long"}),
    );
    assert_eq!(rejected_uploads(&content), None);
    // The presign's complaint about the file is not a lost upload.
    let too_large = api(
        422,
        "validation_failed",
        serde_json::json!({"size": "too_long"}),
    );
    assert_eq!(rejected_uploads(&too_large), None);
    let wrong_size = api(
        422,
        "validation_failed",
        serde_json::json!({"size": "invalid"}),
    );
    assert_eq!(
        rejected_uploads(&wrong_size),
        Some(vec![(None, "size".into(), "invalid".into())])
    );
}

const MINUTE: i64 = 60_000;

fn live(u: Uuid, c: Uuid) -> VoiceEntry {
    VoiceEntry {
        u,
        c,
        m: false,
        d: false,
        s: true,
        ls: None,
        sm: false,
        sd: false,
        v: false,
        seat: None,
    }
}

// liveNotices.test.ts "which starts are new".
#[test]
fn a_start_is_new_and_the_same_live_again_is_not() {
    let (srv, lounge, ada) = (id(1), id(2), id(3));
    let mut starts = LiveStarts::default();
    assert!(starts.start(srv, lounge, ada, 0));
    assert!(!starts.start(srv, lounge, ada, 20 * MINUTE));
}

#[test]
fn a_live_from_a_roster_is_no_start_unless_its_event_follows_at_once() {
    let (srv, lounge, ada, bob) = (id(1), id(2), id(3), id(4));
    let mut starts = LiveStarts::default();
    starts.roster(srv, &[live(ada, lounge)], 0);
    // Opened while Ada was live: a start frame for it later is no news.
    assert!(!starts.start(srv, lounge, ada, LIVE_ROSTER_GRACE_MS));
    // The server can send the roster a moment before the start event.
    starts.roster(srv, &[live(bob, lounge)], MINUTE);
    assert!(starts.start(srv, lounge, bob, MINUTE + 300));
}

#[test]
fn a_restart_within_the_cooldown_after_the_end_is_not_new() {
    let (srv, lounge, ada) = (id(1), id(2), id(3));
    let mut starts = LiveStarts::default();
    assert!(starts.start(srv, lounge, ada, 0));
    // Live for half an hour: the cooldown runs from the end.
    starts.end(srv, lounge, ada, 30 * MINUTE);
    assert!(!starts.start(srv, lounge, ada, 39 * MINUTE));
    starts.end(srv, lounge, ada, 39 * MINUTE + 1);
    assert!(starts.start(srv, lounge, ada, 49 * MINUTE + 1));
}

#[test]
fn the_cooldown_holds_when_the_roster_shows_the_restart_first() {
    let (srv, lounge, ada) = (id(1), id(2), id(3));
    let mut starts = LiveStarts::default();
    starts.start(srv, lounge, ada, 0);
    starts.end(srv, lounge, ada, MINUTE);
    starts.roster(srv, &[live(ada, lounge)], 2 * MINUTE);
    assert!(!starts.start(srv, lounge, ada, 2 * MINUTE + 100));
}

#[test]
fn a_live_a_roster_found_gone_starts_no_cooldown_but_keeps_an_earlier_one() {
    let (srv, lounge, ada) = (id(1), id(2), id(3));
    let mut starts = LiveStarts::default();
    starts.start(srv, lounge, ada, 0);
    // Ended while this device was offline: when is not known.
    starts.roster(srv, &[], 3 * 60 * MINUTE);
    assert!(starts.start(srv, lounge, ada, 3 * 60 * MINUTE + 1));
    starts.end(srv, lounge, ada, 4 * 60 * MINUTE);
    starts.roster(srv, &[live(ada, lounge)], 4 * 60 * MINUTE);
    starts.roster(srv, &[], 4 * 60 * MINUTE + 1);
    assert!(!starts.start(srv, lounge, ada, 4 * 60 * MINUTE + 2));
}

#[test]
fn starts_count_per_server_voice_channel_and_person() {
    let (srv, other, lounge, bar, ada, bob) = (id(1), id(9), id(2), id(5), id(3), id(4));
    let mut starts = LiveStarts::default();
    assert!(starts.start(srv, lounge, ada, 0));
    assert!(starts.start(srv, bar, ada, 0));
    assert!(starts.start(srv, lounge, bob, 0));
    assert!(starts.start(other, lounge, ada, 0));
}

// "live notices from voice frames": what reaches the queue.
#[test]
fn frames_queue_only_new_lives_of_others() {
    let (srv, lounge, bar, ada) = (id(1), id(2), id(5), id(3));
    let mut s = State::default();
    let me = Author {
        id: id(7),
        name: "Ich".into(),
        avatar_url: None,
        deleted: false,
        bot: false,
        webhook: false,
    };
    s.session = Session::Authenticated(Box::new(
        serde_json::from_value(serde_json::json!({
            "id": me.id, "email": "ich@example.test", "name": "Ich", "username": "ich", "username_chosen": true,
            "email_verified": true, "created_at": "2026-10-01T00:00:00Z",
            "locale": "de", "time_format": "auto",
        }))
        .unwrap(),
    ));
    // The open server: its Lives are announced.
    s.view.server = Some(srv);
    let frame = |t, u: Uuid, c: Uuid, replay| SigFrame {
        c: Some(c),
        u: Some(u),
        k: Some(TrackKind::S),
        replay,
        ..SigFrame::new(t, srv)
    };
    let at = chrono::Utc::now();
    let roster = SigFrame {
        c: None,
        u: None,
        k: None,
        snap: Some(vec![live(ada, lounge)]),
        ..frame(SigKind::R, ada, lounge, false)
    };
    s.live_event(&roster, 0, at);
    s.live_event(&frame(SigKind::P, id(8), bar, true), 0, at);
    s.live_event(
        &frame(SigKind::P, ada, lounge, false),
        LIVE_ROSTER_GRACE_MS,
        at,
    );
    // My own Live is no news either.
    s.live_event(&frame(SigKind::P, me.id, bar, false), MINUTE, at);
    assert!(s.live_started.is_empty());
    s.live_event(&frame(SigKind::P, ada, bar, false), MINUTE, at);
    assert_eq!(s.live_started.len(), 1);
    assert_eq!((s.live_started[0].seq, s.live_started[0].channel), (1, bar));
    // A reconnect's stop and start announce nothing more.
    s.live_event(&frame(SigKind::U, ada, bar, false), 2 * MINUTE, at);
    s.live_event(&frame(SigKind::P, ada, bar, false), 2 * MINUTE + 2_000, at);
    assert_eq!(s.live_started.len(), 1);
    s.live_event(&frame(SigKind::U, ada, bar, false), 3 * MINUTE, at);
    s.live_event(
        &frame(SigKind::P, ada, bar, false),
        3 * MINUTE + LIVE_NOTICE_COOLDOWN_MS,
        at,
    );
    assert_eq!(s.live_started.len(), 2);
    assert_eq!(s.live_started[1].seq, 2);
}

/// The app hears the Lives of every listed server, for the rail's
/// markers (GEL-173). Only those of the open or last server and of the
/// call's server reach the queue the toast, the system notification and
/// the cue are made from.
#[test]
fn a_live_is_queued_only_on_the_open_or_last_server_and_the_calls() {
    let (open, last, call, other) = (id(1), id(11), id(12), id(13));
    let (lounge, ada) = (id(2), id(3));
    let start = |s: Uuid| SigFrame {
        c: Some(lounge),
        u: Some(ada),
        k: Some(TrackKind::S),
        ..SigFrame::new(SigKind::P, s)
    };
    let stop = |s: Uuid| SigFrame {
        t: SigKind::U,
        ..start(s)
    };
    let at = chrono::Utc::now();
    let queued = |s: &State| s.live_started.iter().map(|l| l.server).collect::<Vec<_>>();
    let mut s = State::default();
    s.view.server = Some(open);
    s.last_server = Some(last);

    s.live_event(&start(other), 0, at);
    // The server last open is not the one that counts while one is open.
    s.live_event(&start(last), 0, at);
    assert!(s.live_started.is_empty());
    s.live_event(&start(open), 0, at);
    assert_eq!(queued(&s), [open]);

    // In settings no server is open: the last one's Lives are announced.
    s.view.server = None;
    s.live_event(&start(other), 0, at);
    assert_eq!(queued(&s), [open]);
    s.live_event(&stop(last), MINUTE, at);
    s.live_event(&start(last), MINUTE + LIVE_NOTICE_COOLDOWN_MS, at);
    assert_eq!(queued(&s), [open, last]);

    // And those of the server whose call I am in.
    s.live_event(&start(call), 0, at);
    assert_eq!(queued(&s), [open, last]);
    s.voice_self.server = Some(call);
    s.voice_self.channel = Some(id(5));
    s.live_event(&stop(call), MINUTE, at);
    s.live_event(&start(call), MINUTE + LIVE_NOTICE_COOLDOWN_MS, at);
    assert_eq!(queued(&s), [open, last, call]);

    // A Live heard while its server was quiet is no news once I open
    // that server: it is known, as one a roster showed.
    s.view.server = Some(other);
    s.live_event(&start(other), 2 * MINUTE, at);
    assert_eq!(queued(&s), [open, last, call]);
}

#[test]
fn failed_writes_name_what_did_not_happen() {
    assert_eq!(failure_text("delete:1"), Some("Nachricht nicht gelöscht."));
    assert_eq!(
        failure_text("delete_channel:1"),
        Some("Kanal nicht gelöscht.")
    );
    assert_eq!(failure_text("dm"), Some("Unterhaltung nicht geöffnet."));
    assert_eq!(failure_text("notify_menu"), Some("Nicht gespeichert."));
    assert_eq!(failure_text("read:1"), Some("Nicht als gelesen markiert."));
    assert_eq!(failure_text("notifications"), None);
    // Loads and form-only writes have their own error places.
    assert_eq!(failure_text("server:1"), None);
    assert_eq!(failure_text("login"), None);
    assert_eq!(
        gone_text("react:1"),
        Some("Die Nachricht gibt es nicht mehr.")
    );
    // A moderator's removal of others' reactions (GEL-149).
    assert_eq!(
        failure_text("react_remove:1"),
        Some("Reaktion nicht entfernt.")
    );
    assert_eq!(
        gone_text("react_remove:1"),
        Some("Die Nachricht gibt es nicht mehr.")
    );
    assert_eq!(gone_text("delete:1"), None);
}

#[test]
fn excerpt_matches_the_server() {
    let long = "a ".repeat(80);
    let e = excerpt(&long);
    assert_eq!(e.chars().count(), 101);
    assert!(e.ends_with('…'));
    assert_eq!(excerpt("x\n\ny  z"), "x y z");
    assert_eq!(excerpt("a || b"), "a || b");
    assert_eq!(excerpt("||x|| und ||y"), "▒▒▒ und ||y");
    assert_eq!(excerpt("so: ||```\na || b\n```|| c"), "so: ▒▒▒ c");
    // A role's token is not cut either (GEL-107).
    let role = "<@&00000000-0000-0000-0000-000000000001>";
    let cut = excerpt(&format!("{}{role}", "a".repeat(90)));
    assert_eq!(cut, format!("{}…", "a".repeat(90)));
}

#[test]
fn typing_text_is_german() {
    let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(typing_text(&n(&[])), "");
    assert_eq!(typing_text(&n(&["Lena"])), "Lena tippt …");
    assert_eq!(typing_text(&n(&["A", "B"])), "A und B tippen …");
    assert_eq!(
        typing_text(&n(&["A", "B", "C", "D"])),
        "A, B und 2 weitere tippen …"
    );
    let mut s = State::default();
    let now = Instant::now();
    s.apply_typing(id(5), id(6), Some(TypingStyle::Dots), now);
    assert_eq!(s.typing_text(id(5), now), "Jemand tippt …");
    assert!(s.prune_typing(now + TYPING_TTL));
    assert_eq!(s.typing_text(id(5), now), "");
}

/// GEL-81: someone's own style shows while only they type.
#[test]
fn a_typing_style_shows_while_one_person_types() {
    let mut s = State::default();
    let now = Instant::now();
    assert_eq!(s.typing_style_in(id(5), now), None);
    s.apply_typing(id(5), id(6), Some(TypingStyle::Pulse), now);
    s.apply_typing(id(4), id(8), Some(TypingStyle::Still), now);
    assert_eq!(s.typing_style_in(id(5), now), Some(TypingStyle::Pulse));
    s.apply_typing(id(5), id(7), Some(TypingStyle::Still), now);
    assert_eq!(s.typing_style_in(id(5), now), Some(TypingStyle::Dots));
    s.apply_typing(id(5), id(6), None, now);
    assert_eq!(s.typing_style_in(id(5), now), Some(TypingStyle::Still));
    assert_eq!(s.typing_style_in(id(5), now + TYPING_TTL), None);
}

#[test]
fn typing_text_in_english() {
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(typing_text(&n(&["Lena"])), "Lena is typing…");
    assert_eq!(typing_text(&n(&["A", "B"])), "A and B are typing…");
    assert_eq!(
        typing_text(&n(&["A", "B", "C"])),
        "A, B and 1 other are typing…"
    );
    assert_eq!(
        typing_text(&n(&["A", "B", "C", "D"])),
        "A, B and 2 others are typing…"
    );
    assert_eq!(failure_text("kick:1"), Some("Member not removed."));
    assert_eq!(SendStage::Upload.failed(), "File not uploaded.");
}

#[test]
fn presence_snapshot_and_updates() {
    let mut s = State::default();
    let snap = [
        PresenceEntry {
            u: id(1),
            st: PresenceStatus::Online,
        },
        PresenceEntry {
            u: id(2),
            st: PresenceStatus::Offline,
        },
    ];
    s.apply_presence(id(9), None, None, Some(&snap));
    assert_eq!(s.presence_of(id(9), id(1)), PresenceStatus::Online);
    assert_eq!(s.presence[&id(9)].len(), 1);
    s.apply_presence(id(9), Some(id(1)), Some(PresenceStatus::Idle), None);
    assert_eq!(s.presence_of(id(9), id(1)), PresenceStatus::Idle);
    s.apply_presence(id(9), Some(id(1)), Some(PresenceStatus::Offline), None);
    assert_eq!(s.presence_of(id(9), id(1)), PresenceStatus::Offline);
}

/// GEL-155: a join asks first where someone the user blocks is in that
/// very channel, once the blocks are read.
#[test]
fn someone_blocked_is_inside_their_own_channel_only() {
    let (home, club, sofa, kino, max, ada) = (id(1), id(2), id(3), id(4), id(7), id(8));
    let mut s = State::default();
    s.voice
        .insert(home, [(max, seat_in(sofa)), (ada, seat_in(kino))].into());
    assert!(!s.blocked_inside(home, sofa), "the blocks are not read yet");
    s.blocks = Some(
        serde_json::from_value(serde_json::json!([{
            "id": max, "name": "Max", "avatar_url": null,
            "created_at": "2026-10-01T00:00:00Z",
        }]))
        .unwrap(),
    );
    assert!(s.blocked_inside(home, sofa));
    assert!(!s.blocked_inside(home, kino), "only Ada is there");
    assert!(!s.blocked_inside(club, sofa), "another server");
}

/// A seat in `channel_id` without any marks.
fn seat_in(channel_id: Uuid) -> VoiceOccupant {
    VoiceOccupant {
        channel_id,
        muted: false,
        deafened: false,
        moderator_muted: false,
        moderator_deafened: false,
        camera: false,
        seat: None,
    }
}

/// Lena (5), a member with `permissions` in server 1 and its voice channel
/// "Sofa" (3), where Max (7) sits; Ada (8), the owner, sits in channel 4.
fn voice_server(permissions: &[&str], user_limit: Option<u8>) -> State {
    let (home, sofa, kino, me, max, ada) = (id(1), id(3), id(4), id(5), id(7), id(8));
    let mut s = State {
        session: Session::Authenticated(Box::new(
            serde_json::from_value(serde_json::json!({
                "id": me, "email": "lena@example.test", "name": "Lena", "username": "lena",
                "username_chosen": true, "email_verified": true,
                "created_at": "2026-10-01T00:00:00Z", "locale": "de", "time_format": "auto",
            }))
            .unwrap(),
        )),
        ..State::default()
    };
    let server = serde_json::json!({
        "id": home, "name": "Wohnzimmer", "owner_id": ada, "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_timeout_s": 900, "permissions": permissions,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "blocked": false, "member_permissions": [],
    });
    s.servers = vec![serde_json::from_value(server.clone()).unwrap()];
    let mut detail = server;
    detail["roles"] = serde_json::json!([]);
    detail["categories"] = serde_json::json!([]);
    detail["members"] = serde_json::json!([]);
    detail["emoji"] = serde_json::json!([]);
    detail["channels"] = serde_json::json!([{
        "id": sofa, "server_id": home, "category_id": null, "name": "Sofa",
        "kind": "voice", "created_at": "2026-10-01T00:00:00Z",
        "limited": false, "role_ids": [], "user_limit": user_limit,
        "audio_quality": "high",
    }]);
    s.server_details
        .insert(home, serde_json::from_value(detail).unwrap());
    s.voice
        .insert(home, [(max, seat_in(sofa)), (ada, seat_in(kino))].into());
    s
}

/// GEL-158: a user limit counts the people in the channel and keeps others
/// out once it is reached, but not who is in it or may moderate members.
#[test]
fn a_full_channel_keeps_others_out() {
    let (home, sofa, me, ada) = (id(1), id(3), id(5), id(8));
    let mut s = voice_server(&["join_voice"], Some(2));
    assert_eq!(
        s.occupancy(home, sofa),
        Some(Occupancy {
            people: 1,
            limit: 2
        })
    );
    assert!(!s.kept_out(home, sofa));
    s.voice.get_mut(&home).unwrap().insert(ada, seat_in(sofa));
    assert!(s.kept_out(home, sofa));
    // Lowered below the people inside: still full, nobody is removed.
    s.voice.get_mut(&home).unwrap().insert(me, seat_in(sofa));
    assert!(s.occupancy(home, sofa).unwrap().is_full());
    assert!(!s.kept_out(home, sofa), "in it on another device");

    assert!(!voice_server(&["join_voice", "moderate_members"], Some(1)).kept_out(home, sofa));
    assert!(!voice_server(&["join_voice"], None).kept_out(home, sofa));
    assert_eq!(
        voice_server(&["join_voice"], None).occupancy(home, sofa),
        None
    );
    // The AFK channel takes everybody (GEL-198).
    let mut s = voice_server(&["join_voice"], Some(1));
    s.servers[0].afk_channel_id = Some(sofa);
    assert!(!s.kept_out(home, sofa));
}

/// GEL-304: the account's own seat in a roster is a call on another
/// device, unless it is the channel this device's call is in; others'
/// seats are not, and signed out there is none.
#[test]
fn a_seat_elsewhere_is_the_own_one_outside_this_call() {
    let (home, club, sofa, kino, bar, me, ada) = (id(1), id(2), id(3), id(4), id(5), id(7), id(8));
    let mut s = State::default();
    s.voice.insert(home, [(me, seat_in(sofa))].into());
    assert_eq!(s.seat_elsewhere(None), None, "signed out");
    s.session = Session::Authenticated(Box::new(
        serde_json::from_value(serde_json::json!({
            "id": me, "email": "ich@example.test", "name": "Ich", "username": "ich", "username_chosen": true,
            "email_verified": true, "created_at": "2026-10-01T00:00:00Z",
            "locale": "de", "time_format": "auto",
        }))
        .unwrap(),
    ));
    // Not in a call here: any own seat is elsewhere.
    assert_eq!(s.seat_elsewhere(None), Some((home, sofa)));
    // In that very channel here: the seat is this device's.
    assert_eq!(s.seat_elsewhere(Some((home, sofa))), None);
    // Here in another channel, or on another server: elsewhere.
    assert_eq!(s.seat_elsewhere(Some((home, kino))), Some((home, sofa)));
    assert_eq!(s.seat_elsewhere(Some((club, sofa))), Some((home, sofa)));
    // This device's seat on one server, the other device's on another.
    s.voice
        .insert(club, [(me, seat_in(bar)), (ada, seat_in(kino))].into());
    assert_eq!(s.seat_elsewhere(Some((home, sofa))), Some((club, bar)));
    // Someone else's seat is no call of mine.
    s.voice.insert(club, [(ada, seat_in(bar))].into());
    assert_eq!(s.seat_elsewhere(Some((home, sofa))), None);
    s.voice.clear();
    assert_eq!(s.seat_elsewhere(None), None);
}

#[test]
fn voice_roster_follows_sig() {
    let mut s = State::default();
    let (srv, a, b, u) = (id(1), id(2), id(3), id(4));
    let sig = |t, c: Option<Uuid>| SigFrame {
        c,
        u: Some(u),
        ..SigFrame::new(t, srv)
    };
    s.apply_sig(&SigFrame {
        snap: Some(vec![VoiceEntry {
            m: true,
            ..live(u, a)
        }]),
        u: None,
        ..sig(SigKind::R, None)
    });
    assert!(s.voice_occupants(srv, a)[0].1.muted);
    assert!(s.is_live(srv, a, u));
    s.apply_sig(&sig(SigKind::J, Some(b)));
    assert!(s.voice_occupants(srv, a).is_empty());
    assert!(s.voice_occupants(srv, b)[0].1.muted);
    s.apply_sig(&SigFrame {
        on: Some(true),
        ..sig(SigKind::D, Some(b))
    });
    let o = s.voice_occupants(srv, b)[0].1;
    assert!(o.deafened && o.muted);
    // A leave of the old room only drops the Live there.
    s.apply_sig(&sig(SigKind::L, Some(a)));
    assert!(!s.is_live(srv, a, u));
    assert_eq!(s.voice_occupants(srv, b).len(), 1);
    s.apply_sig(&sig(SigKind::L, Some(b)));
    assert!(s.voice_occupants(srv, b).is_empty());
}

/// GEL-165: a camera comes from the snapshot and its own events, and stays
/// behind when its owner moves.
#[test]
fn the_roster_knows_whose_camera_is_on() {
    let mut s = State::default();
    let (srv, sofa, kino, ada, bo) = (id(1), id(2), id(3), id(4), id(5));
    let mut sig = |frame: serde_json::Value| {
        let mut frame = frame;
        frame["s"] = serde_json::json!(srv);
        s.apply_sig(&serde_json::from_value(frame).unwrap());
        [sofa, kino].map(|room| {
            s.voice_occupants(srv, room)
                .iter()
                .filter(|(_, o)| o.camera)
                .map(|(u, _)| *u)
                .collect::<Vec<_>>()
        })
    };
    let none: Vec<Uuid> = Vec::new();
    let event = |t: &str, c: Uuid, u: Uuid| serde_json::json!({"t": t, "c": c, "u": u, "k": "v"});
    let snap = |ada_on: bool| {
        serde_json::json!({"t": "r", "snap": [
            {"u": ada, "c": sofa, "v": ada_on}, {"u": bo, "c": sofa, "v": false}
        ]})
    };

    assert_eq!(sig(snap(true)), [vec![ada], none.clone()]);
    assert_eq!(sig(snap(false)), [none.clone(), none.clone()]);
    assert_eq!(sig(event("p", sofa, ada)), [vec![ada], none.clone()]);
    // Another room's event is not about the seat shown.
    assert_eq!(sig(event("u", kino, ada)), [vec![ada], none.clone()]);
    assert_eq!(sig(event("u", sofa, ada)), [none.clone(), none.clone()]);
    // A repeated join changes nothing, one elsewhere starts without.
    sig(event("p", sofa, ada));
    let join = |c: Uuid| serde_json::json!({"t": "j", "c": c, "u": ada});
    assert_eq!(sig(join(sofa)), [vec![ada], none.clone()]);
    assert_eq!(sig(join(kino)), [none.clone(), none]);
}

/// GEL-145: a moderator's mute and deafen from the snapshot, a join and
/// their own events, apart from the person's own flags.
#[test]
fn the_roster_keeps_a_moderators_mute_and_deafen_apart() {
    let mut s = State::default();
    let (srv, room, u) = (id(1), id(2), id(4));
    let sig = |t, on| SigFrame {
        c: Some(room),
        u: Some(u),
        on,
        ..SigFrame::new(t, srv)
    };
    let flags = |s: &State| {
        let o = s.voice_occupants(srv, room)[0].1;
        (o.muted, o.deafened, o.moderator_muted, o.moderator_deafened)
    };
    s.apply_sig(&SigFrame {
        snap: Some(vec![VoiceEntry {
            s: false,
            sm: true,
            ..live(u, room)
        }]),
        c: None,
        u: None,
        ..sig(SigKind::R, None)
    });
    assert_eq!(flags(&s), (false, false, true, false));
    s.apply_sig(&sig(SigKind::Sd, Some(true)));
    assert_eq!(flags(&s), (false, false, true, true));
    s.apply_sig(&sig(SigKind::Sm, Some(false)));
    assert_eq!(flags(&s), (false, false, false, true));
    // A join says both; without them they are off.
    s.apply_sig(&SigFrame {
        sm: true,
        ..sig(SigKind::J, None)
    });
    assert_eq!(flags(&s), (false, false, true, false));
    s.apply_sig(&sig(SigKind::J, None));
    assert_eq!(flags(&s), (false, false, false, false));
}

/// GEL-205: a seat comes with a join and the snapshot, changes with its own
/// event, and belongs to its channel.
#[test]
fn the_roster_knows_the_seats_of_the_room_view() {
    let mut s = State::default();
    let (srv, sofa, kino, u) = (id(1), id(2), id(3), id(4));
    let sig = |t: &str, c: Uuid, seat: Option<u8>| -> SigFrame {
        serde_json::from_value(serde_json::json!({
            "t": t, "s": srv, "c": c, "u": u, "seat": seat
        }))
        .unwrap()
    };
    let snap = |seat: Option<u8>| -> SigFrame {
        serde_json::from_value(serde_json::json!({
            "t": "r", "s": srv, "snap": [{"u": u, "c": sofa, "seat": seat}]
        }))
        .unwrap()
    };
    for (frame, seat) in [
        (sig("j", sofa, Some(2)), Some(2)),
        (sig("seat", sofa, Some(5)), Some(5)),
        // Another device's join says nothing new; another room's news is
        // not this room's.
        (sig("j", sofa, None), Some(5)),
        (sig("seat", kino, Some(7)), Some(5)),
        (snap(Some(8)), Some(8)),
        (sig("j", kino, None), None),
        (sig("seat", kino, Some(1)), Some(1)),
        // All seats are taken.
        (snap(None), None),
    ] {
        s.apply_sig(&frame);
        assert_eq!(s.voice[&srv][&u].seat, seat, "{frame:?}");
    }
}

/// GEL-109: a snapshot (a reconnect, a subscribe) keeps the order people
/// went live in, not its own order by user id.
#[test]
fn a_snapshot_keeps_the_order_lives_began_in() {
    let mut s = State::default();
    let (srv, room) = (id(1), id(2));
    let entry = |u, ls| VoiceEntry {
        ls,
        ..live(u, room)
    };
    let snap = |entries| SigFrame {
        snap: Some(entries),
        ..SigFrame::new(SigKind::R, srv)
    };
    // id(9) went live first, id(5) after.
    s.apply_sig(&snap(vec![
        entry(id(5), Some(2_000)),
        VoiceEntry {
            s: false,
            ..entry(id(7), None)
        },
        entry(id(9), Some(1_000)),
    ]));
    assert_eq!(s.live[&srv][&room], vec![id(9), id(5)]);
    // A Live that starts now goes behind them, and the next snapshot
    // keeps it there.
    s.apply_sig(&SigFrame {
        t: SigKind::P,
        c: Some(room),
        u: Some(id(4)),
        k: Some(TrackKind::S),
        snap: None,
        calls: None,
        ..snap(vec![])
    });
    assert_eq!(s.live[&srv][&room], vec![id(9), id(5), id(4)]);
    s.apply_sig(&snap(vec![
        entry(id(4), Some(3_000)),
        entry(id(5), Some(2_000)),
        entry(id(9), Some(1_000)),
    ]));
    assert_eq!(s.live[&srv][&room], vec![id(9), id(5), id(4)]);
}

#[test]
fn watches_follow_sig_and_split_the_room() {
    let mut s = State::default();
    let (srv, room, other) = (id(1), id(2), id(3));
    let (owner, ada, bea, cid) = (id(10), id(11), id(12), id(13));
    let sig = |t, u: Uuid, c: Uuid| SigFrame {
        c: Some(c),
        u: Some(u),
        ..SigFrame::new(t, srv)
    };
    let watch = |u: Uuid, c: Uuid, owners: Vec<Uuid>| SigFrame {
        w: Some(owners),
        ..sig(SigKind::W, u, c)
    };
    for u in [owner, ada, bea, cid] {
        s.apply_sig(&sig(SigKind::J, u, room));
    }
    assert_eq!(
        s.watchers_of(srv, room, owner),
        (vec![], vec![ada, bea, cid])
    );
    s.apply_sig(&watch(ada, room, vec![owner]));
    s.apply_sig(&watch(bea, room, vec![cid, owner]));
    assert_eq!(s.watchers_of(srv, room, owner), (vec![ada, bea], vec![cid]));
    // The owner is never in either list.
    assert_eq!(s.watchers_of(srv, room, cid), (vec![bea], vec![owner, ada]));
    // Each frame is the full set.
    s.apply_sig(&watch(bea, room, vec![]));
    assert_eq!(s.watchers_of(srv, room, owner).0, vec![ada]);
    // A frame without the set reads as watching nothing.
    s.apply_sig(&sig(SigKind::W, ada, room));
    assert!(s.watchers_of(srv, room, owner).0.is_empty());
    s.apply_sig(&watch(ada, room, vec![owner]));
    s.apply_sig(&watch(bea, room, vec![owner]));
    // A leave of another room keeps the watches here.
    s.apply_sig(&sig(SigKind::L, ada, other));
    assert_eq!(s.watchers_of(srv, room, owner).0, vec![ada, bea]);
    s.apply_sig(&sig(SigKind::L, ada, room));
    assert_eq!(s.watchers_of(srv, room, owner), (vec![bea], vec![cid]));
    assert!(!s.watches[&srv][&room].contains_key(&ada));
    // A snapshot keeps the watches of those still in a call.
    let entry = |u| VoiceEntry {
        s: u == owner,
        ..live(u, room)
    };
    s.apply_sig(&watch(cid, room, vec![owner]));
    s.apply_sig(&SigFrame {
        snap: Some(vec![entry(owner), entry(bea)]),
        c: None,
        u: None,
        ..sig(SigKind::R, owner, room)
    });
    assert_eq!(s.watchers_of(srv, room, owner), (vec![bea], vec![]));
    assert!(!s.watches[&srv][&room].contains_key(&cid));
    s.forget_server(srv);
    assert!(s.watches.is_empty());
}

/// A read state of channel `channel` with nothing unread; `now` is when the
/// account joined.
fn read_row(channel: u128, now: chrono::DateTime<chrono::Utc>) -> ReadState {
    ReadState {
        channel_id: id(channel),
        server_id: None,
        read_message_id: None,
        read_at: None,
        read_order: None,
        membership_at: now,
        latest_order: None,
        unread_count: 0,
        mention_count: 0,
        level: NotificationLevel::All,
        muted: false,
        muted_until: None,
        suppress_everyone: false,
        content_hidden: false,
        forum_id: None,
        title: None,
        following: false,
    }
}

/// The next moment something the account timed ends; what has ended is over.
#[test]
fn the_next_end_is_the_first_still_to_come() {
    let now = chrono::Utc::now();
    let minutes = |n| Some(now + chrono::Duration::minutes(n));
    let muted = |channel, until| ReadState {
        muted: true,
        muted_until: until,
        ..read_row(channel, now)
    };
    let mut s = State::default();
    assert_eq!(s.next_end(now), None);
    s.apply_read_states(vec![muted(1, minutes(-1)), muted(2, None)]);
    assert_eq!(s.next_end(now), None);
    s.apply_read_states(vec![muted(1, minutes(30)), muted(2, minutes(20))]);
    assert_eq!(s.next_end(now), minutes(20));
    s.presence_mode.until = minutes(10);
    assert_eq!(s.next_end(now), minutes(10));
}

#[test]
fn badges_follow_the_web_rules() {
    let now = chrono::Utc::now();
    let row = |channel: u128, server: Option<Uuid>, unread, mentions| ReadState {
        server_id: server,
        unread_count: unread,
        mention_count: mentions,
        ..read_row(channel, now)
    };
    let mut s = State::default();
    s.apply_read_states(vec![
        row(1, Some(id(50)), 3, 0),
        row(2, Some(id(50)), 1, 1),
        row(3, None, 2, 0),
    ]);
    assert_eq!(
        s.channel_badge(id(1), now),
        Badge {
            count: 0,
            dot: true
        }
    );
    assert_eq!(
        s.server_badge(id(50), now),
        Badge {
            count: 1,
            dot: true
        }
    );
    assert_eq!(
        s.dms_badge(now, &[]),
        Badge {
            count: 2,
            dot: true
        }
    );
    assert_eq!(s.dms_badge(now, &[id(3)]), Badge::default());
    s.view.channel = Some(id(3));
    assert_eq!(s.dms_badge(now, &[]), Badge::default());
}

#[test]
fn only_mentions_stays_out_of_the_tray_without_a_mention() {
    let now = chrono::Utc::now();
    let row = |channel: u128, server: Option<Uuid>, mentions| ReadState {
        server_id: server,
        unread_count: 3,
        mention_count: mentions,
        level: NotificationLevel::Mentions,
        ..read_row(channel, now)
    };
    let mut s = State::default();
    s.apply_read_states(vec![row(1, Some(id(50)), 0)]);
    // Bold in the list, nothing outside.
    assert_eq!(
        s.channel_badge(id(1), now),
        Badge {
            count: 0,
            dot: true
        }
    );
    assert_eq!(s.outside_badge(None, now), Badge::default());
    s.apply_read_states(vec![row(2, Some(id(50)), 1)]);
    assert_eq!(
        s.outside_badge(None, now),
        Badge {
            count: 1,
            dot: false
        }
    );
    // A DM on only mentions still counts every message.
    s.apply_read_states(vec![row(3, None, 0)]);
    assert_eq!(
        s.outside_badge(None, now),
        Badge {
            count: 4,
            dot: false
        }
    );
}

#[test]
fn a_muted_dm_counts_its_mentions() {
    let now = chrono::Utc::now();
    let row = |mentions, level| ReadState {
        unread_count: 4,
        mention_count: mentions,
        level,
        muted: true,
        ..read_row(3, now)
    };
    let mut s = State::default();
    s.apply_read_states(vec![row(1, NotificationLevel::All)]);
    assert_eq!(
        s.channel_badge(id(3), now),
        Badge {
            count: 1,
            dot: false
        }
    );
    s.read.clear();
    s.apply_read_states(vec![row(0, NotificationLevel::All)]);
    assert_eq!(s.channel_badge(id(3), now), Badge::default());
    s.read.clear();
    s.apply_read_states(vec![row(1, NotificationLevel::None)]);
    assert_eq!(s.channel_badge(id(3), now), Badge::default());
}

#[test]
fn the_rail_shows_unread_dms_newest_first() {
    let now = chrono::Utc::now();
    let row = |channel: u128, unread, latest: Option<i64>| ReadState {
        latest_order: latest,
        unread_count: unread,
        ..read_row(channel, now)
    };
    let dm = |channel: u128| DirectMessage {
        id: id(channel),
        kind: ChannelKind::Dm,
        created_at: now,
        peer: Peer {
            id: id(channel + 100),
            name: format!("peer {channel}"),
            avatar_url: None,
            style: Default::default(),
            frame: Default::default(),
            deleted: false,
            status_text: None,
            status_emoji: None,
        },
        request: None,
        blocked: false,
        last_message: None,
        pinned_at: None,
        closed_at: None,
        first_message: None,
        shared_servers: Vec::new(),
        shared_server_count: None,
        callable: false,
    };
    let mut s = State {
        dms: (1..=7).map(|n| dm(n).into()).collect(),
        ..State::default()
    };
    let mut muted = row(5, 4, Some(50));
    muted.muted = true;
    let mut nothing = row(6, 4, Some(60));
    nothing.level = NotificationLevel::None;
    s.apply_read_states(vec![
        row(1, 2, Some(10)),
        row(2, 0, Some(40)),
        row(3, 1, Some(30)),
        row(4, 3, None),
        muted,
        nothing,
        row(7, 1, None),
        // A message request: not listed, not on the rail.
        row(8, 9, Some(90)),
    ]);
    let ids = |s: &State, max| {
        s.rail_dms(now, max)
            .into_iter()
            .map(|(dm, count)| (dm.id(), count))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(&s, 5),
        vec![(id(3), 1), (id(1), 2), (id(4), 3), (id(7), 1)]
    );
    assert_eq!(ids(&s, 2), vec![(id(3), 1), (id(1), 2)]);
    // A pin (GEL-282) leads the list, not the rail.
    let Conversation::Dm(mut pinned) = s.dms.remove(6) else {
        unreachable!()
    };
    pinned.pinned_at = Some(now);
    s.dms.insert(0, pinned.into());
    assert_eq!(
        ids(&s, 5),
        vec![(id(3), 1), (id(1), 2), (id(4), 3), (id(7), 1)]
    );
    // The one being read leaves the rail.
    s.view.channel = Some(id(3));
    assert_eq!(ids(&s, 2), vec![(id(1), 2), (id(4), 3)]);
}

#[test]
fn read_rows_apply_by_position_not_arrival() {
    let now = chrono::Utc::now();
    let row = |channel: u128, read: i64, latest: i64, unread| ReadState {
        read_order: Some(read),
        latest_order: Some(latest),
        unread_count: unread,
        ..read_row(channel, now)
    };
    let mut s = State::default();
    s.replace_read_states(vec![row(1, 3, 10, 7), row(2, 1, 1, 0)]);
    // Marked read up to 10, then a list asked for before that answers.
    s.apply_read_states(vec![row(1, 10, 10, 0)]);
    s.replace_read_states(vec![row(1, 3, 10, 7)]);
    assert_eq!(s.read[&id(1)].unread_count, 0);
    // A newer message is taken; a conversation the list lacks is gone.
    s.replace_read_states(vec![row(1, 10, 11, 1)]);
    assert_eq!(s.read[&id(1)].unread_count, 1);
    assert!(!s.read.contains_key(&id(2)));
}

/// `rd` keeps a read position from moving back, unless the row says it
/// was set back on purpose ("Als ungelesen markieren", an undo; GEL-225).
#[test]
fn a_rewound_read_sync_moves_the_position_back() {
    let now = chrono::Utc::now();
    let mut s = State::default();
    s.replace_read_states(vec![ReadState {
        read_message_id: Some(id(10)),
        read_at: Some(now),
        read_order: Some(10),
        latest_order: Some(10),
        ..read_row(1, now)
    }]);
    let back = |rewound| ReadSync {
        channel_id: id(1),
        server_id: None,
        read_message_id: Some(id(4)),
        read_at: Some(now),
        read_order: Some(4),
        membership_at: now,
        latest_order: Some(10),
        unread_count: 6,
        mention_count: 1,
        rewound,
    };
    s.apply_read_sync(&[back(false)]);
    assert_eq!(s.read[&id(1)].read_order, Some(10));
    s.apply_read_sync(&[back(true)]);
    let row = &s.read[&id(1)];
    assert_eq!(
        (row.read_order, row.unread_count, row.mention_count),
        (Some(4), 6, 1)
    );
}

#[test]
fn collation_ignores_case_and_umlauts() {
    let mut names = vec!["Zoe", "ärger", "Anna", "bob"];
    names.sort_by_cached_key(|n| collation_key(n));
    assert_eq!(names, vec!["Anna", "ärger", "bob", "Zoe"]);
}

/// A state with Lena signed in (id 5) and one loaded server (id 1,
/// owner id 9) with a text channel (100), Jonas (id 1) and Kai (id 3)
/// as members, and a history of both.
pub(super) fn workspace() -> State {
    let mut s = State::default();
    let mut me: User = serde_json::from_str(include_str!("../../tests/fixtures/me.json")).unwrap();
    me.id = id(5);
    s.session = Session::Authenticated(Box::new(me));
    let member = |n: u128, name: &str| {
        serde_json::json!({"user_id": id(n), "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
            "avatar_url": null,
            "role_ids": [], "joined_at": "2026-10-01T00:00:00Z", "status_text": null,
            "accent_color": null, "avatar_decoration": null, "role": "member"})
    };
    let detail: ServerDetail = serde_json::from_value(serde_json::json!({
        "id": id(1), "name": "Wohnzimmer", "owner_id": id(9), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "blocked": false, "member_permissions": [],
        "roles": [], "categories": [],
        "channels": [{"id": id(100), "server_id": id(1), "limited": false, "role_ids": [], "category_id": null,
            "name": "allgemein", "kind": "text", "created_at": "2026-10-01T00:00:00Z"}],
        "members": [member(1, "Jonas"), member(3, "Kai"), member(5, "Lena")], "emoji": [],
    }))
    .unwrap();
    s.servers.push(detail.server.clone());
    s.server_details.insert(id(1), detail);
    let history = s.channel_mut(id(100));
    history.loaded = true;
    history.upsert(message(1, 10, 1));
    let mut kai = message(2, 20, 1);
    kai.author.id = id(3);
    history.upsert(kai);
    let mut reply = message(3, 30, 1);
    reply.reply = Some(Reply {
        id: id(1),
        deleted: false,
        author: None,
        excerpt: Some("m1".into()),
        has_attachment: false,
        voice_ms: None,
        has_gif: false,
        has_poll: false,
        joined: false,
    });
    reply.author.id = id(3);
    history.upsert(reply);
    s
}

pub(super) fn server_event(t: EventKind, user: Option<Uuid>, d: serde_json::Value) -> EventFrame {
    EventFrame {
        t,
        s: id(1),
        c: None,
        n: 1,
        ep: None,
        i: user,
        d: Some(d),
        r: None,
        personal: crate::Personal::No,
    }
}

/// `k: "x"` (`applyAccountDeleted`): the member leaves the list and
/// their messages leave the histories; replies to them read as deleted.
#[test]
fn a_deleted_account_takes_its_messages_along() {
    let mut s = workspace();
    s.apply_presence(id(1), Some(id(1)), Some(PresenceStatus::Online), None);
    let gone = s.apply_event(&server_event(
        EventKind::D,
        Some(id(1)),
        serde_json::json!({"k": "x"}),
    ));
    assert_eq!(gone, None);
    let members: Vec<Uuid> = s.server_details[&id(1)]
        .members
        .iter()
        .map(|m| m.user_id)
        .collect();
    assert_eq!(members, [id(3), id(5)]);
    assert!(!s.presence[&id(1)].contains_key(&id(1)));
    let history = &s.channels[&id(100)];
    let ids: Vec<Uuid> = history.messages.iter().map(|m| m.id).collect();
    assert_eq!(ids, [id(2), id(3)]);
    assert!(history.get(id(3)).unwrap().reply.as_ref().unwrap().deleted);
    // A kick leaves the messages.
    s.apply_event(&server_event(
        EventKind::D,
        Some(id(3)),
        serde_json::json!({"k": "k"}),
    ));
    assert_eq!(s.channels[&id(100)].messages.len(), 2);
}

/// The own deletion is no removal: the session ends anyway.
#[test]
fn the_own_deleted_account_leaves_nothing() {
    let mut s = workspace();
    let me = server_event(EventKind::D, Some(id(5)), serde_json::json!({"k": "x"}));
    assert_eq!(s.apply_event(&me), None);
    assert_eq!(s.server_details[&id(1)].members.len(), 3);
    // A ban of the own account still is one.
    let banned = server_event(EventKind::D, Some(id(5)), serde_json::json!({"k": "b"}));
    assert_eq!(s.apply_event(&banned), Some((id(1), true)));
}

/// `k: "o"`: the list entry and the detail name the new owner.
#[test]
fn an_ownership_move_names_the_new_owner() {
    let mut s = workspace();
    let moved = server_event(
        EventKind::E,
        None,
        serde_json::json!({"k": "o", "owner_id": id(5)}),
    );
    assert_eq!(moved.kind(), Some("o"));
    assert_eq!(s.apply_event(&moved), None);
    assert_eq!(s.servers[0].owner_id, id(5));
    assert_eq!(s.server_details[&id(1)].server.owner_id, id(5));
    // Without a readable owner nothing changes.
    s.apply_event(&server_event(
        EventKind::E,
        None,
        serde_json::json!({"k": "o"}),
    ));
    assert_eq!(s.servers[0].owner_id, id(5));
}

/// The names in the member list of server 1.
fn names(s: &State) -> Vec<String> {
    s.server_details[&id(1)]
        .members
        .iter()
        .map(|m| m.name.clone())
        .collect()
}

/// DM `n` with `peer`.
fn dm(n: u128, peer: Uuid, name: &str) -> DirectMessage {
    serde_json::from_value(serde_json::json!({
        "id": id(n), "kind": "dm", "callable": false, "created_at": "2026-10-01T00:00:00Z",
        "peer": {"id": peer, "name": name, "avatar_url": null},
    }))
    .unwrap()
}

/// `t: "c"`, `k: "j"` (#621): a new member enters the list once, not
/// the own account, and not from a row that is not the event's.
#[test]
fn a_join_adds_the_member_once() {
    let mut s = workspace();
    let row = |n: u128, name: &str| {
        serde_json::json!({"k": "j", "member": {"user_id": id(n), "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
            "avatar_url": null, "joined_at": "2026-11-17T10:00:00Z",
            "status_text": "neu hier", "accent_color": null,
            "avatar_decoration": null, "role": "member", "role_ids": []}})
    };
    assert_eq!(
        s.apply_event(&server_event(EventKind::C, Some(id(7)), row(7, "Tom"))),
        None
    );
    assert_eq!(names(&s), ["Jonas", "Kai", "Lena", "Tom"]);
    assert_eq!(
        s.server_details[&id(1)].members[3].status_text.as_deref(),
        Some("neu hier")
    );
    // A replay updates the row.
    s.apply_event(&server_event(EventKind::C, Some(id(7)), row(7, "Thomas")));
    assert_eq!(names(&s), ["Jonas", "Kai", "Lena", "Thomas"]);
    // The own account, a row that is not the event's, a broken row.
    s.apply_event(&server_event(EventKind::C, Some(id(5)), row(5, "Lena 2")));
    s.apply_event(&server_event(EventKind::C, Some(id(8)), row(9, "Eve")));
    s.apply_event(&server_event(
        EventKind::C,
        Some(id(8)),
        serde_json::json!({"k": "j", "member": {"user_id": id(8)}}),
    ));
    assert_eq!(names(&s), ["Jonas", "Kai", "Lena", "Thomas"]);
}

/// `t: "c"`, `k: "l"` (GEL-22): someone who left drops out of the list
/// and the presence map; the own leave is no removal and changes
/// nothing.
#[test]
fn a_leave_drops_the_member_and_is_no_removal() {
    let mut s = workspace();
    let left = || serde_json::json!({"k": "l"});
    let kai = id(3);
    s.presence
        .entry(id(1))
        .or_default()
        .insert(kai, PresenceStatus::Idle);
    assert_eq!(
        s.apply_event(&server_event(EventKind::C, Some(kai), left())),
        None
    );
    assert_eq!(names(&s), ["Jonas", "Lena"]);
    assert!(!s.presence[&id(1)].contains_key(&kai));
    // A replay changes nothing.
    s.apply_event(&server_event(EventKind::C, Some(kai), left()));
    assert_eq!(names(&s), ["Jonas", "Lena"]);
    // The own account: no removal, the server stays.
    let me = s.me().unwrap().id;
    assert_eq!(
        s.apply_event(&server_event(EventKind::C, Some(me), left())),
        None
    );
    assert_eq!(names(&s), ["Jonas", "Lena"]);
    assert!(s.server_details.contains_key(&id(1)));
}

/// GEL-111: a profile change brings the status emoji to the member row,
/// the DM with them (not while I block them) and the friend list.
#[test]
fn a_profile_change_carries_the_status_emoji() {
    let mut s = workspace();
    let (jonas, kai) = (id(1), id(3));
    s.dms = vec![dm(200, jonas, "Jonas").into(), dm(201, kai, "Kai").into()];
    s.blocks = Some(
        serde_json::from_value(serde_json::json!([
            {"id": kai, "name": "Kai", "avatar_url": null, "created_at": "2026-01-01T00:00:00Z"}
        ]))
        .unwrap(),
    );
    s.friends = Some(
        serde_json::from_value(serde_json::json!({"friends": [
            {"user": {"id": jonas, "name": "Jonas", "username": "jonas"},
             "since": "2026-01-01T00:00:00Z", "status": "o"}
        ]}))
        .unwrap(),
    );
    let profile = |user: Uuid, name: &str, text: Option<&str>, emoji: Option<&str>| ProfileUpdate {
        user_id: user,
        name: name.into(),
        username: name.to_lowercase(),
        avatar_url: None,
        status_text: text.map(Into::into),
        status_emoji: emoji.map(Into::into),
        accent_color: None,
        avatar_decoration: None,
        style: Default::default(),
    };
    s.apply_profile(&profile(jonas, "Jonas", Some("Urlaub"), Some("🌴")));
    s.apply_profile(&profile(kai, "Kai", Some("Urlaub"), Some("🌴")));
    let members = &s.server_details[&id(1)].members;
    assert_eq!(members[0].status_emoji.as_deref(), Some("🌴"));
    assert_eq!(members[1].status_emoji.as_deref(), Some("🌴"));
    let peer = &s.dm(id(200)).unwrap().peer;
    assert_eq!(
        (peer.status_text.as_deref(), peer.status_emoji.as_deref()),
        (Some("Urlaub"), Some("🌴"))
    );
    let blocked = &s.dm(id(201)).unwrap().peer;
    assert_eq!(
        (&blocked.status_text, &blocked.status_emoji),
        (&None, &None)
    );
    let friend = &s.friends.as_ref().unwrap().friends[0];
    assert_eq!(friend.status_emoji.as_deref(), Some("🌴"));
}

/// `k: "m"` (GEL-278): a member's new profile reaches their member row
/// (role, roles and join date kept), their messages and the replies
/// quoting them, the DM with them, and their full card is read again.
/// Nobody else changes, a second copy of the update changes nothing,
/// and one that does not read as a profile is left alone.
#[test]
fn a_changed_profile_reaches_every_copy_of_the_person() {
    let mut s = workspace();
    let jonas = id(1);
    let kai = id(3);
    let detail = s.server_details.get_mut(&id(1)).unwrap();
    detail.members[0].role_ids = vec![id(50)];
    detail.members[0].role = Role::Owner;
    let history = s.channels.get_mut(&id(100)).unwrap();
    history.messages[2].reply.as_mut().unwrap().author = Some(ReplyAuthor {
        id: jonas,
        name: "Jonas".into(),
        deleted: false,
        bot: false,
        webhook: false,
    });
    s.dms = vec![dm(200, jonas, "Jonas").into(), dm(201, kai, "Kai").into()];
    s.dm_requests = Some(vec![dm(202, jonas, "Jonas")]);
    let card = |user: Uuid, name: &str| -> PublicProfile {
        serde_json::from_value(serde_json::json!({
            "id": user, "name": name, "username": name.to_lowercase(), "deactivated": false,
            "avatar_url": null,
            "created_at": "2026-10-01T00:00:00Z", "bio": "alt", "pronouns": null,
            "status_text": null, "accent_color": null, "banner_color": null,
            "banner_url": null, "avatar_decoration": null,
            "can_message": true, "can_friend": true, "operator": false, "mutual_servers": {"items": [], "more": 0},
            "mutual_friends": {"items": [], "more": 0},
        }))
        .unwrap()
    };
    s.profiles.insert((jonas, None), card(jonas, "Jonas"));
    s.profiles.insert((kai, None), card(kai, "Kai"));
    let changed = server_event(
        EventKind::E,
        Some(jonas),
        serde_json::json!({"k": "m", "profile": {
            "user_id": jonas, "name": "Jonas B.", "username": "jonas.b",
            "avatar_url": "/a/jonas.png",
            "status_text": "unterwegs", "accent_color": "#336699",
            "avatar_decoration": "sterne"}}),
    );
    assert_eq!(s.apply_event(&changed), None);

    let members = &s.server_details[&id(1)].members;
    let row = &members[0];
    assert_eq!(row.name, "Jonas B.");
    assert_eq!(row.username, "jonas.b");
    assert_eq!(row.avatar_url.as_deref(), Some("/a/jonas.png"));
    assert_eq!(row.status_text.as_deref(), Some("unterwegs"));
    assert_eq!(row.accent_color.as_deref(), Some("#336699"));
    assert_eq!(row.avatar_decoration.as_deref(), Some("sterne"));
    assert_eq!(row.role, Role::Owner);
    assert_eq!(row.role_ids, [id(50)]);
    assert_eq!(row.joined_at.to_rfc3339(), "2026-10-01T00:00:00+00:00");
    assert_eq!(members[1].name, "Kai");
    let messages = &s.channels[&id(100)].messages;
    assert_eq!(messages[0].author.name, "Jonas B.");
    assert_eq!(
        messages[0].author.avatar_url.as_deref(),
        Some("/a/jonas.png")
    );
    assert_eq!(messages[1].author.name, "Jonas");
    assert_eq!(messages[1].author.id, kai);
    let quoted = messages[2].reply.as_ref().unwrap().author.as_ref().unwrap();
    assert_eq!(quoted.name, "Jonas B.");
    assert_eq!(s.dm(id(200)).unwrap().peer.name, "Jonas B.");
    assert_eq!(
        s.dm(id(200)).unwrap().peer.avatar_url.as_deref(),
        Some("/a/jonas.png")
    );
    assert_eq!(s.dm(id(201)).unwrap().peer.name, "Kai");
    assert_eq!(s.dm(id(202)).unwrap().peer.name, "Jonas B.");
    let card = &s.profiles[&(jonas, None)];
    assert_eq!(card.name, "Jonas B.");
    assert_eq!(card.username, "jonas.b");
    assert_eq!(card.avatar_url.as_deref(), Some("/a/jonas.png"));
    assert_eq!(card.status_text.as_deref(), Some("unterwegs"));
    assert_eq!(card.accent_color.as_deref(), Some("#336699"));
    assert_eq!(card.avatar_decoration.as_deref(), Some("sterne"));
    assert_eq!(s.profiles[&(kai, None)].name, "Kai");

    // The same update from another server or from `pf`.
    let before = (
        s.server_details[&id(1)].members.clone(),
        s.channels[&id(100)].messages.clone(),
        s.dms.clone(),
    );
    s.apply_event(&changed);
    let after = (
        s.server_details[&id(1)].members.clone(),
        s.channels[&id(100)].messages.clone(),
        s.dms.clone(),
    );
    assert_eq!(before, after);

    // A profile that does not read changes nobody.
    s.apply_event(&server_event(
        EventKind::E,
        Some(kai),
        serde_json::json!({"k": "m", "profile": {"user_id": kai, "avatar_url": "/x.png"}}),
    ));
    assert_eq!(s.server_details[&id(1)].members[1].name, "Kai");
    assert_eq!(s.server_details[&id(1)].members[1].avatar_url, None);

    // GEL-82: the name style goes along to the member row, the DMs and
    // the friend list; clearing it reaches them too.
    let friend: FriendList = serde_json::from_value(serde_json::json!({
        "friends": [{"user": {"id": jonas, "name": "Jonas", "username": "jonas"},
                     "since": "2026-10-01T00:00:00Z"}]
    }))
    .unwrap();
    s.friends = Some(friend);
    let styled = |style: serde_json::Value| {
        let mut profile = serde_json::json!({
            "user_id": jonas, "name": "Jonas B.", "username": "jonas.b",
            "avatar_url": "/a/jonas.png", "status_text": "unterwegs",
            "accent_color": "#336699", "avatar_decoration": "sterne"});
        profile
            .as_object_mut()
            .unwrap()
            .extend(style.as_object().unwrap().clone());
        server_event(
            EventKind::E,
            Some(jonas),
            serde_json::json!({"k": "m", "profile": profile}),
        )
    };
    let italic_teal = PersonStyle {
        name_font: Some(NameFont::Italic),
        name_color: Some(RoleColor::Teal),
        tag: Some(ServerTag {
            server_id: id(9),
            text: "FILM".into(),
            emoji: Some("🎬".into()),
        }),
    };
    for (event, style) in [
        (
            styled(
                serde_json::json!({"name_font": "italic", "name_color": "teal",
                "tag": {"server_id": id(9), "text": "FILM", "emoji": "🎬"}}),
            ),
            italic_teal.clone(),
        ),
        (styled(serde_json::json!({})), PersonStyle::default()),
    ] {
        s.apply_event(&event);
        assert_eq!(s.server_details[&id(1)].members[0].style, style);
        assert_eq!(s.dm(id(200)).unwrap().peer.style, style);
        assert_eq!(s.friends.as_ref().unwrap().friends[0].user.style, style);
        assert_eq!(s.dm(id(201)).unwrap().peer.style, PersonStyle::default());
    }
    // GEL-335: and so does the frame around their avatar.
    let frame = FrameStyle {
        avatar_decoration: Some("sterne".into()),
        accent_color: Some("#336699".into()),
    };
    assert_eq!(s.dm(id(200)).unwrap().peer.frame, frame);
    assert_eq!(s.friends.as_ref().unwrap().friends[0].frame, frame);
    assert_eq!(s.dm(id(201)).unwrap().peer.frame, FrameStyle::default());

    // GEL-98: someone I block shows no server tag in our DM.
    s.blocks = Some(
        serde_json::from_value(serde_json::json!([{
            "id": jonas, "name": "Jonas", "avatar_url": null,
            "created_at": "2026-10-01T00:00:00Z",
        }]))
        .unwrap(),
    );
    s.apply_event(&styled(serde_json::json!({
        "tag": {"server_id": id(9), "text": "FILM", "emoji": null}
    })));
    assert_eq!(s.dm(id(200)).unwrap().peer.style.tag, None);
}

/// My own name in a DM shows the tag I wear, which only the choice knows
/// (GEL-98); one that does not show at the moment is none.
#[test]
fn my_own_style_has_the_tag_i_wear() {
    let mut s = workspace();
    let tag = |s: &State| s.my_style().and_then(|style| style.tag);
    assert!(s.me().is_some());
    assert_eq!(tag(&s), None);
    for (tags, shown) in [
        (
            serde_json::json!([{"server_id": id(9), "name": "Filmclub", "text": "FILM"}]),
            Some("FILM"),
        ),
        (serde_json::json!([]), None),
    ] {
        let choices = serde_json::json!({"server_id": id(9), "tags": tags});
        s.server_tags = Some(serde_json::from_value(choices).unwrap());
        assert_eq!(tag(&s).map(|t| t.text).as_deref(), shown);
    }
}

/// `k: "a"` with `channel_deleted` (GEL-278): the channel leaves the
/// server's detail at once; without it the detail waits for the
/// refetch.
#[test]
fn a_deleted_channel_leaves_the_detail_at_once() {
    let mut s = workspace();
    let channels = |s: &State| s.server_details[&id(1)].channels.len();
    s.apply_event(&server_event(
        EventKind::E,
        None,
        serde_json::json!({"k": "a"}),
    ));
    assert_eq!(channels(&s), 1);
    let deleted = server_event(
        EventKind::E,
        None,
        serde_json::json!({"k": "a", "channel_deleted": id(100)}),
    );
    assert_eq!(deleted.deleted_channel(), Some(id(100)));
    assert_eq!(s.apply_event(&deleted), None);
    assert_eq!(channels(&s), 0);
}

/// GEL-321 (web memberListRows.test.ts): online and idle members are
/// listed under their highest role shown apart, by rank, each with their
/// own presence; offline members and roles not shown apart stay under the
/// presence groups.
#[test]
fn member_groups_list_online_members_under_their_role_shown_apart() {
    use crate::store::{MemberGroup, MemberHeading};
    let mut s = State::default();
    let member = |n: u128, name: &str, roles: &[u128]| {
        serde_json::json!({"user_id": id(n), "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
            "avatar_url": null,
            "role_ids": roles.iter().map(|r| id(*r)).collect::<Vec<_>>(),
            "joined_at": "2026-10-01T00:00:00Z", "status_text": null,
            "accent_color": null, "avatar_decoration": null, "role": "member"})
    };
    let mut bot = member(6, "Wetter", &[51]);
    bot["bot"] = true.into();
    let role = |n: u128, name: &str, position: i32, hoist: bool| {
        serde_json::json!({"id": id(n), "server_id": id(1), "name": name,
            "color": "blue", "permissions": [], "position": position, "hoist": hoist,
            "created_at": "2026-10-01T00:00:00Z"})
    };
    let detail: ServerDetail = serde_json::from_value(serde_json::json!({
        "id": id(1), "name": "Wohnzimmer", "owner_id": id(9), "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "permissions": [], "blocked": false, "member_permissions": [],
        "roles": [
            role(50, "Stammgäste", 2, true),
            role(51, "Moderation", 1, true),
            role(52, "Leitung", 0, false),
        ],
        "categories": [], "channels": [],
        "members": [
            member(1, "Ada", &[52, 51, 50]),
            member(2, "Bob", &[50]),
            member(3, "Cy", &[52]),
            member(4, "Dee", &[51]),
            member(5, "Eve", &[]),
            // GEL-292: a bot's roles do not place it, and it has no presence.
            bot,
        ], "emoji": [],
    }))
    .unwrap();
    s.server_details.insert(id(1), detail);
    for (n, st) in [
        (1, PresenceStatus::Online),
        (2, PresenceStatus::Idle),
        (3, PresenceStatus::Online),
        (5, PresenceStatus::Dnd),
    ] {
        s.apply_presence(id(1), Some(id(n)), Some(st), None);
    }
    let shape = |groups: Vec<MemberGroup<'_>>| -> Vec<(String, Vec<(String, PresenceStatus)>)> {
        groups
            .into_iter()
            .map(|g| {
                let heading = match g.heading {
                    MemberHeading::Role(r) => r.name.clone(),
                    MemberHeading::Presence(st) => format!("{st:?}"),
                    MemberHeading::Bots => "Bots".to_owned(),
                };
                let members = g
                    .members
                    .iter()
                    .map(|(m, st)| (m.name.clone(), *st))
                    .collect();
                (heading, members)
            })
            .collect()
    };
    let online = PresenceStatus::Online;
    assert_eq!(
        shape(s.member_groups(id(1))),
        [
            // Ada's highest role, "Leitung", is not shown apart.
            ("Moderation".to_owned(), vec![("Ada".to_owned(), online)]),
            (
                "Stammgäste".to_owned(),
                vec![("Bob".to_owned(), PresenceStatus::Idle)]
            ),
            (
                "Online".to_owned(),
                vec![
                    ("Cy".to_owned(), online),
                    // Do not disturb is listed under Online, with its own dot.
                    ("Eve".to_owned(), PresenceStatus::Dnd)
                ]
            ),
            (
                "Bots".to_owned(),
                vec![("Wetter".to_owned(), PresenceStatus::Offline)]
            ),
            (
                "Offline".to_owned(),
                vec![("Dee".to_owned(), PresenceStatus::Offline)]
            ),
        ]
    );
}

/// GEL-242: the requests that wait for an answer count outside the window
/// (tray, title, launcher), one each: incoming friend requests and message
/// requests. Sent friend requests wait for someone else and do not.
#[test]
fn pending_requests_count_outside_the_window() {
    let now = chrono::Utc::now();
    let person = |n: u128| serde_json::json!({"id": id(n), "name": "Jonas", "username": "jonas", "avatar_url": null});
    let mut s = State::default();
    assert_eq!(s.pending_requests(), 0);
    s.friends = Some(
        serde_json::from_value(serde_json::json!({
            "friends": [],
            "incoming": [{"user": person(1), "created_at": now}],
            "outgoing": [{"user": person(2), "created_at": now}],
        }))
        .unwrap(),
    );
    s.dm_requests = Some(
        serde_json::from_value(serde_json::json!([
            {"id": id(10), "kind": "dm", "callable": false, "created_at": now, "peer": person(3),
             "request": {"incoming": true, "remaining": 0}},
            {"id": id(11), "kind": "dm", "callable": false, "created_at": now, "peer": person(4),
             "request": {"incoming": true, "remaining": 0}},
        ]))
        .unwrap(),
    );
    assert_eq!(s.pending_requests(), 3);
    assert_eq!(
        s.outside_badge(None, now),
        Badge {
            count: 3,
            dot: false
        }
    );
}

/// GEL-162: a call keeps its start while people change and ends with the
/// last of them; its status comes with the snapshot and on its own.
#[test]
fn a_call_lasts_until_its_channel_is_empty() {
    let mut s = State::default();
    let (srv, sofa, kino, ada, bo) = (id(1), id(2), id(3), id(4), id(5));
    let sig = |s: &mut State, frame: serde_json::Value| {
        let mut frame = frame;
        frame["s"] = serde_json::json!(srv);
        s.apply_sig(&serde_json::from_value(frame).unwrap());
    };
    let calls = |s: &mut State, since: Option<i64>, ahead_ms: i64| {
        let entry = CallEntry {
            c: sofa,
            since,
            status: None,
        };
        s.apply_calls(srv, &[entry], chrono::Duration::milliseconds(ahead_ms));
    };
    let started = |s: &State| {
        let at = s.call(srv, sofa)?.started_at?;
        Some(at.timestamp_millis())
    };
    sig(
        &mut s,
        serde_json::json!({"t": "r", "snap": [{"u": ada, "c": sofa}]}),
    );
    calls(&mut s, Some(60_000), 2_000);
    assert_eq!(started(&s), Some(58_000));
    // The clocks read a little differently later: the duration does not jump.
    calls(&mut s, Some(60_000), 2_900);
    assert_eq!(started(&s), Some(58_000));
    s.apply_voice_status(srv, sofa, Some("Raid".into()));
    sig(&mut s, serde_json::json!({"t": "j", "c": sofa, "u": bo}));
    sig(&mut s, serde_json::json!({"t": "l", "c": sofa, "u": ada}));
    let call = s.call(srv, sofa).expect("Bo is there");
    assert_eq!(call.status.as_deref(), Some("Raid"));
    assert_eq!(started(&s), Some(58_000));
    // The last person is moved out.
    sig(&mut s, serde_json::json!({"t": "j", "c": kino, "u": bo}));
    assert_eq!(s.call(srv, sofa), None);
    // The server lost the start: there is a call without a duration.
    sig(&mut s, serde_json::json!({"t": "j", "c": sofa, "u": ada}));
    calls(&mut s, None, 0);
    assert!(s.call(srv, sofa).is_some());
    assert_eq!(started(&s), None);
}

/// GEL-162: who sits in the channel sets and clears its status; managers and
/// moderators clear it from outside.
#[test]
fn a_status_is_for_those_inside_and_managers() {
    let (home, sofa, me) = (id(1), id(3), id(5));
    let rights = |permissions: &[&str], inside: bool, status: Option<&str>| {
        let mut s = voice_server(permissions, None);
        if inside {
            s.voice.get_mut(&home).unwrap().insert(me, seat_in(sofa));
        }
        s.apply_voice_status(home, sofa, status.map(str::to_owned));
        let StatusRights { set, clear } = s.status_rights(home, sofa);
        (set, clear)
    };
    assert_eq!(rights(&[], true, Some("Raid")), (true, true));
    assert_eq!(rights(&[], true, None), (true, false));
    assert_eq!(rights(&[], false, Some("Raid")), (false, false));
    for right in ["manage_channels", "moderate_members"] {
        assert_eq!(rights(&[right], false, Some("Raid")), (false, true));
        assert_eq!(rights(&[right], false, None), (false, false));
    }
}

/// GEL-202: one ring per voice channel, the latest, for two minutes; none
/// into the channel the account sits in, here or on another device.
#[test]
fn a_ring_stays_until_it_is_over_or_the_account_is_there() {
    let mut s = calls_state();
    s.session = Session::Authenticated(Box::new(
        serde_json::from_value(serde_json::json!({
            "id": id(1), "email": "ada@example.test", "name": "Ada", "username": "ada",
            "username_chosen": true, "created_at": "2026-10-01T00:00:00Z", "locale": "de", "time_format": "auto",
        }))
        .unwrap(),
    ));
    let notice = |n: u128, name: &str| RingNotice {
        id: id(n),
        at: chrono::Utc::now(),
        u: Author {
            id: id(n),
            name: name.into(),
            avatar_url: None,
            deleted: false,
            bot: false,
            webhook: false,
        },
        q: false,
    };
    let now = Instant::now();
    let names = |s: &State, at: Instant| -> Vec<(String, String)> {
        s.open_rings(at)
            .into_iter()
            .map(|open| (open.ring.from.name, open.channel_name))
            .collect()
    };
    let shown = |from: &str, channel: &str| (from.to_owned(), channel.to_owned());

    s.ring_arrived(id(1), id(10), notice(2, "Bo"), now);
    s.ring_arrived(id(1), id(11), notice(3, "Cy"), now);
    s.ring_arrived(id(1), id(10), notice(4, "Dee"), now);
    assert_eq!(
        names(&s, now),
        [shown("Cy", "Kino"), shown("Dee", "Lounge")],
        "Dee stands for the Lounge"
    );
    assert!(names(&s, now + RING_FOR).is_empty());

    // Another device took the Lounge's call: only its notice goes here.
    seat(&mut s, 1, 10);
    assert!(s.settle_rings().is_empty());
    assert_eq!(names(&s, now), [shown("Cy", "Kino")]);
    s.ring_arrived(id(1), id(10), notice(2, "Bo"), now);
    assert_eq!(names(&s, now).len(), 1, "already there");

    // This app joins Kino: the other devices are to hear of it.
    s.voice_self.channel = Some(id(11));
    assert_eq!(s.settle_rings(), [id(11)]);
    assert!(names(&s, now).is_empty());

    s.ring_arrived(id(1), id(12), notice(2, "Bo"), now);
    s.ring_over(id(12));
    assert!(names(&s, now).is_empty(), "answered");
}

/// GEL-322: a call in a conversation rings for 30 seconds; the account's
/// own join ends it, which the server tells the other devices itself.
#[test]
fn a_conversations_call_rings_for_thirty_seconds() {
    let mut s = State::default();
    let dm = id(5);
    let ada = || RingNotice {
        id: id(9),
        at: chrono::Utc::now(),
        u: Author {
            id: id(2),
            name: "Ada".into(),
            avatar_url: None,
            deleted: false,
            bot: false,
            webhook: false,
        },
        q: false,
    };
    let now = Instant::now();
    let rings = |s: &State, after: u64| {
        s.open_rings(now + Duration::from_secs(after))
            .into_iter()
            .map(|open| (open.ring.is_call(), open.channel_name))
            .collect::<Vec<_>>()
    };
    s.ring_arrived(dm, dm, ada(), now);
    // Its conversation is not read yet: it is called by who calls.
    assert_eq!(rings(&s, 29), [(true, "Ada".to_owned())]);
    assert!(rings(&s, 30).is_empty());

    (s.voice_self.server, s.voice_self.channel) = (Some(dm), Some(dm));
    assert!(s.settle_rings().is_empty());
    assert!(rings(&s, 0).is_empty());
}

/// GEL-322: a conversation is a voice channel without a server, so its call
/// subscribes to the channel alone.
#[test]
fn a_conversations_call_subscribes_to_no_server() {
    let topics = |server: Uuid, channel: Uuid| {
        let mut s = State::default();
        (s.voice_self.server, s.voice_self.channel) = (Some(server), Some(channel));
        s.desired_topics()
    };
    assert_eq!(topics(id(5), id(5)), [Topic::dm(id(5))]);
    assert_eq!(
        topics(id(1), id(5)),
        [Topic::server(id(1)), Topic::channel(id(1), id(5))]
    );
}

// ------------------------------------------------- "Gerade aktiv" (GEL-241)

/// [`calls_state`] with Bo (2) signed in and a second server (2),
/// "Spieleabend", with the voice channel Garten (20) and the same people.
fn two_servers_state() -> State {
    let mut s = calls_state();
    let mut evening = s.server_details[&id(1)].clone();
    evening.server.id = id(2);
    evening.server.name = "Spieleabend".into();
    evening.channels.truncate(1);
    evening.channels[0].id = id(20);
    evening.channels[0].stored_name = "Garten".into();
    s.servers.push(evening.server.clone());
    s.server_details.insert(id(2), evening);
    s.session = Session::Authenticated(Box::new(
        serde_json::from_value(serde_json::json!({
            "id": id(2), "email": "bo@example.test", "name": "Bo", "username": "bo", "username_chosen": true,
            "email_verified": true, "created_at": "2026-10-01T00:00:00Z",
            "locale": "de", "time_format": "auto",
        }))
        .unwrap(),
    ));
    s
}

fn seat_evening(s: &mut State, user: u128) {
    seat(s, user, 20);
    let moved = s.voice.get_mut(&id(1)).unwrap().remove(&id(user)).unwrap();
    s.voice.entry(id(2)).or_default().insert(id(user), moved);
}

fn go_live(s: &mut State, server: u128, channel: u128, user: u128) {
    s.live
        .entry(id(server))
        .or_default()
        .entry(id(channel))
        .or_default()
        .push(id(user));
}

fn befriend(s: &mut State, user: u128) {
    s.friends = serde_json::from_value(serde_json::json!({
        "friends": [{"user": {"id": id(user), "name": "x", "username": "x", "avatar_url": null},
            "since": "2026-10-01T00:00:00Z"}],
        "incoming": [], "outgoing": []
    }))
    .unwrap();
}

fn block(s: &mut State, user: u128) {
    s.blocks = serde_json::from_value(serde_json::json!([{
        "id": id(user), "name": "x", "username": "x", "avatar_url": null,
        "created_at": "2026-10-01T00:00:00Z"
    }]))
    .unwrap();
}

fn channels_of(calls: &[ActiveCall]) -> Vec<&str> {
    calls.iter().map(|c| c.channel_name.as_str()).collect()
}

#[test]
fn active_calls_put_a_live_first_then_a_friend_then_the_fuller_one() {
    let mut s = two_servers_state();
    seat(&mut s, 1, 10);
    for user in [3, 4] {
        seat(&mut s, user, 11);
    }
    seat_evening(&mut s, 5);
    befriend(&mut s, 5);
    assert_eq!(
        channels_of(&s.active_calls(None)),
        ["Garten", "Kino", "Lounge"]
    );
    go_live(&mut s, 1, 10, 1);
    assert_eq!(
        channels_of(&s.active_calls(None)),
        ["Lounge", "Garten", "Kino"]
    );
}

#[test]
fn active_calls_leave_out_blocked_servers_and_unlisted_channels() {
    let mut s = two_servers_state();
    seat(&mut s, 1, 10);
    seat(&mut s, 3, 99);
    seat_evening(&mut s, 5);
    s.servers[1].blocked = true;
    assert_eq!(channels_of(&s.active_calls(None)), ["Lounge"]);
    // Without the detail the row waits.
    s.server_details.remove(&id(1));
    assert!(s.active_calls(None).is_empty());
}

#[test]
fn an_active_call_only_counts_blocked_people_and_watches_neither_them_nor_oneself() {
    let mut s = two_servers_state();
    for user in [1, 2, 3, 4, 77] {
        seat(&mut s, user, 10);
    }
    for user in [2, 3, 4] {
        go_live(&mut s, 1, 10, user);
    }
    block(&mut s, 3);
    let calls = s.active_calls(None);
    let names: Vec<&str> = calls[0].people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Bo", "Dee", "Ada"]);
    assert_eq!(calls[0].count, 5);
    assert_eq!(calls[0].watch, [id(4)]);
}

/// The own seat, where the call is, before the gateway's echo.
#[test]
fn an_active_call_counts_the_own_seat_at_once() {
    let mut s = two_servers_state();
    seat(&mut s, 2, 11);
    let calls = s.active_calls(Some((id(1), id(10))));
    assert_eq!(channels_of(&calls), ["Lounge"]);
    assert_eq!(calls[0].count, 1);
}

#[test]
fn a_person_is_where_they_are_live_otherwise_in_the_first_server() {
    let mut s = two_servers_state();
    assert_eq!(s.person_call(id(1)), None);
    seat(&mut s, 1, 10);
    let here = s.voice[&id(1)][&id(1)];
    seat_evening(&mut s, 1);
    s.voice.get_mut(&id(1)).unwrap().insert(id(1), here);
    let place = |s: &State| s.person_call(id(1)).map(|c| (c.channel_name, c.live));
    assert_eq!(place(&s), Some(("Lounge".into(), false)));
    go_live(&mut s, 2, 20, 1);
    assert_eq!(place(&s), Some(("Garten".into(), true)));
    block(&mut s, 1);
    assert_eq!(place(&s), None);
}

#[test]
fn held_rows_keep_their_places_an_ended_one_too_and_a_new_one_comes_last() {
    let mut s = two_servers_state();
    for user in [1, 3] {
        seat(&mut s, user, 10);
    }
    seat(&mut s, 4, 11);
    let before = fresh_rows(s.active_calls(None));
    s.voice.get_mut(&id(1)).unwrap().retain(|u, _| *u == id(4));
    seat_evening(&mut s, 5);
    go_live(&mut s, 2, 20, 5);
    let rows = held_rows(before, s.active_calls(None));
    let shown: Vec<(&str, bool)> = rows
        .iter()
        .map(|row| (row.call.channel_name.as_str(), row.ended))
        .collect();
    assert_eq!(
        shown,
        [("Lounge", true), ("Kino", false), ("Garten", false)]
    );
}

/// A deleted message the reader can still bring back stays out of sight
/// through a fresh page and an edit, and comes back as it is by then.
#[test]
fn a_withheld_message_comes_back_as_it_is_now() {
    let mut c = ChannelMessages::default();
    c.replace(page(vec![message(1, 10, 1), message(2, 20, 1)]));
    assert!(c.withhold(id(1)));
    let shown = |c: &ChannelMessages| c.messages.iter().map(|m| m.id).collect::<Vec<_>>();
    c.replace(page(vec![message(1, 10, 1), message(2, 20, 1)]));
    let mut edited = message(1, 10, 2);
    edited.content = "neu".into();
    c.upsert(edited);
    assert_eq!(shown(&c), [id(2)]);
    assert!(c.give_back(id(1)));
    assert_eq!(shown(&c), [id(1), id(2)]);
    assert_eq!(c.messages[0].content, "neu");
    // Deleted on another device meanwhile: nothing to bring back.
    c.withhold(id(1));
    c.remove(id(1));
    assert!(!c.give_back(id(1)));
}

fn orders(rows: &[Message]) -> Vec<i64> {
    rows.iter().map(|m| m.created_order).collect()
}

fn rows(range: std::ops::RangeInclusive<u128>) -> Vec<Message> {
    range.map(|n| message(n, n as i64 * 10, 0)).collect()
}

fn more(messages: Vec<Message>) -> MessagePage {
    let mut page = page(messages);
    page.has_more = true;
    page
}

/// Rows 10 to 15 of a conversation whose newest message is 30.
fn apart() -> ChannelMessages {
    let mut c = ChannelMessages::default();
    c.set_apart(more(rows(10..=15)), 30);
    c
}

/// What comes live waits past the hole until the last page closes it; an
/// edit of a message in the hole is no new one.
#[test]
fn live_messages_wait_behind_the_hole() {
    let mut c = apart();
    c.upsert(message(31, 310, 0));
    c.upsert(message(20, 200, 4));
    assert_eq!(orders(&c.messages), [10, 11, 12, 13, 14, 15]);
    assert_eq!(orders(c.latest()), [31]);

    let from = c.messages.last().unwrap().order_key();
    c.take_newer(more(rows(16..=25)), from);
    assert_eq!(orders(c.latest()), [31]);
    let from = c.messages.last().unwrap().order_key();
    c.take_newer(page(rows(26..=30)), from);
    assert!(c.apart.is_none());
    assert_eq!(
        orders(&c.messages),
        [(10..=30).collect(), vec![31]].concat()
    );
}

/// Deleted while its page was on the way or while it waited: it stays away.
#[test]
fn deleted_messages_do_not_come_with_a_newer_page() {
    let mut c = apart();
    c.upsert(message(31, 310, 0));
    c.remove(id(31));
    c.remove(id(17));
    let from = c.messages.last().unwrap().order_key();
    c.take_newer(page(rows(16..=18)), from);
    assert_eq!(orders(&c.messages), [10, 11, 12, 13, 14, 15, 16, 18]);
}

/// To the newest: its page takes the place of the rows, with what came
/// live after it.
#[test]
fn the_newest_page_replaces_rows_apart_from_it() {
    let mut c = apart();
    c.upsert(message(31, 310, 0));
    c.merge_latest(more(rows(25..=30)));
    assert!(c.apart.is_none() && c.has_more);
    assert_eq!(orders(&c.messages), [25, 26, 27, 28, 29, 30, 31]);
}

/// The conversation was empty when the page was read; a message came live
/// before the answer did.
#[test]
fn an_empty_page_keeps_a_message_that_came_live_meanwhile() {
    let mut c = ChannelMessages::default();
    c.replace(page(vec![]));
    c.upsert(message(1, 10, 1));
    c.merge_latest(page(vec![]));
    assert_eq!(shown(&c), [id(1)]);

    // The same behind missed events.
    let mut c = ChannelMessages::default();
    c.replace(page(vec![]));
    c.missed();
    c.upsert(message(1, 10, 1));
    c.merge_latest(page(vec![]));
    assert_eq!(shown(&c), [id(1)]);
}

/// Deleted while the events were missed: also the newest rows go, and the
/// oldest of a conversation that is one page long.
#[test]
fn rows_deleted_during_missed_events_go_with_the_newest_page() {
    let mut c = ChannelMessages::default();
    c.replace(page(rows(1..=4)));
    c.missed();
    c.upsert(message(9, 90, 9));
    c.merge_latest(page(rows(2..=3)));
    assert_eq!(shown(&c), [id(2), id(3), id(9)]);
    c.missed();
    c.merge_latest(page(vec![]));
    assert!(shown(&c).is_empty());
}

/// A page read before an edit came does not bring the old text back.
#[test]
fn an_edit_outlives_a_page_read_before_it() {
    let mut s = State::default();
    s.channel_mut(id(100)).replace(more(rows(10..=12)));
    let mut edited = message(5, 50, 1);
    edited.content = "neu".into();
    let edit = server_event(EventKind::E, Some(id(5)), serde_json::json!(edited));
    s.apply_event(&EventFrame {
        c: Some(id(100)),
        ..edit
    });
    let c = s.channel_mut(id(100));
    c.prepend(page(rows(1..=9)));
    assert_eq!(c.get(id(5)).unwrap().content, "neu");
    assert_eq!(orders(&c.messages), (1..=12).collect::<Vec<_>>());
}

/// Older messages come before a page whose own were all deleted.
#[test]
fn a_page_deleted_whole_still_has_older_ones_before_it() {
    let mut c = ChannelMessages::default();
    c.replace(more(rows(10..=12)));
    for n in 10..=12 {
        c.remove(id(n));
    }
    assert_eq!(c.oldest_cursor(), Some(message(10, 100, 0).cursor()));
    c.prepend(page(rows(1..=9)));
    assert_eq!(orders(&c.messages), (1..=9).collect::<Vec<_>>());
}

/// The same for rows apart from the newest.
#[test]
fn older_messages_join_rows_apart_that_were_all_deleted() {
    let mut c = apart();
    for n in 10..=15 {
        c.remove(id(n));
    }
    c.prepend(page(rows(1..=9)));
    assert_eq!(orders(&c.messages), (1..=9).collect::<Vec<_>>());
}

/// The newest page was read before all its messages were deleted: older
/// rows that came meanwhile are not newer than it, with a hole between.
#[test]
fn a_page_deleted_whole_on_its_way_hides_no_hole() {
    let mut c = ChannelMessages::default();
    c.replace(more(rows(10..=12)));
    for n in (10..=12).chain(20..=22) {
        c.remove(id(n));
    }
    c.prepend(more(rows(7..=9)));
    c.merge_latest(more(rows(20..=22)));
    c.upsert(message(23, 230, 0));
    assert_eq!(orders(&c.messages), [23]);
}

/// Taken back after the list went elsewhere: as a row it would hide the
/// messages between.
#[test]
fn a_delete_taken_back_hides_no_hole() {
    let mut c = ChannelMessages::default();
    c.replace(more(rows(10..=15)));
    c.withhold(id(12));
    c.merge_latest(more(rows(30..=35)));
    assert!(c.give_back(id(12)));
    assert_eq!(orders(&c.messages), (30..=35).collect::<Vec<_>>());

    // The last of rows apart from the newest is one of them again.
    let mut c = apart();
    c.withhold(id(15));
    assert!(c.give_back(id(15)));
    assert_eq!(orders(&c.messages), (10..=15).collect::<Vec<_>>());
}

/// The answer to my message comes when the list begins after it: it is
/// sent, and no row.
#[test]
fn a_message_sent_before_all_the_rows_is_not_still_sending() {
    let mut s = State::default();
    let c = s.channel_mut(id(100));
    c.replace(more(rows(10..=15)));
    let sending = PendingMessage::new(id(100), "x".into(), chrono::Utc::now());
    let mut sent = message(5, 50, 0);
    sent.nonce = Some(sending.nonce);
    c.pending.push(sending);
    s.apply_message(sent);
    let c = s.channel_mut(id(100));
    assert!(c.pending.is_empty());
    assert_eq!(orders(&c.messages), (10..=15).collect::<Vec<_>>());
}

/// The newest page was read before a message came live: letting go of the
/// rows apart from it keeps that one.
#[test]
fn a_live_message_outlives_the_rows_apart_from_it() {
    let mut c = apart();
    c.upsert(message(31, 310, 0));
    c.forget_apart();
    c.merge_latest(more(rows(25..=30)));
    assert_eq!(orders(&c.messages), (25..=31).collect::<Vec<_>>());
}

/// It came live behind rows apart from it and was deleted during missed
/// events: the last page, read after them, does not have it.
#[test]
fn a_waiting_message_deleted_during_missed_events_goes() {
    let mut c = apart();
    c.upsert(message(31, 310, 0));
    c.missed();
    c.upsert(message(32, 320, 0));
    let from = c.messages.last().unwrap().order_key();
    c.take_newer(page(rows(16..=30)), from);
    let left = (10..=32).filter(|n| *n != 31);
    assert_eq!(orders(&c.messages), left.collect::<Vec<_>>());
}

/// An edit brought a row from before the page, the first there was. Its
/// deletion was missed: the rows read again take it away.
#[test]
fn a_row_before_the_first_page_goes_when_it_was_deleted() {
    let mut c = ChannelMessages::default();
    c.replace(page(rows(10..=12)));
    c.upsert(message(5, 50, 1));
    c.missed();
    c.merge_latest(more(rows(12..=20)));
    let (from, asked) = (c.recheck().unwrap(), c.unsure().unwrap());
    assert_eq!(c.take_recheck(page(rows(10..=20)), from, asked), None);
    assert_eq!(orders(&c.messages), (10..=20).collect::<Vec<_>>());
}

/// The rows apart from the newest went on past what came live behind them:
/// all of them are read again after missed events.
#[test]
fn rows_past_a_waiting_message_are_read_again_too() {
    let mut c = apart();
    c.upsert(message(31, 310, 0));
    c.take_newer(more(rows(16..=35)), message(15, 150, 0).order_key());
    c.missed();
    c.take_newer(page(rows(36..=40)), message(35, 350, 0).order_key());
    let (from, asked) = (c.recheck().unwrap(), c.unsure().unwrap());
    let left = (10..=40).filter(|n| *n != 33);
    let page = page(left.clone().flat_map(|n| rows(n..=n)).collect());
    assert_eq!(c.take_recheck(page, from, asked), None);
    assert_eq!(
        orders(&c.messages),
        left.map(|n| n as i64).collect::<Vec<_>>()
    );
}

/// Two newest pages after missed events: when the one read first comes
/// last, it does not go below the other with a hole between.
#[test]
fn a_late_newest_page_hides_no_hole() {
    let mut c = ChannelMessages::default();
    c.replace(more(rows(20..=25)));
    c.missed();
    c.merge_latest(more(rows(40..=45)));
    c.merge_latest(more(rows(20..=25)));
    assert_eq!(orders(&c.messages), (40..=45).collect::<Vec<_>>());
}

/// Messages were missed, then I wrote one, and only then the client hears
/// that some are missing: mine does not hide the hole above it.
#[test]
fn a_message_of_mine_hides_no_hole_of_missed_events() {
    let mut s = State::default();
    s.channel_mut(id(100)).replace(page(rows(1..=3)));
    s.apply_sent(message(9, 90, 0));
    s.events_missed(None);
    let c = s.channel_mut(id(100));
    c.merge_latest(more(rows(6..=9)));
    assert_eq!(orders(&c.messages), [6, 7, 8, 9]);
    assert!(c.has_more);
}

/// Its own event says that nothing was missed before it.
#[test]
fn a_message_of_mine_joins_the_rows_with_its_event() {
    let mut s = State::default();
    s.channel_mut(id(100)).replace(page(rows(1..=3)));
    s.apply_sent(message(9, 90, 0));
    let mine = serde_json::json!(message(9, 90, 0));
    s.apply_event(&EventFrame {
        c: Some(id(100)),
        ..server_event(EventKind::C, Some(id(9)), mine)
    });
    s.events_missed(None);
    let c = s.channel_mut(id(100));
    c.merge_latest(more(rows(9..=12)));
    assert_eq!(orders(&c.messages), [1, 2, 3, 9, 10, 11, 12]);
}
