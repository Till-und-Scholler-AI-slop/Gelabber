//! Every shape in `models.rs` against the API's answers, recorded from a
//! running parity stack (fixtures/, written by record-fixtures.mjs from the
//! parity seed plus a scratch server; fixtures/recorded.json names the
//! recorder's tree): decoding must succeed and encoding must give back the
//! same JSON. A fixture that differs from its hash in recorded.json fails
//! here, a guard against stray edits, not a lock. After merges,
//! e2e-extended.yml records again and compares keys and types, not values.

use gelabber_client::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap()
}

/// Decodes `name` as `T` and checks the round trip is lossless.
fn round_trip<T: DeserializeOwned + Serialize>(name: &str) -> T {
    let json = fixture(name);
    let value: T = serde_json::from_value(json.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let back = serde_json::to_value(&value).unwrap();
    assert_eq!(back, json, "{name} does not round-trip");
    value
}

/// FNV-1a, 64 bits, as record-fixtures.mjs writes it into recorded.json.
fn fnv1a(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// Each fixture is as recorded, and every recorded file is here: a guard
/// against stray edits (recorded.json's hashes could be edited too).
#[test]
fn the_fixtures_are_as_recorded() {
    let dir = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/recorded.json")).unwrap())
            .unwrap();
    let listed = manifest["files"].as_object().unwrap();
    let mut present: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json") && name != "recorded.json")
        .collect();
    present.sort();
    assert_eq!(
        present,
        listed.keys().cloned().collect::<Vec<_>>(),
        "fixtures not recorded, or recorded and gone"
    );
    for (name, hash) in listed {
        let bytes = std::fs::read(format!("{dir}/{name}")).unwrap();
        assert_eq!(
            Some(fnv1a(&bytes).as_str()),
            hash.as_str(),
            "{name} differs from its recording: record the fixtures again with \
             `node desktop/client/tests/record-fixtures.mjs` instead of editing them"
        );
    }
}

#[test]
fn auth_and_account() {
    let session: SessionResponse = round_trip("session");
    assert_eq!(session.user.unwrap().name, "Lena");
    let me: User = round_trip("me");
    assert_eq!(me.email, "lena@example.test");
    assert_eq!(me.locale, "de");
    let mut english = fixture("me");
    english["locale"] = "en".into();
    let user: User = serde_json::from_value(english.clone()).unwrap();
    assert_eq!(user.locale, "en");
    assert_eq!(serde_json::to_value(&user).unwrap(), english);
    assert_eq!(user.time_format, None, "a v0.31 server sends none");
    english["time_format"] = "h12".into();
    let user: User = serde_json::from_value(english.clone()).unwrap();
    assert_eq!(user.time_format.as_deref(), Some("h12"));
    assert_eq!(serde_json::to_value(&user).unwrap(), english);
    let saved: LocaleBody = serde_json::from_value(serde_json::json!({"locale": "en"})).unwrap();
    assert_eq!(saved.locale.as_deref(), Some("en"));
    let profile: PublicProfile = round_trip("user_profile");
    assert_eq!(profile.name, "Jonas");
    let mut named = fixture("me");
    for (chosen, to_pick) in [(true, None), (false, Some("lena"))] {
        named["username_chosen"] = chosen.into();
        let user: User = serde_json::from_value(named.clone()).unwrap();
        assert_eq!(user.username, "lena");
        assert_eq!(user.username_to_pick(), to_pick);
        assert_eq!(serde_json::to_value(&user).unwrap(), named);
    }
    let mail: MailStatus = round_trip("mail");
    assert!(!mail.enabled);
    let themes: ThemeDocument = round_trip("themes");
    assert_eq!(themes, ThemeDocument::default());
    // A new account hears of reactions only in direct messages (GEL-231),
    // and of Lives (GEL-235).
    let privacy: NotificationPrivacy = round_trip("notification_privacy");
    assert_eq!(
        privacy,
        NotificationPrivacy {
            hide_content: false,
            reactions: ReactionNotices::Dms,
            live_notices: true,
        }
    );
    let mut answer = fixture("notification_privacy");
    answer["reactions"] = "all".into();
    answer["live_notices"] = false.into();
    let privacy: NotificationPrivacy = serde_json::from_value(answer.clone()).unwrap();
    assert!(!privacy.live_notices);
    assert_eq!(serde_json::to_value(privacy).unwrap(), answer);
    let gifs: GifStatus = round_trip("gifs");
    assert!(!gifs.enabled && gifs.provider.is_none());
}

#[test]
fn servers_channels_members_invites() {
    let servers: Vec<Server> = round_trip("servers");
    let names: Vec<&str> = servers.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(&names[..2], ["Wohnzimmer", "Spieleabend"]);
    assert_eq!(servers[0].role, Role::Owner);
    assert!(servers[0].can(Permission::ManageServer));
    assert_eq!(servers[1].role, Role::Member);
    assert!(!servers[1].can(Permission::ManageServer));

    let home: ServerDetail = round_trip("server_wohnzimmer");
    assert_eq!(home.members.len(), 5);
    let channels: Vec<(&str, ChannelKind)> =
        home.channels.iter().map(|c| (c.name(), c.kind)).collect();
    assert!(channels.contains(&("allgemein", ChannelKind::Text)));
    assert!(channels.contains(&("Sofa", ChannelKind::Voice)));
    let created: ServerDetail = round_trip("server_create");
    assert_eq!(created.categories.len(), 2);
    let _: ServerDetail = round_trip("server_detail");
    // The text on the overview (GEL-156): none and one.
    let mut detail = fixture("server_detail");
    let welcome = |detail: &serde_json::Value| -> Option<Welcome> {
        let read: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
        read.welcome
    };
    detail["welcome"] = serde_json::Value::Null;
    assert_eq!(welcome(&detail), None);
    detail["welcome"] = serde_json::json!({
        "text": "Hallo", "updated_at": "2026-12-22T10:00:00Z"
    });
    assert_eq!(welcome(&detail).unwrap().text, "Hallo");
    // A channel's topic (GEL-186): a v0.30 server's channels have no such
    // key (remove in v0.32).
    let topic = |detail: &serde_json::Value| {
        let read: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
        (read.knows_topics(), read.channels[0].topic.clone())
    };
    let channels = detail["channels"].as_array_mut().unwrap();
    for channel in channels.iter_mut() {
        channel.as_object_mut().unwrap().remove("topic");
    }
    assert_eq!(topic(&detail), (false, None));
    for channel in detail["channels"].as_array_mut().unwrap() {
        channel["topic"] = serde_json::Value::Null;
    }
    assert_eq!(topic(&detail), (true, Some(None)));
    detail["channels"][0]["topic"] = "Was **ansteht**".into();
    let kept = Some(Some("Was **ansteht**".to_owned()));
    assert_eq!(topic(&detail), (true, kept));
    // What it warns of (GEL-264): a v0.31 server's channels have no such
    // key (remove in v0.33), and one a newer server knows reads as none.
    let warning = |detail: &serde_json::Value| {
        let read: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
        (read.knows_warnings(), read.channels[0].content_warning)
    };
    for channel in detail["channels"].as_array_mut().unwrap() {
        channel.as_object_mut().unwrap().remove("content_warning");
    }
    for field in ["adult", "adult_notice", "channel_notices"] {
        detail.as_object_mut().unwrap().remove(field);
    }
    assert_eq!(warning(&detail), (false, None));
    detail["adult"] = false.into();
    detail["channels"][0]["content_warning"] = "adult".into();
    assert_eq!(warning(&detail), (true, Some(ContentWarning::Adult)));
    detail["channels"][0]["content_warning"] = "gore".into();
    assert_eq!(warning(&detail), (true, None));
    // Likewise its rules (GEL-160).
    let rules = |detail: &serde_json::Value| -> Option<Rules> {
        let read: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
        read.rules
    };
    detail["rules"] = serde_json::Value::Null;
    assert_eq!(rules(&detail), None);
    detail["rules"] = serde_json::json!({"text": "Kein Spam", "required": true, "version": 2});
    assert_eq!(rules(&detail).unwrap().version, 2);
    let _: Invite = round_trip("invite");
    let _: Vec<Invite> = round_trip("invites");
    let preview: InvitePreview = round_trip("invite_preview");
    assert!(!preview.member && preview.server.member_count == 1);
    let _: Server = round_trip("join");
    let ticket: MediaTicket = round_trip("ticket");
    assert_eq!(ticket.media_path, "/media/ws");
    let presign: Presigned = round_trip("presign");
    assert_eq!(presign.headers["Content-Length"], "5");
}

#[test]
fn messages_and_dms() {
    let page: MessagePage = round_trip("messages_allgemein");
    assert!(!page.has_more);
    assert_eq!(page.messages.len(), 10);
    assert_eq!(page.messages[0].content, "Hallo zusammen! 👋");
    let reply = page.messages.iter().find_map(|m| m.reply.as_ref()).unwrap();
    assert_eq!(reply.author.as_ref().unwrap().name, "Mira");
    let code = page
        .messages
        .iter()
        .find(|m| m.content.contains("```"))
        .unwrap();
    assert_eq!(code.reactions.len(), 2);
    let _: MessagePage = round_trip("messages_dm");
    let _: MessagePage = round_trip("search");
    let context: MessageContext = round_trip("context");
    assert!(context.messages.iter().any(|m| m.id == context.target_id));
    let created: Message = round_trip("message_create");
    assert!(created.nonce.is_some());
    let replied: Message = round_trip("message_reply");
    assert_eq!(replied.mentions.len(), 1);
    assert_eq!(
        replied.reply.unwrap().excerpt.as_deref(),
        Some("Erste **Nachricht** ▒▒▒")
    );
    let reacted: Message = round_trip("reaction");
    assert_eq!(reacted.reactions[0].emoji, "👍");
    let edited: Message = round_trip("edit");
    assert!(edited.edited_at.is_some() && edited.is_newer_than(&reacted));
    let dms: Vec<DirectMessage> = round_trip("dms");
    assert_eq!(dms[0].peer.name, "Jonas");
    let _: DirectMessage = round_trip("dm");
}

/// A send's and an edit's answer is the message, plus the instance caps
/// the server applied when there were any (GEL-154); a cap this app does
/// not know is left out.
#[test]
fn a_send_answer_names_the_mentions_it_dropped() {
    for name in ["message_create", "edit"] {
        let plain: Message = round_trip(name);
        let sent: Sent = serde_json::from_value(fixture(name)).unwrap();
        assert_eq!(sent.message, plain, "{name}");
        assert!(sent.dropped_mentions.is_empty(), "{name}");
        let mut capped = fixture(name);
        capped["dropped_mentions"] = serde_json::json!(["named", "everyone", "later"]);
        let sent: Sent = serde_json::from_value(capped).unwrap();
        assert_eq!(sent.message, plain, "{name}");
        assert_eq!(
            sent.dropped_mentions,
            [DroppedMention::Named, DroppedMention::Everyone]
        );
    }
}

/// GEL-113: the server and its members carry the end of a running
/// timeout; a field left out and `null` both read as none.
#[test]
fn a_timeout_reads_from_the_server_and_its_members() {
    let end = "2026-12-16T15:00:00Z".parse::<Timestamp>().unwrap();
    let mut detail = fixture("server_wohnzimmer");
    let old: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
    assert_eq!(old.server.timeout_until, None);
    assert!(old.members.iter().all(|m| m.timeout_until.is_none()));
    detail["timeout_until"] = "2026-12-16T15:00:00Z".into();
    detail["members"][1]["timeout_until"] = "2026-12-16T15:00:00Z".into();
    detail["members"][2]["timeout_until"] = serde_json::Value::Null;
    let new: ServerDetail = serde_json::from_value(detail).unwrap();
    assert_eq!(new.server.timeout_until, Some(end));
    assert_eq!(new.members[1].timeout_until, Some(end));
    assert_eq!(new.members[2].timeout_until, None);
    let mut servers = fixture("servers");
    servers[0]["timeout_until"] = "2026-12-16T15:00:00Z".into();
    let servers: Vec<Server> = serde_json::from_value(servers).unwrap();
    assert_eq!(servers[0].timeout_until, Some(end));
    assert_eq!(servers[1].timeout_until, None);
    let set: TimeoutSet =
        serde_json::from_value(serde_json::json!({"timeout_until": "2026-12-16T15:00:00Z"}))
            .unwrap();
    assert_eq!(set.timeout_until, end);
}

/// GEL-113: a timeout lasts until its end and not a moment longer.
#[test]
fn a_timeout_lasts_until_its_end() {
    let end = "2026-12-16T15:00:00Z".parse::<Timestamp>().unwrap();
    let second = chrono::Duration::seconds(1);
    assert_eq!(timeout_end(Some(end), end - second), Some(end));
    assert_eq!(timeout_end(Some(end), end), None);
    assert_eq!(timeout_end(Some(end), end + second), None);
    assert_eq!(timeout_end(None, end - second), None);
}

/// `GET /servers/{id}/safety` (GEL-154); a server that set nothing
/// answers no limit and no words.
#[test]
fn a_servers_safety() {
    let safety: ServerSafety = serde_json::from_value(serde_json::json!({
        "mention_limit": 20,
        "blocked_name_words": ["spam", "gratis"],
        "flagged_members": ["00000000-0000-4000-8000-000000000042", "kaputt"],
    }))
    .unwrap();
    assert_eq!(safety.mention_limit, Some(20));
    assert_eq!(safety.blocked_name_words, ["spam", "gratis"]);
    assert_eq!(
        safety.flagged_members,
        ["00000000-0000-4000-8000-000000000042"
            .parse::<uuid::Uuid>()
            .unwrap()]
    );
    let none: ServerSafety = serde_json::from_value(serde_json::json!({
        "mention_limit": null, "blocked_name_words": [], "flagged_members": [],
    }))
    .unwrap();
    assert_eq!(none, ServerSafety::default());
    // `null` switches the limit off; it is sent, not left out.
    let body = ServerSafetyBody {
        mention_limit: None,
        blocked_name_words: vec!["spam".into()],
        wait_minutes: None,
        min_account_age_days: None,
    };
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        serde_json::json!({
            "mention_limit": null, "blocked_name_words": ["spam"],
            "wait_minutes": null, "min_account_age_days": null
        })
    );
}

/// GEL-157: the safety settings carry the two waits and the running
/// pause, and the form sends the waits; a server before them sends none.
#[test]
fn a_servers_raid_protection() {
    let safety: ServerSafety = serde_json::from_value(serde_json::json!({
        "mention_limit": null, "blocked_name_words": [], "flagged_members": [],
        "wait_minutes": 10, "min_account_age_days": 7,
        "joins_pause": {"until": null, "dms": true},
    }))
    .unwrap();
    assert_eq!(safety.wait_minutes, Some(10));
    assert_eq!(safety.min_account_age_days, Some(7));
    assert_eq!(
        safety.joins_pause,
        Some(JoinsPause {
            until: None,
            dms: true
        })
    );
    let old: ServerSafety = serde_json::from_value(serde_json::json!({
        "mention_limit": null, "blocked_name_words": [], "flagged_members": [],
    }))
    .unwrap();
    assert_eq!(
        (old.wait_minutes, old.min_account_age_days, old.joins_pause),
        (None, None, None)
    );
    let body = ServerSafetyBody {
        mention_limit: None,
        blocked_name_words: vec![],
        wait_minutes: Some(1440),
        min_account_age_days: Some(1),
    };
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        serde_json::json!({
            "mention_limit": null, "blocked_name_words": [],
            "wait_minutes": 1440, "min_account_age_days": 1
        })
    );
}

/// GEL-157: the server names the caller's waiting period, and to its
/// moderators the running pause; a field left out and `null` both read as
/// none.
#[test]
fn a_wait_and_a_pause_read_from_the_server() {
    let end = "2026-12-16T15:00:00Z".parse::<Timestamp>().unwrap();
    let mut detail = fixture("server_wohnzimmer");
    let old: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
    assert_eq!(
        (old.server.waiting_until, old.server.joins_pause),
        (None, None)
    );
    detail["waiting_until"] = "2026-12-16T15:00:00Z".into();
    detail["joins_pause"] = serde_json::json!({"until": "2026-12-16T15:00:00Z", "dms": false});
    let new: ServerDetail = serde_json::from_value(detail).unwrap();
    assert_eq!(new.server.waiting_until, Some(end));
    assert_eq!(
        new.server.joins_pause,
        Some(JoinsPause {
            until: Some(end),
            dms: false
        })
    );
    let mut servers = fixture("servers");
    servers[0]["waiting_until"] = serde_json::Value::Null;
    servers[0]["joins_pause"] = serde_json::Value::Null;
    servers[1]["joins_pause"] = serde_json::json!({"until": null, "dms": true});
    let servers: Vec<Server> = serde_json::from_value(servers).unwrap();
    assert_eq!(
        (servers[0].waiting_until, servers[0].joins_pause),
        (None, None)
    );
    assert_eq!(
        servers[1].joins_pause,
        Some(JoinsPause {
            until: None,
            dms: true
        })
    );
    let paused: JoinsPause =
        serde_json::from_value(serde_json::json!({"until": null, "dms": true})).unwrap();
    assert!(paused.dms);
}

/// GEL-203: a server names its default notification level. An update sends
/// only the level.
#[test]
fn a_server_names_its_default_notification_level() {
    let mut detail = fixture("server_wohnzimmer");
    let old: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
    assert_eq!(old.server.default_notify_level, NotificationLevel::All);
    detail["default_notify_level"] = "mentions".into();
    let new: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
    assert_eq!(new.server.default_notify_level, NotificationLevel::Mentions);
    assert_eq!(serde_json::to_value(&new).unwrap(), detail);
    let mut servers = fixture("servers");
    servers[0]["default_notify_level"] = "all".into();
    servers[1]["default_notify_level"] = "mentions".into();
    let servers: Vec<Server> = serde_json::from_value(servers).unwrap();
    assert_eq!(
        (
            servers[0].default_notify_level,
            servers[1].default_notify_level
        ),
        (NotificationLevel::All, NotificationLevel::Mentions)
    );
    let patch = ServerPatch {
        default_notify_level: Some(NotificationLevel::Mentions),
        ..Default::default()
    };
    assert_eq!(
        serde_json::to_value(&patch).unwrap(),
        serde_json::json!({"default_notify_level": "mentions"})
    );
}

/// GEL-130: a server says what its banner and description are.
#[test]
fn a_server_names_its_banner_and_description() {
    let mut server = fixture("servers")[0].clone();
    server["banner_url"] = Value::Null;
    let plain: Server = serde_json::from_value(server.clone()).unwrap();
    assert_eq!((plain.banner_url, plain.description.as_str()), (None, ""));
    server["banner_url"] = "/b.webp".into();
    server["description"] = "Filme.".into();
    let named: Server = serde_json::from_value(server).unwrap();
    assert_eq!(named.banner_url.as_deref(), Some("/b.webp"));
    assert_eq!(named.description, "Filme.");
}

/// GEL-157: what holds a member back ends at its end; a timeout wins over
/// rules to accept (GEL-160), and they over the waiting period.
#[test]
fn a_timeout_wins_over_the_rules_and_they_over_the_wait() {
    let now = "2026-12-16T12:00:00Z".parse::<Timestamp>().unwrap();
    let hour = chrono::Duration::hours(1);
    let mut server: Server = serde_json::from_value(fixture("servers")[0].clone()).unwrap();
    assert_eq!(server.hold(now), None);
    server.waiting_until = Some(now + hour);
    assert_eq!(server.hold(now), Some(Hold::Waiting(now + hour)));
    assert_eq!(server.hold(now + hour), None);
    server.needs_rules = true;
    assert_eq!(server.hold(now), Some(Hold::Rules));
    assert_eq!(server.hold(now + hour), Some(Hold::Rules));
    server.timeout_until = Some(now + hour * 2);
    assert_eq!(server.hold(now), Some(Hold::Timeout(now + hour * 2)));
    server.timeout_until = Some(now - hour);
    assert_eq!(server.hold(now), Some(Hold::Rules));
}

/// GEL-157: a timed pause runs until its end by the clock, an open one
/// until it is resumed; the body asks for hours or for no end.
#[test]
fn a_pause_runs_until_its_end() {
    let now = "2026-12-16T12:00:00Z".parse::<Timestamp>().unwrap();
    let timed = JoinsPause {
        until: Some(now),
        dms: false,
    };
    let second = chrono::Duration::seconds(1);
    assert_eq!(JoinsPause::running(Some(timed), now - second), Some(timed));
    assert_eq!(JoinsPause::running(Some(timed), now), None);
    let open = JoinsPause {
        until: None,
        dms: true,
    };
    assert_eq!(
        JoinsPause::running(Some(open), now + chrono::Duration::days(30)),
        Some(open)
    );
    assert_eq!(JoinsPause::running(None, now), None);
    assert_eq!(
        serde_json::to_value(PauseJoins {
            hours: Some(6),
            dms: true
        })
        .unwrap(),
        serde_json::json!({"hours": 6, "dms": true})
    );
    assert_eq!(
        serde_json::to_value(PauseJoins {
            hours: None,
            dms: false
        })
        .unwrap(),
        serde_json::json!({"hours": null, "dms": false})
    );
}

#[test]
fn read_state_and_notifications() {
    let rows: Vec<ReadState> = round_trip("unread_seeded");
    assert!(rows.iter().any(|r| r.server_id.is_none()));
    let _: Vec<ReadState> = round_trip("unread");
    let row: ReadState = round_trip("read");
    assert_eq!(row.unread_count, 0);
    assert!(!row.suppress_everyone);
    let mut suppressed = fixture("read");
    suppressed["suppress_everyone"] = true.into();
    let row: ReadState = serde_json::from_value(suppressed).unwrap();
    assert!(row.suppress_everyone);
    let setting: NotificationSetting = round_trip("ns_set");
    assert_eq!(setting.level, Some(NotificationLevel::Mentions));
    assert!(setting.muted && setting.muted_until.is_some());
    let _: Vec<NotificationSetting> = round_trip("ns_list");
    // No voice push asked for.
    assert!(!setting.voice);
    let mut asked = fixture("ns_set");
    asked["voice"] = true.into();
    let setting: NotificationSetting = serde_json::from_value(asked.clone()).unwrap();
    assert!(setting.voice);
    assert_eq!(serde_json::to_value(&setting).unwrap(), asked);
    // A change that is not about the voice push does not name it.
    let body = NotificationSettingBody {
        level: None,
        muted: false,
        mute_minutes: None,
        voice: None,
        live: None,
        suppress_everyone: None,
    };
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        serde_json::json!({"level": null, "muted": false})
    );
    // GEL-235: `live: null` is no choice of its own; a server's own choice
    // and a change of it are named.
    assert_eq!(setting.live, None);
    assert!(
        round_trip::<Vec<NotificationSetting>>("ns_list")
            .iter()
            .all(|s| s.live.is_none())
    );
    asked["live"] = false.into();
    let setting: NotificationSetting = serde_json::from_value(asked.clone()).unwrap();
    assert_eq!(setting.live, Some(false));
    assert_eq!(serde_json::to_value(&setting).unwrap(), asked);
    asked["live"] = serde_json::Value::Null;
    let setting: NotificationSetting = serde_json::from_value(asked).unwrap();
    assert_eq!(setting.live, None);
    let live = NotificationSettingBody {
        live: Some(true),
        ..body.clone()
    };
    assert_eq!(
        serde_json::to_value(&live).unwrap(),
        serde_json::json!({"level": null, "muted": false, "live": true})
    );
    // GEL-207: `suppress_everyone` is off until turned on; the switch goes
    // out only when it is turned.
    assert!(!setting.suppress_everyone);
    let mut server = fixture("ns_set");
    server["scope"] = "server".into();
    server["suppress_everyone"] = true.into();
    let setting: NotificationSetting = serde_json::from_value(server).unwrap();
    assert!(setting.suppress_everyone);
    let body = NotificationSettingBody {
        suppress_everyone: Some(true),
        ..body
    };
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        serde_json::json!({"level": null, "muted": false, "suppress_everyone": true})
    );
}

#[test]
fn gateway_frames() {
    let frames = fixture("frames");
    let mut ops = std::collections::BTreeSet::new();
    for frame in frames.as_array().unwrap() {
        let decoded: ServerFrame =
            serde_json::from_value(frame.clone()).unwrap_or_else(|e| panic!("{frame}: {e}"));
        assert_ne!(decoded, ServerFrame::Unknown, "{frame}");
        assert_eq!(serde_json::to_value(&decoded).unwrap(), *frame);
        if let ServerFrame::Event(event) = &decoded
            && event.c.is_some()
            && event.t != EventKind::D
        {
            let message = event.message().expect("message payload");
            assert_eq!(Some(message.revision), event.r);
        }
        ops.insert(frame["op"].as_str().unwrap().to_owned());
    }
    for op in ["ok", "p", "sig", "y", "e", "rd", "ns", "lc"] {
        assert!(ops.contains(op), "no {op} frame captured");
    }
    let locale: ServerFrame = serde_json::from_str(r#"{"op":"lc","l":"en"}"#).unwrap();
    assert_eq!(locale, ServerFrame::Locale { l: "en".into() });
    let display: ServerFrame = serde_json::from_str(r#"{"op":"ds"}"#).unwrap();
    assert_eq!(display, ServerFrame::DisplaySettings);
    let clock: ServerFrame = serde_json::from_str(r#"{"op":"tf","f":"h12"}"#).unwrap();
    assert_eq!(clock, ServerFrame::TimeFormat { f: "h12".into() });
}

#[test]
fn live_events_accept_cjson_empty_objects() {
    let mut event = fixture("frames")
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["op"] == "e" && f["t"] == "c")
        .unwrap()
        .clone();
    event["d"]["attachments"] = serde_json::json!({});
    event["d"]["reactions"] = serde_json::json!({});
    event["d"]["mentions"] = serde_json::json!({});
    event["d"]["previews"] = serde_json::json!({});
    let ServerFrame::Event(event) = serde_json::from_value(event).unwrap() else {
        panic!("not an event");
    };
    let message = event.message().unwrap();
    assert!(message.attachments.is_empty() && message.reactions.is_empty());
}

#[test]
fn an_invite_names_its_creator() {
    let mut row = fixture("invite");
    row["creator_name"] = "Jonas".into();
    row["creator_avatar_url"] = "/a.png".into();
    let invite: Invite = serde_json::from_value(row).unwrap();
    assert_eq!(invite.creator_name, "Jonas");
    assert_eq!(invite.creator_avatar_url.as_deref(), Some("/a.png"));
}

/// GEL-127.
#[test]
fn an_invite_names_the_roles_it_gives() {
    let mut row = fixture("invite");
    let invite: Invite = serde_json::from_value(row.clone()).unwrap();
    assert!(invite.role_ids.is_empty());
    let role = "00000000-0000-4000-8000-0000000000d2";
    row["role_ids"] = serde_json::json!([role]);
    let invite: Invite = serde_json::from_value(row).unwrap();
    assert_eq!(invite.role_ids, [role.parse::<uuid::Uuid>().unwrap()]);
}

/// Previews say what their link answered with (GEL-159). A server before
/// v0.16 sends no `kind`, and a kind this app does not know, from a newer
/// server, draws as a page card.
#[test]
fn previews_say_their_kind_and_older_servers_send_pages() {
    let previews: Vec<LinkPreview> = serde_json::from_value(serde_json::json!([
        {"url": "https://a.example/"},
        {"url": "https://a.example/k.gif", "kind": "image",
         "image": {"url": "/api/previews/x/y", "width": 640, "height": 360, "animated": true}},
        {"url": "https://a.example/c.mp4", "kind": "video", "title": "c.mp4"},
        {"url": "https://a.example/l.mp3", "kind": "audio"},
        {"url": "https://a.example/x", "kind": "hologram"},
        {"url": "https://a.example/s.png", "kind": "image",
         "image": {"url": "/api/previews/x/z", "width": 2, "height": 1}},
    ]))
    .unwrap();
    let kinds: Vec<PreviewKind> = previews.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [
            PreviewKind::Page,
            PreviewKind::Image,
            PreviewKind::Video,
            PreviewKind::Audio,
            PreviewKind::Page,
            PreviewKind::Image,
        ]
    );
    assert!(previews[1].image.as_ref().unwrap().animated);
    assert!(!previews[5].image.as_ref().unwrap().animated);
}

/// What a page says about itself (GEL-124) is optional, and a list of
/// images this app cannot read costs the images, not the card.
#[test]
fn previews_read_what_a_page_says_about_itself() {
    let previews: Vec<LinkPreview> = serde_json::from_value(serde_json::json!([
        {"url": "https://a.example/", "author": "Ada", "published_on": "2026-03-01",
         "theme_color": "#ff8800",
         "image": {"url": "/api/previews/x/1", "width": 2, "height": 1},
         "more_images": [{"url": "/api/previews/x/2", "width": 2, "height": 1}, {"url": 7}]},
        {"url": "https://a.example/", "more_images": {}},
    ]))
    .unwrap();
    assert_eq!(previews[0].author.as_deref(), Some("Ada"));
    assert_eq!(previews[0].published_on.as_deref(), Some("2026-03-01"));
    assert_eq!(previews[0].theme_color.as_deref(), Some("#ff8800"));
    let more: Vec<&str> = previews[0]
        .more_images
        .iter()
        .map(|image| image.url.as_str())
        .collect();
    assert_eq!(more, ["/api/previews/x/2"]);
    assert!(previews[1].more_images.is_empty());
    assert!(previews[1].author.is_none());
}

/// A newer server: an unknown role, channel kind, status or event kind, or
/// one element the client cannot read, costs that element at most, never
/// the whole answer.
#[test]
fn a_newer_server_degrades_per_element() {
    let mut servers = fixture("servers");
    let list = servers.as_array_mut().unwrap();
    list[0]["role"] = "admin".into();
    list.push(serde_json::json!({"id": "nope"}));
    let count = list.len();
    let Lenient(decoded) = serde_json::from_value::<Lenient<Server>>(servers).unwrap();
    assert_eq!(decoded.len(), count - 1);
    assert_eq!(decoded[0].role, Role::Member);

    let mut detail = fixture("server_detail");
    let channels = detail["channels"].as_array_mut().unwrap();
    let count = channels.len();
    channels[0]["kind"] = "stage".into();
    let detail: ServerDetail = serde_json::from_value(detail).unwrap();
    assert_eq!(detail.channels.len(), count - 1);

    let mut unread = fixture("unread");
    let count = unread.as_array().unwrap().len();
    unread[0]["level"] = "digest".into();
    let Lenient(rows) = serde_json::from_value::<Lenient<ReadState>>(unread).unwrap();
    assert_eq!(rows.len(), count);
    assert_eq!(rows[0].level, NotificationLevel::Unknown);

    let frame: ServerFrame = serde_json::from_value(serde_json::json!({
        "op": "p", "s": "00000000-0000-0000-0000-000000000001",
        "snap": [
            {"u": "00000000-0000-0000-0000-000000000002", "st": "z"},
            {"u": "00000000-0000-0000-0000-000000000003", "st": "o"},
            {"u": 7, "st": "o"},
        ],
    }))
    .unwrap();
    let ServerFrame::Presence {
        snap: Some(snap), ..
    } = frame
    else {
        panic!("{frame:?}")
    };
    assert_eq!(snap.len(), 2);
    assert_eq!(snap[0].st, PresenceStatus::Online);

    let frame: ServerFrame = serde_json::from_value(serde_json::json!({
        "op": "e", "t": "x", "s": "00000000-0000-0000-0000-000000000001", "n": 3,
    }))
    .unwrap();
    assert!(matches!(
        frame,
        ServerFrame::Event(EventFrame {
            t: EventKind::Unknown,
            n: 3,
            ..
        })
    ));
    let frame: ServerFrame = serde_json::from_value(serde_json::json!({
        "op": "sig", "t": "p", "s": "00000000-0000-0000-0000-000000000001",
        "c": "00000000-0000-0000-0000-000000000002",
        "u": "00000000-0000-0000-0000-000000000003", "k": "hologram",
    }))
    .unwrap();
    assert!(matches!(frame, ServerFrame::Sig(SigFrame { k: None, .. })));
    let frame: ServerFrame = serde_json::from_value(serde_json::json!({
        "op": "sig", "t": "x", "s": "00000000-0000-0000-0000-000000000001",
    }))
    .unwrap();
    assert!(matches!(
        frame,
        ServerFrame::Sig(SigFrame {
            t: SigKind::Unknown,
            ..
        })
    ));
}

/// Who watches a Live (#521), as `backend/api/src/gateway/protocol.rs`
/// writes and reads it.
#[test]
fn watch_frames() {
    let (s, c, u) = (
        "00000000-0000-0000-0000-000000000001",
        "00000000-0000-0000-0000-000000000002",
        "00000000-0000-0000-0000-000000000003",
    );
    let owner = "00000000-0000-0000-0000-000000000004";
    let json = serde_json::json!({"op": "sig", "t": "w", "s": s, "c": c, "u": u, "w": [owner]});
    let frame: ServerFrame = serde_json::from_value(json.clone()).unwrap();
    let ServerFrame::Sig(sig) = &frame else {
        panic!("not a sig frame: {frame:?}");
    };
    assert_eq!(sig.t, SigKind::W);
    assert_eq!(sig.w, Some(vec![owner.parse().unwrap()]));
    assert_eq!(serde_json::to_value(&frame).unwrap(), json);
    // An empty set is a set: it survives the round trip.
    let json = serde_json::json!({"op": "sig", "t": "w", "s": s, "c": c, "u": u, "w": []});
    let frame: ServerFrame = serde_json::from_value(json.clone()).unwrap();
    assert!(matches!(&frame, ServerFrame::Sig(SigFrame { w: Some(w), .. }) if w.is_empty()));
    assert_eq!(serde_json::to_value(&frame).unwrap(), json);
    // Other frames carry none, and an entry this client cannot read drops.
    let frame: ServerFrame =
        serde_json::from_value(serde_json::json!({"op": "sig", "t": "j", "s": s, "c": c, "u": u}))
            .unwrap();
    assert!(matches!(frame, ServerFrame::Sig(SigFrame { w: None, .. })));
    assert!(!serde_json::to_string(&frame).unwrap().contains(r#""w""#));
    let frame: ServerFrame = serde_json::from_value(
        serde_json::json!({"op": "sig", "t": "w", "s": s, "c": c, "u": u, "w": [owner, 7]}),
    )
    .unwrap();
    assert!(matches!(&frame, ServerFrame::Sig(SigFrame { w: Some(w), .. }) if w.len() == 1));

    let request = ClientFrame::Sig {
        t: SigKind::W,
        s: s.parse().unwrap(),
        c: c.parse().unwrap(),
        k: Some(TrackKind::S),
        on: Some(true),
        o: Some(owner.parse().unwrap()),
        x: false,
        ring: false,
        seat: None,
        r: None,
    };
    let json = serde_json::json!(
        {"op": "sig", "t": "w", "s": s, "c": c, "k": "s", "on": true, "o": owner}
    );
    assert_eq!(serde_json::to_value(&request).unwrap(), json);
    assert_eq!(
        serde_json::from_value::<ClientFrame>(json).unwrap(),
        request
    );
    // The other requests name no owner.
    let request = ClientFrame::Sig {
        t: SigKind::J,
        s: s.parse().unwrap(),
        c: c.parse().unwrap(),
        k: None,
        on: None,
        o: None,
        x: false,
        ring: false,
        seat: None,
        r: None,
    };
    assert!(!serde_json::to_string(&request).unwrap().contains(r#""o""#));
    assert!(!serde_json::to_string(&request).unwrap().contains("seat"));
    // A seat of the room view (GEL-205); the first one is 0.
    let request = ClientFrame::Sig {
        t: SigKind::Seat,
        s: s.parse().unwrap(),
        c: c.parse().unwrap(),
        k: None,
        on: None,
        o: None,
        x: false,
        ring: false,
        seat: Some(0),
        r: None,
    };
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        serde_json::json!({"op": "sig", "t": "seat", "s": s, "c": c, "seat": 0})
    );
}

#[test]
fn live_limit_frames() {
    let (s, c, u) = (
        "00000000-0000-0000-0000-000000000001",
        "00000000-0000-0000-0000-000000000002",
        "00000000-0000-0000-0000-000000000003",
    );
    let limit = |json: &serde_json::Value| {
        let frame: ServerFrame = serde_json::from_value(json.clone()).unwrap();
        let ServerFrame::Sig(sig) = frame else {
            panic!("not a sig frame: {frame:?}");
        };
        assert_eq!(sig.t, SigKind::Q);
        sig.r
    };
    let told = |r: &str| serde_json::json!({"op": "sig", "t": "q", "s": s, "c": c, "u": u, "r": r});
    assert_eq!(limit(&told("bw")), Some(LiveLimit::Bw));
    assert_eq!(limit(&told("cpu")), Some(LiveLimit::Cpu));
    // A newer server's reason is none this client can name.
    assert_eq!(limit(&told("weather")), None);
    let over = serde_json::json!({"op": "sig", "t": "q", "s": s, "c": c, "u": u});
    assert_eq!(limit(&over), None);

    let say = |r| {
        serde_json::to_value(ClientFrame::Sig {
            t: SigKind::Q,
            s: s.parse().unwrap(),
            c: c.parse().unwrap(),
            k: None,
            on: None,
            o: None,
            x: false,
            ring: false,
            seat: None,
            r,
        })
        .unwrap()
    };
    assert_eq!(
        say(Some(LiveLimit::Cpu)),
        serde_json::json!({"op": "sig", "t": "q", "s": s, "c": c, "r": "cpu"})
    );
    assert_eq!(
        say(None),
        serde_json::json!({"op": "sig", "t": "q", "s": s, "c": c})
    );
}

/// Roles and limited channels (#516), as `servers/roles.rs` and
/// `servers/channel.rs` write them.
#[test]
fn roles_and_limited_channels() {
    use serde_json::json;
    let (role, other) = (
        "00000000-0000-0000-0000-0000000000d1",
        "00000000-0000-0000-0000-0000000000d2",
    );
    // Wohnzimmer as recorded: the seed's two roles, "spiele" limited to
    // both, and every role a member or channel names is one of them.
    let seeded: ServerDetail = round_trip("server_wohnzimmer");
    let names: Vec<&str> = seeded.roles.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Moderation", "Stammgäste"]);
    let limited: Vec<&str> = seeded
        .channels
        .iter()
        .filter(|c| c.limited)
        .map(|c| c.name())
        .collect();
    assert_eq!(limited, ["spiele"]);
    let named = seeded
        .channels
        .iter()
        .flat_map(|c| &c.role_ids)
        .chain(seeded.members.iter().flat_map(|m| &m.role_ids));
    for id in named {
        assert!(seeded.role(*id).is_some(), "{id}");
    }

    let mut detail = fixture("server_wohnzimmer");
    let server = detail["id"].clone();
    detail["permissions"] = json!(["moderate_members", "send_messages", "can_fly"]);
    detail["roles"] = json!([
        {"id": role, "server_id": server, "name": "Moderation", "color": "blue",
         "permissions": ["moderate_members", "manage_messages", "mention_everyone"],
         "position": 0, "created_at": "2026-01-01T00:00:00Z"},
        {"id": other, "server_id": server, "name": "Stammgäste", "color": "olive",
         "permissions": [], "position": 1, "created_at": "2026-01-01T00:00:00Z"},
        {"id": "nope"}
    ]);
    detail["channels"][0]["limited"] = true.into();
    detail["channels"][0]["role_ids"] = json!([role, other]);
    detail["channels"][1]["limited"] = false.into();
    detail["channels"][1]["role_ids"] = json!([]);
    detail["members"][1]["role_ids"] = json!([role]);
    let decoded: ServerDetail = serde_json::from_value(detail).unwrap();
    assert!(decoded.server.can(Permission::ModerateMembers));
    assert!(!decoded.server.can(Permission::ManageServer));
    assert!(decoded.server.permissions.contains(&Permission::Unknown));
    // The unreadable role drops; an unknown colour reads as amber.
    assert_eq!(decoded.roles.len(), 2);
    let moderation = decoded.role(role.parse().unwrap()).unwrap();
    assert_eq!(moderation.color, RoleColor::Blue);
    assert_eq!(moderation.permissions[0], Permission::ModerateMembers);
    assert_eq!(decoded.roles[1].color, RoleColor::Amber);
    assert!(decoded.channels[0].limited);
    assert_eq!(decoded.channels[0].role_ids.len(), 2);
    assert!(!decoded.channels[1].limited);
    assert_eq!(
        decoded.members[1].role_ids,
        vec![role.parse::<uuid::Uuid>().unwrap()]
    );

    // The canonical order of the server: administrator first (GEL-319),
    // moderate_members after manage_server, create_invites after it
    // (GEL-327), the text flags after send_files (GEL-329), the voice flags
    // between join_voice and go_live (GEL-84), view_channels right after
    // administrator (GEL-103), pin_messages after manage_messages (GEL-116).
    assert_eq!(Permission::ALL.len(), 19);
    assert_eq!(Permission::ALL[0], Permission::Administrator);
    assert_eq!(Permission::ALL[1], Permission::ViewChannels);
    assert_eq!(Permission::ALL[2], Permission::ManageServer);
    assert_eq!(Permission::ALL[3], Permission::ModerateMembers);
    assert_eq!(Permission::ALL[4], Permission::CreateInvites);
    assert_eq!(
        serde_json::to_value(Permission::ViewChannels).unwrap(),
        "view_channels"
    );
    assert_eq!(
        serde_json::from_value::<Permission>(json!("view_channels")).unwrap(),
        Permission::ViewChannels
    );
    assert_eq!(
        serde_json::to_value(Permission::CreateInvites).unwrap(),
        "create_invites"
    );
    assert_eq!(
        Permission::ALL[6..8],
        [Permission::ManageMessages, Permission::PinMessages]
    );
    assert_eq!(
        Permission::ALL[11..14],
        [
            Permission::AddReactions,
            Permission::EmbedLinks,
            Permission::ReadHistory
        ]
    );
    for (flag, name) in [
        (Permission::PinMessages, "pin_messages"),
        (Permission::AddReactions, "add_reactions"),
        (Permission::EmbedLinks, "embed_links"),
        (Permission::ReadHistory, "read_history"),
    ] {
        assert_eq!(serde_json::to_value(flag).unwrap(), name);
        assert_eq!(
            serde_json::from_value::<Permission>(json!(name)).unwrap(),
            flag
        );
    }

    assert_eq!(
        Permission::ALL[14..19],
        [
            Permission::JoinVoice,
            Permission::Speak,
            Permission::Camera,
            Permission::VoiceActivity,
            Permission::GoLive
        ]
    );
    for (flag, name) in [
        (Permission::Speak, "speak"),
        (Permission::Camera, "camera"),
        (Permission::VoiceActivity, "voice_activity"),
    ] {
        assert_eq!(serde_json::to_value(flag).unwrap(), name);
        assert_eq!(
            serde_json::from_value::<Permission>(json!(name)).unwrap(),
            flag
        );
    }

    // GEL-84: what a member may do in a call. Each flag decides on its own.
    let rights = |flags: &[Permission]| {
        let mut server = decoded.server.clone();
        server.permissions = flags.to_vec();
        server.voice_rights(&Talk::Yes)
    };
    let listener = [Permission::JoinVoice];
    assert_eq!(
        rights(&listener),
        VoiceRights {
            speak: false,
            speak_limited: false,
            camera: false,
            voice_activity: false
        }
    );
    assert_eq!(
        rights(&[Permission::JoinVoice, Permission::Speak]),
        VoiceRights {
            speak: true,
            speak_limited: false,
            camera: false,
            voice_activity: false
        }
    );
    assert_eq!(
        rights(&[
            Permission::JoinVoice,
            Permission::Camera,
            Permission::VoiceActivity
        ]),
        VoiceRights {
            speak: false,
            speak_limited: false,
            camera: true,
            voice_activity: true
        }
    );
    // Push-to-talk: the choice where voice activity is allowed, always
    // where it is not.
    assert!(!VoiceRights::ALL.push_to_talk(false));
    assert!(VoiceRights::ALL.push_to_talk(true));
    assert!(rights(&listener).push_to_talk(false));

    // GEL-329: who may react. add_reactions decides, also without
    // send_messages.
    let mut reader = decoded.server.clone();
    reader.permissions = vec![Permission::AddReactions];
    assert!(reader.may_react());
    let mut writer = decoded.server.clone();
    writer.permissions = vec![Permission::SendMessages];
    assert!(!writer.may_react());

    // GEL-103: who sees channels at all. view_channels decides for
    // members; the owner and administrators always see them.
    let mut blind = decoded.server.clone();
    blind.role = Role::Member;
    blind.permissions = vec![Permission::SendMessages];
    assert!(!blind.views_channels());
    let mut viewer = blind.clone();
    viewer.permissions.push(Permission::ViewChannels);
    assert!(viewer.views_channels());
    let mut admin = blind.clone();
    admin.permissions = vec![Permission::Administrator];
    assert!(admin.views_channels());
    let mut owner = blind.clone();
    owner.role = Role::Owner;
    assert!(owner.views_channels());

    // GEL-327: who may invite: create_invites decides.
    let mut member = decoded.server.clone();
    member.permissions = vec![Permission::SendMessages];
    assert!(!member.may_invite());
    member.permissions.push(Permission::CreateInvites);
    assert!(member.may_invite());
    assert_eq!(
        serde_json::to_value(Permission::ModerateMembers).unwrap(),
        "moderate_members"
    );
    assert_eq!(
        serde_json::from_value::<Permission>(json!("administrator")).unwrap(),
        Permission::Administrator
    );
    assert_eq!(
        serde_json::to_value(Permission::Administrator).unwrap(),
        "administrator"
    );
    // GEL-323: twelve colours, then "Keine Farbe" as "none", not `null`;
    // each name reads back as its colour.
    let names = json!([
        "amber", "blue", "green", "pink", "violet", "coral", "red", "yellow", "lime", "teal",
        "indigo", "fuchsia", "none"
    ]);
    assert_eq!(serde_json::to_value(RoleColor::ALL).unwrap(), names);
    let read: Vec<RoleColor> = serde_json::from_value(names).unwrap();
    assert_eq!(read, RoleColor::ALL);
    assert_eq!(RoleColor::NoColor.hex(), None);
    assert!(RoleColor::PALETTE.iter().all(|c| c.hex().is_some()));
    assert_eq!(&RoleColor::ALL[..12], &RoleColor::PALETTE);

    // Request bodies: absent stays absent, `[]` opens a channel again.
    let patch = ChannelPatch {
        name: Some("spiele".into()),
        ..ChannelPatch::default()
    };
    assert_eq!(
        serde_json::to_value(&patch).unwrap(),
        json!({"name": "spiele"})
    );
    let open = ChannelPatch {
        lists: ChannelLists {
            role_ids: Some(Vec::new()),
            ..ChannelLists::default()
        },
        ..ChannelPatch::default()
    };
    assert_eq!(
        serde_json::to_value(&open).unwrap(),
        json!({"role_ids": []})
    );
    let new = NewRole {
        name: "Neue Rolle".into(),
        color: RoleColor::Green,
        color2: None,
        icon: None,
        permissions: Some(Vec::new()),
    };
    assert_eq!(
        serde_json::to_value(&new).unwrap(),
        json!({"name": "Neue Rolle", "color": "green", "permissions": []})
    );
    let rename = RolePatch {
        color: Some(RoleColor::Coral),
        ..RolePatch::default()
    };
    assert_eq!(
        serde_json::to_value(&rename).unwrap(),
        json!({"color": "coral"})
    );
    let assigned: MemberRoles =
        serde_json::from_value(json!({"user_id": other, "role_ids": [role]})).unwrap();
    assert_eq!(assigned.role_ids.len(), 1);
}

/// GEL-82: roles carry a second colour and an icon, people a name font and
/// colour; a value this client does not know reads as none. Requests send them only when set, `""` clears.
#[test]
fn name_styles_and_role_gradients() {
    use serde_json::json;
    let mut role = json!({
        "id": "00000000-0000-0000-0000-0000000000d1",
        "server_id": "00000000-0000-0000-0000-0000000000a1", "name": "Mods",
        "color": "blue", "permissions": [], "position": 0, "hoist": false,
        "mentionable": false, "self_assignable": false, "created_at": "2026-01-01T00:00:00Z"
    });
    let plain: ServerRole = serde_json::from_value(role.clone()).unwrap();
    assert_eq!((plain.color2, plain.icon.as_deref()), (None, None));
    assert_eq!(serde_json::to_value(&plain).unwrap(), role, "nothing added");
    role["color2"] = json!("violet");
    role["icon"] = json!("🛡️");
    let styled: ServerRole = serde_json::from_value(role.clone()).unwrap();
    assert_eq!(styled.color2, Some(RoleColor::Violet));
    assert_eq!(styled.icon.as_deref(), Some("🛡️"));
    assert_eq!(serde_json::to_value(&styled).unwrap(), role);
    for unknown in [json!("mauve"), json!("none"), json!(null)] {
        role["color2"] = unknown;
        let read: ServerRole = serde_json::from_value(role.clone()).unwrap();
        assert_eq!(read.color2, None);
    }

    let mut member = fixture("server_detail")["members"][0].clone();
    let plain: Member = serde_json::from_value(member.clone()).unwrap();
    assert_eq!(plain.style, PersonStyle::default());
    member["name_font"] = json!("italic");
    member["name_color"] = json!("teal");
    let styled: Member = serde_json::from_value(member.clone()).unwrap();
    assert_eq!(
        styled.style,
        PersonStyle {
            name_font: Some(NameFont::Italic),
            name_color: Some(RoleColor::Teal),
            tag: None,
        }
    );
    assert_eq!(serde_json::to_value(&styled).unwrap(), member);
    // GEL-98: the server tag, with and without an emoji.
    let club = "00000000-0000-0000-0000-000000000009";
    for emoji in [json!("🎬"), Value::Null] {
        member["tag"] = json!({"server_id": club, "text": "FILM", "emoji": emoji});
        let tagged: Member = serde_json::from_value(member.clone()).unwrap();
        let tag = tagged.style.tag.as_ref().unwrap();
        assert_eq!((tag.text.as_str(), &json!(tag.emoji)), ("FILM", &emoji));
        assert_eq!(serde_json::to_value(&tagged).unwrap(), member);
    }
    member["tag"] = json!("FILM");
    member["name_font"] = json!("condensed");
    member["name_color"] = json!("mauve");
    let unknown: Member = serde_json::from_value(member).unwrap();
    assert_eq!(unknown.style, PersonStyle::default());

    // Every other payload that carries a styled name.
    let mut me = fixture("me");
    me["name_font"] = json!("bold");
    let me: User = serde_json::from_value(me).unwrap();
    assert_eq!(me.style.name_font, Some(NameFont::Bold));
    let mut card = fixture("user_profile");
    card["name_color"] = json!("lime");
    let card: PublicProfile = serde_json::from_value(card).unwrap();
    assert_eq!(card.style.name_color, Some(RoleColor::Lime));
    let id = "00000000-0000-0000-0000-000000000001";
    let peer: Peer = serde_json::from_value(
        json!({"id": id, "name": "Ada", "avatar_url": null, "name_font": "light"}),
    )
    .unwrap();
    assert_eq!(peer.style.name_font, Some(NameFont::Light));
    let friend: FriendPerson = serde_json::from_value(
        json!({"id": id, "name": "Ada", "username": "ada", "name_color": "red"}),
    )
    .unwrap();
    assert_eq!(friend.style.name_color, Some(RoleColor::Red));
    let in_group: GroupMember = serde_json::from_value(json!({
        "id": id, "name": "Ada", "avatar_url": null,
        "joined_at": "2026-01-01T00:00:00Z", "name_font": "italic"
    }))
    .unwrap();
    assert_eq!(in_group.style.name_font, Some(NameFont::Italic));
    let update: ProfileUpdate = serde_json::from_value(json!({
        "user_id": id, "name": "Ada", "username": "ada", "avatar_url": null,
        "status_text": null, "accent_color": null, "avatar_decoration": null,
        "name_color": "amber"
    }))
    .unwrap();
    assert_eq!(update.style.name_color, Some(RoleColor::Amber));

    let new = NewRole {
        name: "Mods".into(),
        color: RoleColor::Blue,
        color2: Some(RoleColor::Violet),
        icon: Some("🛡️".into()),
        permissions: None,
    };
    assert_eq!(
        serde_json::to_value(&new).unwrap(),
        json!({"name": "Mods", "color": "blue", "color2": "violet", "icon": "🛡️"})
    );
    let clear = RolePatch {
        color2: Some(String::new()),
        icon: Some(String::new()),
        ..RolePatch::default()
    };
    assert_eq!(
        serde_json::to_value(&clear).unwrap(),
        json!({"color2": "", "icon": ""})
    );
    let profile = ProfilePatch {
        name_font: Some("italic".into()),
        name_color: Some(String::new()),
        ..ProfilePatch::default()
    };
    assert_eq!(
        serde_json::to_value(&profile).unwrap(),
        json!({"name_font": "italic", "name_color": ""})
    );
}

/// GEL-92: who writes in a text channel or speaks in a voice channel, as
/// the server's rule decides it: the owner and administrators always,
/// everyone in a channel not `send_limited`, else holders of one of its
/// `send_role_ids`. The roles are named in the server's role order.
#[test]
fn who_talks_in_a_channel() {
    use serde_json::json;
    let (moderation, stammgaeste, gone) = (
        "00000000-0000-0000-0000-0000000000d1",
        "00000000-0000-0000-0000-0000000000d2",
        "00000000-0000-0000-0000-0000000000d9",
    );
    let (me, channel) = (uuid::Uuid::from_u128(0x37), uuid::Uuid::from_u128(0xc3));
    let mut json = fixture("server_wohnzimmer");
    json["role"] = json!("member");
    json["permissions"] = json!(["send_messages", "join_voice", "speak"]);
    json["roles"] = json!([
        {"id": stammgaeste, "server_id": json["id"], "name": "Stammgäste", "color": "green",
         "permissions": [], "position": 1, "created_at": "2026-01-01T00:00:00Z"},
        {"id": moderation, "server_id": json["id"], "name": "Moderation", "color": "blue",
         "permissions": [], "position": 0, "created_at": "2026-01-01T00:00:00Z"}
    ]);
    json["members"][0]["user_id"] = json!(me);
    json["members"][0]["role"] = json!("member");
    json["members"][0]["role_ids"] = json!([]);
    // An open list holds nobody back.
    let mut open = json["channels"][0].clone();
    open["id"] = json!(channel);
    open["send_limited"] = json!(false);
    open["send_role_ids"] = json!([]);
    json["channels"] = json!([open]);
    let decoded: ServerDetail = serde_json::from_value(json.clone()).unwrap();
    assert!(!decoded.channels[0].send_limited);
    assert!(decoded.channels[0].send_role_ids.is_empty());
    assert_eq!(decoded.talks_in(channel, me), Talk::Yes);

    let talk = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut json = json.clone();
        json["channels"][0]["send_limited"] = json!(true);
        json["channels"][0]["send_role_ids"] = json!([stammgaeste, moderation]);
        edit(&mut json);
        let detail: ServerDetail = serde_json::from_value(json).unwrap();
        detail.talks_in(channel, me)
    };
    let only_both = Talk::Only(vec!["Moderation".into(), "Stammgäste".into()]);
    assert_eq!(talk(&|_| {}), only_both);
    assert!(!talk(&|_| {}).talks());
    // One of the roles is enough.
    assert_eq!(
        talk(&|j| j["members"][0]["role_ids"] = json!([stammgaeste])),
        Talk::Yes
    );
    // The owner and administrators always talk.
    assert_eq!(talk(&|j| j["role"] = json!("owner")), Talk::Yes);
    assert_eq!(
        talk(&|j| j["permissions"] = json!(["administrator"])),
        Talk::Yes
    );
    // A role deleted meanwhile is not named; none left: only administrators.
    assert_eq!(
        talk(&|j| j["channels"][0]["send_role_ids"] = json!([moderation, gone])),
        Talk::Only(vec!["Moderation".into()])
    );
    assert_eq!(
        talk(&|j| j["channels"][0]["send_role_ids"] = json!([])),
        Talk::Only(Vec::new())
    );
    // Another channel, not limited, holds nobody back.
    assert_eq!(decoded.talks_in(uuid::Uuid::from_u128(0xc4), me), Talk::Yes);
    // Nobody speaks in the AFK channel, the owner included (GEL-198).
    let mut afk = decoded.clone();
    afk.server.role = gelabber_client::Role::Owner;
    afk.server.afk_channel_id = Some(channel);
    assert_eq!(afk.talks_in(channel, me), Talk::Nobody);
    assert!(!afk.server.voice_rights(&Talk::Nobody).speak);

    // In a call: speak and the channel's list together; the mic's hint
    // names the list only when the server's flag is held.
    let server = decoded.server.clone();
    let limited = server.voice_rights(&only_both);
    assert!(!limited.speak && limited.speak_limited);
    assert!(limited.camera == server.voice_rights(&Talk::Yes).camera);
    let open = server.voice_rights(&Talk::Yes);
    assert!(open.speak && !open.speak_limited);
    let mut listener = server.clone();
    listener.permissions = vec![Permission::JoinVoice];
    let both = listener.voice_rights(&only_both);
    assert!(!both.speak && !both.speak_limited);

    // Request bodies: absent stays absent, `[]` lets all who see it.
    let patch = ChannelPatch {
        lists: ChannelLists {
            send_role_ids: Some(Vec::new()),
            ..ChannelLists::default()
        },
        ..ChannelPatch::default()
    };
    assert_eq!(
        serde_json::to_value(&patch).unwrap(),
        json!({"send_role_ids": []})
    );
    assert_eq!(
        serde_json::to_value(ChannelPatch::default()).unwrap(),
        json!({})
    );
}

/// GEL-95: a category carries a channel's two role lists, and without them it
/// is open; the dialog's body sends only what it sets, with the flag of a
/// list it sets (GEL-99).
#[test]
fn a_category_carries_role_lists() {
    use serde_json::json;
    let (moderation, stammgaeste) = (uuid::Uuid::from_u128(0xd1), uuid::Uuid::from_u128(0xd2));
    let mut json = fixture("server_wohnzimmer");
    let category = &mut json["categories"][2];
    category["limited"] = json!(true);
    category["role_ids"] = json!([moderation]);
    category["send_limited"] = json!(true);
    category["send_role_ids"] = json!([stammgaeste]);
    let decoded: ServerDetail = serde_json::from_value(json.clone()).unwrap();
    let plaudern = &decoded.categories[2];
    assert!(plaudern.limited && plaudern.send_limited);
    assert_eq!(plaudern.role_ids, [moderation]);
    assert_eq!(plaudern.send_role_ids, [stammgaeste]);

    let object = json["categories"][2].as_object_mut().unwrap();
    for key in ["limited", "role_ids", "send_limited", "send_role_ids"] {
        object.remove(key);
    }
    let old: ServerDetail = serde_json::from_value(json).unwrap();
    let plaudern = &old.categories[2];
    assert!(!plaudern.limited && !plaudern.send_limited);
    assert!(plaudern.role_ids.is_empty() && plaudern.send_role_ids.is_empty());

    let rename = CategoryPatch {
        name: Some("Plaudern".into()),
        ..CategoryPatch::default()
    };
    assert_eq!(
        serde_json::to_value(&rename).unwrap(),
        json!({"name": "Plaudern"})
    );
    let open = CategoryPatch {
        role_ids: Some(Vec::new()),
        send_role_ids: Some(vec![stammgaeste]),
        ..CategoryPatch::default()
    };
    assert_eq!(
        serde_json::to_value(&open).unwrap(),
        json!({"role_ids": [], "send_role_ids": [stammgaeste]})
    );
}

/// GEL-99: a limited channel opened to single members besides its roles.
/// A request names its lists' flags as well, so a limited list with
/// neither roles nor members ("Nur Inhaber") is not read as open.
#[test]
fn single_members_of_a_channel() {
    use serde_json::json;
    let member = uuid::Uuid::from_u128(0x38);
    let mut json = fixture("server_wohnzimmer");
    let spiele = json["channels"]
        .as_array()
        .unwrap()
        .iter()
        .position(|c| c["name"] == "spiele")
        .unwrap();
    json["channels"][spiele]["member_ids"] = json!([member]);
    let detail: ServerDetail = serde_json::from_value(json).unwrap();
    assert_eq!(detail.channels[spiele].member_ids, [member]);

    let owner_only = ChannelPatch {
        lists: ChannelLists {
            limited: Some(true),
            role_ids: Some(Vec::new()),
            member_ids: Some(Vec::new()),
            ..ChannelLists::default()
        },
        ..ChannelPatch::default()
    };
    assert_eq!(
        serde_json::to_value(&owner_only).unwrap(),
        json!({"limited": true, "role_ids": [], "member_ids": []})
    );
    let talk = ChannelLists {
        send_limited: Some(false),
        send_role_ids: Some(Vec::new()),
        ..ChannelLists::default()
    };
    assert_eq!(
        serde_json::to_value(&talk).unwrap(),
        json!({"send_limited": false, "send_role_ids": []})
    );
}

/// The server-topic event "access changed": `t: "e"`, no `c`, `d.k: "a"`.
#[test]
fn access_change_events() {
    let s = "00000000-0000-0000-0000-000000000001";
    let event = |json: serde_json::Value| -> EventFrame { serde_json::from_value(json).unwrap() };
    assert!(
        event(serde_json::json!({"t": "e", "s": s, "n": 4, "d": {"k": "a"}})).is_access_change()
    );
    assert!(
        !event(serde_json::json!({"t": "e", "s": s, "c": s, "n": 4, "d": {"k": "a"}}))
            .is_access_change()
    );
    assert!(
        !event(serde_json::json!({"t": "d", "s": s, "n": 4, "d": {"k": "a"}})).is_access_change()
    );
    assert!(
        !event(serde_json::json!({"t": "e", "s": s, "n": 4, "d": {"k": "b"}})).is_access_change()
    );
    assert!(!event(serde_json::json!({"t": "e", "s": s, "n": 4})).is_access_change());
}

/// `/public-pages.json` (issue #522), read like the web's
/// `parsePublicPages`: anything but version 1 publishes nothing.
#[test]
fn public_pages_parse_like_the_web() {
    use serde_json::json;
    let all = PublicPages::parse(&json!({
        "version": 1,
        "landing": true,
        "legal": {
            "terms": {"de": "/de/nutzungsbedingungen", "en": "/en/terms"},
            "imprint": {"de": "/de/impressum", "en": "/en/imprint"},
            "privacy": {"de": "/de/datenschutz", "en": "/en/privacy"}
        },
        "help": {"de": "/de/hilfe", "en": "/en/help"}
    }));
    assert!(all.landing);
    let help = all.help.as_ref().expect("the help pages");
    assert_eq!(help.path(gelabber_i18n::Locale::De), Some("/de/hilfe"));
    assert_eq!(help.path(gelabber_i18n::Locale::En), Some("/en/help"));
    let kinds: Vec<_> = all.legal.iter().map(|(k, _)| *k).collect();
    assert_eq!(
        kinds,
        [
            LegalPageKind::Imprint,
            LegalPageKind::Privacy,
            LegalPageKind::Terms
        ]
    );
    let imprint = &all.legal[0].1;
    assert_eq!(
        imprint.path(gelabber_i18n::Locale::De),
        Some("/de/impressum")
    );
    assert_eq!(imprint.path(gelabber_i18n::Locale::En), Some("/en/imprint"));

    // A partial `legal`, one language only, a foreign and a broken entry.
    let partial = PublicPages::parse(&json!({
        "version": 1,
        "legal": {
            "privacy": {"de": "/de/datenschutz"},
            "terms": {"de": "//evil.example/x", "en": "https://evil.example/"},
            "imprint": "/de/impressum"
        }
    }));
    assert!(!partial.landing);
    assert_eq!(partial.help, None);
    assert_eq!(partial.legal.len(), 1);
    let (kind, privacy) = &partial.legal[0];
    assert_eq!(*kind, LegalPageKind::Privacy);
    // The other language's page where this one has none.
    assert_eq!(
        privacy.path(gelabber_i18n::Locale::En),
        Some("/de/datenschutz")
    );

    for nothing in [
        json!({"version": 2, "landing": true, "legal": {"terms": {"en": "/en/terms"}}}),
        json!({"landing": true}),
        json!([1]),
        json!(null),
        json!({"version": "1", "legal": {"terms": {"en": "/en/terms"}}}),
    ] {
        assert_eq!(
            PublicPages::parse(&nothing),
            PublicPages::default(),
            "{nothing}"
        );
    }
}

/// `status_url` of `/public-pages.json` (GEL-308): the address the
/// "Server antwortet nicht" card links to, only an http or https one.
#[test]
fn public_pages_name_a_status_page_only_on_the_web() {
    use serde_json::json;
    let status = |value: Value| PublicPages::parse(&json!({"version": 1, "status_url": value}));
    assert_eq!(
        status(json!("https://status.example.org/gelabber")).status_url,
        Some("https://status.example.org/gelabber".into())
    );
    assert_eq!(
        status(json!("http://status.example.org/")).status_url,
        Some("http://status.example.org/".into())
    );
    for refused in [
        json!("javascript:alert(1)"),
        json!("mailto:ops@example.org"),
        json!("/status"),
        json!("status.example.org"),
        json!(""),
        json!(42),
        json!(null),
    ] {
        assert_eq!(status(refused.clone()).status_url, None, "{refused}");
    }
    // Without it, or in a file of another version, there is none.
    assert_eq!(PublicPages::parse(&json!({"version": 1})).status_url, None);
    let other =
        PublicPages::parse(&json!({"version": 2, "status_url": "https://status.example.org/"}));
    assert_eq!(other.status_url, None);
}

/// The operator's notice (GEL-308) as `GET /api/notice` sends it, and the
/// gateway frame `nt` that says it changed.
#[test]
fn the_operator_notice_and_its_frame() {
    use serde_json::json;
    let scheduled = json!({"notice": {
        "id": "00000000-0000-0000-0000-000000000001",
        "kind": "maintenance",
        "text_de": "Wir spielen ein Update ein.\nDanach ist alles wieder da.",
        "text_en": "We are installing an update.\nEverything is back afterwards.",
        "starts_at": "2026-12-12T21:00:00Z",
        "ends_at": "2026-12-12T23:00:00Z",
        "published_at": "2026-12-12T10:00:00.123456Z",
    }});
    let answer: NoticeAnswer = serde_json::from_value(scheduled.clone()).unwrap();
    let notice = answer.notice.clone().unwrap();
    assert_eq!(notice.kind, NoticeKind::Maintenance);
    assert_eq!(
        notice.text(gelabber_i18n::Locale::De),
        "Wir spielen ein Update ein.\nDanach ist alles wieder da."
    );
    assert_eq!(
        notice.text(gelabber_i18n::Locale::En),
        "We are installing an update.\nEverything is back afterwards."
    );
    let end = notice.ends_at.unwrap();
    assert!(!notice.ended(end - chrono::Duration::seconds(1)));
    assert!(notice.ended(end));
    assert_eq!(serde_json::to_value(&answer).unwrap(), scheduled);

    let outage: NoticeAnswer = serde_json::from_value(json!({"notice": {
        "id": "00000000-0000-0000-0000-000000000002",
        "kind": "outage",
        "text_de": "Sprachkanäle sind gestört.",
        "text_en": "Voice channels are down.",
        "starts_at": null,
        "ends_at": null,
        "published_at": "2026-12-12T10:00:00Z",
    }}))
    .unwrap();
    let outage = outage.notice.unwrap();
    assert_eq!(outage.kind, NoticeKind::Outage);
    assert!(!outage.ended("2100-01-01T00:00:00Z".parse().unwrap()));

    let none: NoticeAnswer = serde_json::from_value(json!({"notice": null})).unwrap();
    assert_eq!(none.notice, None);

    let frame: ServerFrame = serde_json::from_str(r#"{"op":"nt"}"#).unwrap();
    assert_eq!(frame, ServerFrame::OperatorNotice);
    assert_eq!(serde_json::to_value(&frame).unwrap(), json!({"op": "nt"}));
}

/// The official messages from the operators (GEL-191) as
/// `GET /api/me/operator-messages` sends them, and the gateway frame `om`
/// with a new one or without (read on another device).
#[test]
fn official_messages_and_their_frame() {
    use serde_json::json;
    let answer = json!({
        "instance": "gelabber.example.org",
        "contact": "mailto:betrieb@example.org",
        "unread": 1,
        "messages": [
            {"id": "00000000-0000-0000-0000-000000000001",
             "content": "Willkommen!", "created_at": "2026-12-10T09:00:00Z", "read": true},
            {"id": "00000000-0000-0000-0000-000000000002",
             "content": "Dein Server wurde **ausgeblendet**.",
             "created_at": "2026-12-16T10:00:00.123456Z", "read": false},
        ],
    });
    let mut messages: OperatorMessages = serde_json::from_value(answer.clone()).unwrap();
    assert_eq!(serde_json::to_value(&messages).unwrap(), answer);
    assert_eq!(messages.instance, "gelabber.example.org");
    assert_eq!(messages.unread, 1);
    let ids: Vec<_> = messages.messages.iter().map(|m| m.id).collect();
    assert_eq!(ids, [uuid::Uuid::from_u128(1), uuid::Uuid::from_u128(2)]);
    assert_eq!(
        messages.contact(),
        Some(OperatorContact::Mail("mailto:betrieb@example.org".into()))
    );
    messages.mark_read();
    assert_eq!(messages.unread, 0);
    assert!(messages.messages.iter().all(|m| m.read));

    // The contact is a mail address, an https page or nothing.
    let contact = |value: serde_json::Value| {
        let mut answer = answer.clone();
        answer["contact"] = value;
        serde_json::from_value::<OperatorMessages>(answer)
            .unwrap()
            .contact()
    };
    assert_eq!(
        contact(json!("https://example.org/kontakt")),
        Some(OperatorContact::Page("https://example.org/kontakt".into()))
    );
    for none in [
        json!(null),
        json!(""),
        json!("http://example.org/kontakt"),
        json!("javascript:alert(1)"),
        json!("betrieb@example.org"),
        json!("mailto:"),
    ] {
        assert_eq!(contact(none.clone()), None, "{none}");
    }

    let new = json!({"op": "om", "m": {
        "id": "00000000-0000-0000-0000-000000000003",
        "content": "Wartung heute Abend.",
        "created_at": "2026-12-16T11:00:00Z",
    }});
    let frame: ServerFrame = serde_json::from_value(new.clone()).unwrap();
    let ServerFrame::OperatorMessages { m: Some(arrived) } = &frame else {
        panic!("{frame:?}");
    };
    assert_eq!(arrived.id, uuid::Uuid::from_u128(3));
    assert_eq!(arrived.content, "Wartung heute Abend.");
    assert_eq!(serde_json::to_value(&frame).unwrap(), new);

    let read: ServerFrame = serde_json::from_str(r#"{"op":"om"}"#).unwrap();
    assert_eq!(read, ServerFrame::OperatorMessages { m: None });
    assert_eq!(serde_json::to_value(&read).unwrap(), json!({"op": "om"}));
}

/// `fr` and `mr` with the notice of GEL-242 (backend `RequestNotice`):
/// who asked or accepted, and for `mr` the DM. Without `n` they only
/// reload, as from servers before it; an `n` this client cannot read
/// (an unknown `k`) reads as none, and the frame still reloads.
#[test]
fn request_frames_carry_who_asked_or_accepted() {
    use serde_json::json;
    let jonas = json!({"id": "00000000-0000-0000-0000-00000000007c", "name": "Jonas",
                       "username": "jonas", "avatar_url": "/api/files/jonas.webp"});
    let incoming = json!({"op": "fr", "n": {"k": "incoming", "u": jonas}});
    let frame: ServerFrame = serde_json::from_value(incoming.clone()).unwrap();
    let ServerFrame::Friends { n: Some(notice) } = &frame else {
        panic!("{frame:?}");
    };
    assert_eq!(notice.k, RequestEvent::Incoming);
    assert_eq!(notice.u.id, uuid::Uuid::from_u128(0x7c));
    assert_eq!(notice.u.name, "Jonas");
    assert_eq!(
        notice.u.avatar_url.as_deref(),
        Some("/api/files/jonas.webp")
    );
    assert_eq!(notice.c, None);
    assert_eq!(serde_json::to_value(&frame).unwrap(), incoming);

    let accepted = json!({"op": "mr", "n": {"k": "accepted", "u": jonas,
                          "c": "00000000-0000-0000-0000-0000000000d1"}});
    let frame: ServerFrame = serde_json::from_value(accepted.clone()).unwrap();
    let ServerFrame::MessageRequests { n: Some(notice) } = &frame else {
        panic!("{frame:?}");
    };
    assert_eq!(notice.k, RequestEvent::Accepted);
    assert_eq!(notice.c, Some(uuid::Uuid::from_u128(0xd1)));
    assert_eq!(serde_json::to_value(&frame).unwrap(), accepted);

    for (op, bare) in [
        ("fr", ServerFrame::Friends { n: None }),
        ("mr", ServerFrame::MessageRequests { n: None }),
    ] {
        let plain: ServerFrame = serde_json::from_value(json!({"op": op})).unwrap();
        assert_eq!(plain, bare);
        assert_eq!(serde_json::to_value(&plain).unwrap(), json!({"op": op}));
        let unknown: ServerFrame =
            serde_json::from_value(json!({"op": op, "n": {"k": "withdrawn", "u": jonas}})).unwrap();
        assert_eq!(unknown, bare, "{op} with an unknown k");
    }
}

/// The sign-in-through-a-provider shapes (#518), as
/// backend/api/src/auth/oidc/routes.rs writes them and
/// backend/api/tests/oidc.rs checks them.
#[test]
fn sign_in_through_a_provider() {
    use serde_json::json;
    let providers: AuthProviders = serde_json::from_value(
        json!({"providers": [{"id": "google", "name": "Google"}], "passkeys": false}),
    )
    .unwrap();
    assert_eq!(providers.providers[0].name, "Google");
    assert!(!providers.passkeys);
    let passkeys: AuthProviders =
        serde_json::from_value(json!({"providers": [], "passkeys": true})).unwrap();
    assert!(passkeys.providers.is_empty() && passkeys.passkeys);

    let methods = json!({
        "password": false,
        "providers": [
            {"id": "google", "name": "Google", "configured": true,
             "connected": {"email": "lena@example.test", "since": "2026-11-10T10:00:00Z"}},
            {"id": "old", "name": "old", "configured": false, "connected": null},
        ],
        "two_factor": {"available": false, "since": null, "recovery_codes_left": 0},
        "passkeys": {"available": false, "registered": []},
    });
    let read: SignInMethods = serde_json::from_value(methods.clone()).unwrap();
    assert!(!read.password);
    let google = read.providers[0].connected.as_ref().unwrap();
    assert_eq!(google.email, "lena@example.test");
    assert!(!read.providers[1].configured && read.providers[1].connected.is_none());
    assert!(!read.two_factor_on());
    assert_eq!(read.passkeys, Passkeys::default());
    assert_eq!(serde_json::to_value(&read).unwrap(), methods);
    let mut with_code = methods.clone();
    with_code["two_factor"] = json!({
        "available": true, "since": "2026-12-17T10:00:00Z", "recovery_codes_left": 9,
    });
    let read: SignInMethods = serde_json::from_value(with_code.clone()).unwrap();
    assert!(read.two_factor_on());
    assert_eq!(serde_json::to_value(&read).unwrap(), with_code);
    let mut with_passkeys = with_code.clone();
    with_passkeys["passkeys"] = json!({
        "available": true,
        "registered": [
            {"id": "6a0c4c1e-1111-4a4a-8a8a-000000000001", "name": "MacBook",
             "created_at": "2026-12-01T09:00:00Z", "last_used_at": "2026-12-17T08:30:00Z"},
            {"id": "6a0c4c1e-1111-4a4a-8a8a-000000000002", "name": "YubiKey",
             "created_at": "2026-12-02T09:00:00Z", "last_used_at": null},
        ],
    });
    let read: SignInMethods = serde_json::from_value(with_passkeys.clone()).unwrap();
    assert!(read.passkeys.available);
    let names: Vec<&str> = read
        .passkeys
        .registered
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["MacBook", "YubiKey"]);
    assert!(read.passkeys.registered[0].last_used_at.is_some());
    assert_eq!(read.passkeys.registered[1].last_used_at, None);
    assert_eq!(serde_json::to_value(&read).unwrap(), with_passkeys);

    let pending = json!({
        "provider": {"id": "google", "name": "Google"},
        "email": "neu@example.test",
        "name": null,
    });
    let read: OidcPending = serde_json::from_value(pending.clone()).unwrap();
    assert_eq!(read.name, None);
    assert_eq!(serde_json::to_value(&read).unwrap(), pending);

    // The exchange, by `result`.
    let mut signed_in = fixture("session");
    signed_in["result"] = "signed_in".into();
    let read: OidcExchange = serde_json::from_value(signed_in.clone()).unwrap();
    assert!(matches!(&read, OidcExchange::SignedIn(s) if s.user.is_some()));
    assert_eq!(serde_json::to_value(&read).unwrap(), signed_in);
    let mut needs_name = pending.clone();
    needs_name["result"] = "needs_name".into();
    needs_name["name"] = "Lena".into();
    let read: OidcExchange = serde_json::from_value(needs_name.clone()).unwrap();
    assert!(matches!(&read, OidcExchange::NeedsName(p) if p.name.as_deref() == Some("Lena")));
    assert_eq!(serde_json::to_value(&read).unwrap(), needs_name);
    let code = json!({"result": "mfa_required", "ticket": "t"});
    let read: OidcExchange = serde_json::from_value(code.clone()).unwrap();
    assert!(matches!(&read, OidcExchange::MfaRequired { ticket } if ticket == "t"));
    assert_eq!(serde_json::to_value(&read).unwrap(), code);
    let mut linked = methods;
    linked["result"] = "linked".into();
    let read: OidcExchange = serde_json::from_value(linked.clone()).unwrap();
    assert!(matches!(&read, OidcExchange::Linked(m) if !m.password));
    assert_eq!(serde_json::to_value(&read).unwrap(), linked);

    // The start body: only what is set, with the app's loopback fields.
    let mut start = OidcStart::new(OidcPurpose::Link);
    start.current_password = Some("geheim".into());
    assert_eq!(
        serde_json::to_value(&start).unwrap(),
        json!({"purpose": "link", "current_password": "geheim"})
    );
    assert!(!format!("{start:?}").contains("geheim"));
    assert_eq!(
        serde_json::to_value(OidcStart::new(OidcPurpose::SignIn)).unwrap(),
        json!({"purpose": "sign_in"})
    );
}

/// The operator package's shapes (#517), as backend/api/src/auth/mod.rs
/// and servers/mod.rs write them.
#[test]
fn operator_flags_registration_and_admission_codes() {
    use serde_json::json;
    // Lena is the parity stack's operator (API_OPERATOR_EMAILS).
    let lena: SessionResponse = round_trip("session");
    assert!(lena.operator);
    let mut session = fixture("session");
    session["operator"] = false.into();
    let read: SessionResponse = serde_json::from_value(session.clone()).unwrap();
    assert!(!read.operator);
    assert_eq!(serde_json::to_value(&read).unwrap(), session);
    session["operator"] = true.into();
    let registered: RegisterResponse = serde_json::from_value(session).unwrap();
    assert!(registered.operator && !registered.verification_sent);

    let servers: Vec<Server> = round_trip("servers");
    assert!(servers.iter().all(|s| !s.blocked));
    let mut blocked = fixture("join");
    blocked["blocked"] = true.into();
    let read: Server = serde_json::from_value(blocked.clone()).unwrap();
    assert!(read.blocked);
    // Without a `block` there is no measure to name.
    assert_eq!(read.block, None);
    assert_eq!(serde_json::to_value(&read).unwrap(), blocked);
    // The block names its reason, end and contact (GEL-176).
    blocked["block"] = json!({"reason": "Spam im Verzeichnis",
        "until": "2027-01-31T23:00:00Z", "contact": "mailto:abuse@example.org"});
    let read: Server = serde_json::from_value(blocked.clone()).unwrap();
    let block = read.block.clone().unwrap();
    assert_eq!(block.reason.as_deref(), Some("Spam im Verzeichnis"));
    assert_eq!(block.until, Some("2027-01-31T23:00:00Z".parse().unwrap()));
    assert_eq!(block.contact.as_deref(), Some("mailto:abuse@example.org"));
    assert_eq!(serde_json::to_value(&read).unwrap(), blocked);
    blocked["block"] = json!({"reason": null, "until": null, "contact": null});
    let read: Server = serde_json::from_value(blocked.clone()).unwrap();
    assert_eq!(read.block, Some(Measure::default()));
    assert_eq!(serde_json::to_value(&read).unwrap(), blocked);
    let mut unblocked = fixture("join");
    unblocked["block"] = Value::Null;
    let read: Server = serde_json::from_value(unblocked).unwrap();
    assert_eq!(read.block, None);

    for (mode, expected, min_age) in [
        ("open", RegistrationMode::Open, None),
        ("invitation", RegistrationMode::Invitation, Some(16)),
    ] {
        let read: RegistrationStatus =
            serde_json::from_value(json!({"mode": mode, "min_age": min_age})).unwrap();
        assert_eq!(read.mode, expected);
        assert_eq!(read.min_age, min_age);
    }

    // Only the codes that are there go out, and the log shows none.
    let mut body = RegisterBody::new("neu@example.test", "geheim123", "Neu", "neu");
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        json!({"email": "neu@example.test", "password": "geheim123", "name": "Neu", "username": "neu", "locale": "de",
               "accept_terms": false, "age_confirmed": false})
    );
    body.invitation = Some("k7m2p9qrs4tx".into());
    body.server_invite = Some("abcdefghjkmn".into());
    let sent = serde_json::to_value(&body).unwrap();
    assert_eq!(sent["invitation"], "k7m2p9qrs4tx");
    assert_eq!(sent["server_invite"], "abcdefghjkmn");
    let logged = format!("{body:?}");
    for secret in ["geheim123", "k7m2p9qrs4tx", "abcdefghjkmn"] {
        assert!(!logged.contains(secret), "{logged}");
    }
}

/// The directory's shapes (#520), as backend/api/src/directory and
/// backend/api/tests/directory.rs write them.
#[test]
fn directory_listings_settings_requests_and_reports() {
    use serde_json::json;
    let round = |value: &Value| assert_eq!(serde_json::to_value(value).unwrap(), *value);

    let status = json!({"enabled": true, "languages": [
        {"code": "de", "name": "Deutsch", "listings": 3},
        {"code": "uk", "name": "Українська", "listings": 0},
    ], "topics": [{"key": "music", "listings": 2}]});
    let read: DirectoryStatus = serde_json::from_value(status.clone()).unwrap();
    assert!(read.enabled);
    assert_eq!(read.languages[1].name, "Українська");
    assert_eq!(serde_json::to_value(&read).unwrap(), status);
    // Topics (GEL-168).
    assert_eq!(
        (read.topics[0].key.as_str(), read.topics[0].listings),
        ("music", 2)
    );
    let off: DirectoryStatus =
        serde_json::from_value(json!({"enabled": false, "languages": [], "topics": []})).unwrap();
    assert!(!off.enabled && off.languages.is_empty());

    let filmclub = json!({
        "server_id": "00000000-0000-0000-0000-000000000001",
        "name": "Filmclub",
        "icon_url": null,
        "description": "Jeden Freitag ein Film.",
        "language": "de",
        "topic": "music",
        "message_required": false,
        "member_count": 2,
        "join_mode": "open",
        "member": false,
        "request": null,
        "retry_at": null,
    });
    let declined = json!({
        "server_id": "00000000-0000-0000-0000-000000000002",
        "name": "Modellbau-Keller",
        "icon_url": "/api/server-icons/00000000-0000-0000-0000-000000000002/a.png",
        "description": "Kleine Dinge, große Geduld.",
        "language": "de",
        "topic": "tech",
        "message_required": false,
        "member_count": 48,
        "join_mode": "request",
        "member": false,
        "request": "declined",
        "retry_at": "2026-11-18T10:00:00Z",
    });
    let page = json!({"listings": [filmclub, declined], "next_offset": 30});
    let read: ListingPage = serde_json::from_value(page.clone()).unwrap();
    assert_eq!(read.next_offset, Some(30));
    assert_eq!(read.listings[0].join_mode, JoinMode::Open);
    assert_eq!(read.listings[0].request, None);
    assert_eq!(read.listings[1].join_mode, JoinMode::Request);
    assert_eq!(read.listings[1].request, Some(RequestState::Declined));
    assert!(read.listings[1].retry_at.is_some());
    assert_eq!(serde_json::to_value(&read).unwrap(), page);
    assert_eq!(read.listings[0].topic, "music");
    // A row this client cannot read costs only that row; the last page
    // has no next offset.
    let mut odd = filmclub.clone();
    odd["join_mode"] = "invite_only".into();
    let read: ListingPage =
        serde_json::from_value(json!({"listings": [odd, filmclub], "next_offset": null})).unwrap();
    assert_eq!(read.listings.len(), 1);
    assert_eq!(read.next_offset, None);
    for (value, expected) in [
        ("pending", RequestState::Pending),
        ("declined", RequestState::Declined),
    ] {
        let mut row = declined.clone();
        row["request"] = value.into();
        let listing: Listing = serde_json::from_value(row).unwrap();
        assert_eq!(listing.request, Some(expected));
    }

    // The form: the defaults of a server without a row, and a saved one.
    let fresh = json!({"listed": false, "description": "", "language": null,
        "join_mode": "request", "delisted": false, "listed_at": null,
        "message_required": false});
    let read: ListingSettings = serde_json::from_value(fresh.clone()).unwrap();
    assert_eq!((read.language, read.join_mode), (None, JoinMode::Request));
    assert_eq!(read.topic, None);
    round(&fresh);
    let saved = json!({"listed": true, "description": "Gemütliche Abende mit Freunden.",
        "language": "de", "topic": "art", "join_mode": "open", "delisted": true,
        "listed_at": "2026-11-10T10:00:00Z", "message_required": false});
    let read: ListingSettings = serde_json::from_value(saved.clone()).unwrap();
    assert!(read.listed && read.delisted);
    // Without a `delisting` there is none to name.
    assert_eq!(read.delisting, None);
    assert_eq!(serde_json::to_value(&read).unwrap(), saved);
    // The topic (GEL-168), and what a request has to say (GEL-150).
    assert_eq!(read.topic.as_deref(), Some("art"));
    assert_eq!((read.request_prompt, read.message_required), (None, false));
    let mut asking = saved.clone();
    asking["request_prompt"] = json!("Was baust du?");
    asking["message_required"] = json!(true);
    let read: ListingSettings = serde_json::from_value(asking).unwrap();
    assert_eq!(read.request_prompt.as_deref(), Some("Was baust du?"));
    assert!(read.message_required);
    let mut tagged = saved.clone();
    tagged["tag"] = Value::Null;
    tagged["tag_emoji"] = Value::Null;
    let read: ListingSettings = serde_json::from_value(tagged.clone()).unwrap();
    assert_eq!((read.tag, read.tag_emoji), (None, None));
    tagged["tag"] = json!("FILM");
    tagged["tag_emoji"] = json!("🎬");
    let read: ListingSettings = serde_json::from_value(tagged).unwrap();
    assert_eq!(read.tag.as_deref(), Some("FILM"));
    assert_eq!(read.tag_emoji.as_deref(), Some("🎬"));
    // The owner reads why and until when (GEL-176); a member reads `null`.
    let mut owned = saved.clone();
    owned["delisting"] = json!({"reason": "Werbung", "until": null,
        "contact": "https://example.org/kontakt"});
    let read: ListingSettings = serde_json::from_value(owned.clone()).unwrap();
    let delisting = read.delisting.clone().unwrap();
    assert_eq!(
        (delisting.reason.as_deref(), delisting.until),
        (Some("Werbung"), None)
    );
    assert_eq!(serde_json::to_value(&read).unwrap(), owned);
    owned["delisting"] = Value::Null;
    let read: ListingSettings = serde_json::from_value(owned).unwrap();
    assert!(read.delisted && read.delisting.is_none());
    let body = ListingSettingsBody {
        listed: true,
        description: "Gemütliche Abende mit Freunden.".into(),
        language: "de".into(),
        topic: "tech".into(),
        join_mode: JoinMode::Request,
        tag: None,
        tag_emoji: None,
        request_prompt: None,
        message_required: None,
    };
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        json!({"listed": true, "description": "Gemütliche Abende mit Freunden.",
            "language": "de", "topic": "tech", "join_mode": "request"})
    );

    let answer: RequestAnswer = serde_json::from_value(json!({"request": "pending"})).unwrap();
    assert_eq!(answer.request, RequestState::Pending);

    let queue = json!([{"user_id": "00000000-0000-0000-0000-000000000003", "name": "Kai",
        "avatar_url": null, "message": "Ich baue Schiffe.",
        "created_at": "2026-11-10T10:00:00Z"}]);
    let read: Vec<JoinRequest> = serde_json::from_value(queue.clone()).unwrap();
    assert_eq!(read[0].name, "Kai");
    assert_eq!(serde_json::to_value(&read).unwrap(), queue);
    // Through an invite link (GEL-153), also one whose maker is gone.
    for by in [
        json!({"id": "00000000-0000-0000-0000-000000000004", "name": "Mia"}),
        json!(null),
    ] {
        let mut queue = queue.clone();
        queue[0]["invite"] = json!({"code": "abc", "by": by});
        let read: Vec<JoinRequest> = serde_json::from_value(queue.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), queue);
    }

    // Reports: `details` only when given.
    assert_eq!(
        serde_json::to_value(ReportBody {
            reason: ReportReason::Spam,
            details: None,
            server_id: None,
        })
        .unwrap(),
        json!({"reason": "spam"})
    );
    assert_eq!(
        serde_json::to_value(ReportBody {
            reason: ReportReason::Other,
            details: Some("Werbung für Fremdes".into()),
            server_id: Some(uuid::Uuid::from_u128(1)),
        })
        .unwrap(),
        json!({"reason": "other", "details": "Werbung für Fremdes",
            "server_id": "00000000-0000-0000-0000-000000000001"})
    );
    for (reason, text) in [
        (ReportReason::Harassment, "harassment"),
        (ReportReason::Sexual, "sexual"),
        (ReportReason::Illegal, "illegal"),
    ] {
        assert_eq!(serde_json::to_value(reason).unwrap(), text);
    }
    let filed: ReportFiled = serde_json::from_value(json!({
        "id": "00000000-0000-0000-0000-000000000004", "created_at": "2026-11-10T10:00:00Z"}))
    .unwrap();
    assert_eq!(filed.id.as_u128(), 4);
}

/// The account's devices, export and deletion (v0.10, #519).
#[test]
fn devices_export_and_deletion() {
    use serde_json::json;
    let devices = json!({"sessions": [
        {"id": "00000000-0000-0000-0000-000000000001", "client": "desktop", "os": "linux",
         "version": "0.22",
         "created_at": "2026-11-01T18:00:00Z", "last_used_at": "2026-11-10T19:02:00Z",
         "current": true, "new": true},
        {"id": "00000000-0000-0000-0000-000000000002", "client": "firefox", "os": "windows",
         "created_at": "2026-11-01T18:00:00Z", "last_used_at": "2026-11-09T19:02:00Z",
         "current": false, "new": false}]});
    let row: DeviceSession = serde_json::from_value(devices["sessions"][0].clone()).unwrap();
    assert_eq!(
        (row.client, row.os, row.current),
        (DeviceClient::Desktop, DeviceOs::Linux, true)
    );
    assert_eq!(serde_json::to_value(&row).unwrap(), devices["sessions"][0]);
    let unnamed: DeviceSession = serde_json::from_value(devices["sessions"][1].clone()).unwrap();
    assert_eq!(unnamed.version, None);
    assert!(row.new && !unnamed.new);
    // A device a newer server knows reads as unknown, not as an error.
    let newer: DeviceSession = serde_json::from_value(json!({
        "id": "00000000-0000-0000-0000-000000000003", "client": "opera", "os": "haiku",
        "created_at": "2026-11-01T18:00:00Z", "last_used_at": "2026-11-01T18:00:00Z",
        "current": false, "new": false}))
    .unwrap();
    assert_eq!(
        (newer.client, newer.os),
        (DeviceClient::Unknown, DeviceOs::Other)
    );

    let ready = json!({"export": {"state": "ready", "requested_at": "2026-11-10T22:00:00Z",
        "finished_at": "2026-11-11T00:10:00Z", "expires_at": "2026-11-18T00:10:00Z",
        "size_bytes": 123456,
        "options": {"account": true, "messages": true, "files": false, "servers": true},
        "failure": null, "can_request_at": "2026-11-11T22:00:00Z"},
        "mail": true, "max_bytes": 10_737_418_240_u64});
    let status: ExportStatus = serde_json::from_value(ready.clone()).unwrap();
    assert_eq!(serde_json::to_value(&status).unwrap(), ready);
    assert!(!status.building());
    let view = status.export.unwrap();
    assert_eq!(view.size_bytes, Some(123_456));
    assert_eq!(view.file_name(), "gelabber-export-2026-11-11.zip");
    let pending: ExportStatus = serde_json::from_value(json!({"export": {"state": "pending",
        "requested_at": "2026-11-10T22:00:00Z", "finished_at": null, "expires_at": null,
        "size_bytes": null,
        "options": {"account": true, "messages": true, "files": true, "servers": true},
        "failure": null, "can_request_at": null}, "mail": false, "max_bytes": 1}))
    .unwrap();
    assert!(pending.building());
    assert_eq!(pending.export.unwrap().options, ExportOptions::default());
    for (code, failure) in [
        ("too_large", ExportFailure::TooLarge),
        ("internal", ExportFailure::Internal),
        ("of_a_later_server", ExportFailure::Internal),
    ] {
        let read: ExportFailure = serde_json::from_value(json!(code)).unwrap();
        assert_eq!(read, failure, "{code}");
    }
    let none: ExportStatus =
        serde_json::from_value(json!({"export": null, "mail": false, "max_bytes": 1})).unwrap();
    assert!(none.export.is_none() && !none.building());

    let password = DeleteConfirmation::Password("geheim 1".into());
    assert_eq!(
        serde_json::to_value(&password).unwrap(),
        json!({"password": "geheim 1"})
    );
    assert!(!format!("{password:?}").contains("geheim"));
    assert_eq!(
        serde_json::to_value(DeleteConfirmation::Email("lena@example.test".into())).unwrap(),
        json!({"email": "lena@example.test"})
    );
    let owned: OwnedServer = serde_json::from_value(json!({
        "id": "00000000-0000-0000-0000-000000000007", "name": "Wohnzimmer", "member_count": 5}))
    .unwrap();
    assert_eq!(owned.member_count, Some(5));

    // A ban outlives the account that issued it.
    let bans: Vec<Ban> = serde_json::from_value(json!([{
        "user_id": "00000000-0000-0000-0000-000000000003", "name": "Kai", "avatar_url": null,
        "banned_by": null, "banned_at": "2026-11-10T10:00:00Z"}]))
    .unwrap();
    assert_eq!(bans[0].banned_by, None);
}

/// How members joined (GEL-166), as `GET /servers/{id}/members/joins`
/// answers: the invite's fields only on an invite, its inviter gone once
/// the account was deleted, and a way this client does not know left
/// out, so that member reads "Unbekannt".
#[test]
fn member_joins_say_how_each_member_came() {
    use serde_json::json;
    let user = |n: u8| format!("00000000-0000-0000-0000-0000000000{n:02}");
    let Lenient(joins): Lenient<MemberJoin> = serde_json::from_value(json!([
        {"user_id": user(1), "via": "invite", "invite_code": "abc123",
         "invited_by": {"id": user(9), "name": "Lena"}},
        {"user_id": user(2), "via": "invite", "invite_code": "abc123", "invited_by": null},
        {"user_id": user(3), "via": "directory", "invite_code": null, "invited_by": null},
        {"user_id": user(4), "via": "request", "invite_code": null, "invited_by": null},
        {"user_id": user(5), "via": "created", "invite_code": null, "invited_by": null},
        {"user_id": user(6), "via": "carrier_pigeon", "invite_code": null, "invited_by": null}
    ]))
    .unwrap();
    let vias: Vec<(String, JoinedVia)> = joins
        .into_iter()
        .map(|j| (j.user_id.to_string(), j.via))
        .collect();
    assert_eq!(
        vias,
        [
            (
                user(1),
                JoinedVia::Invite {
                    invite_code: "abc123".into(),
                    invited_by: Some(Inviter {
                        id: user(9).parse().unwrap(),
                        name: "Lena".into()
                    })
                }
            ),
            (
                user(2),
                JoinedVia::Invite {
                    invite_code: "abc123".into(),
                    invited_by: None
                }
            ),
            (user(3), JoinedVia::Directory),
            (user(4), JoinedVia::Request),
            (user(5), JoinedVia::Created),
        ]
    );
}

/// Feedback (#542): the person's entries as `feedback/mod.rs` serialises
/// them, the status, and the bodies the app sends.
#[test]
fn feedback_entries_status_and_bodies() {
    use serde_json::json;

    let status: FeedbackStatus =
        serde_json::from_value(json!({"enabled": true, "unread": 1})).unwrap();
    assert_eq!(
        status,
        FeedbackStatus {
            enabled: true,
            unread: 1
        }
    );
    assert_eq!(FeedbackStatus::OFF, FeedbackStatus::default());

    let entry = json!({
        "id": "00000000-0000-0000-0000-000000000001", "kind": "problem", "status": "open",
        "text": "Beim Bildschirm teilen bleibt das Vorschaubild schwarz.",
        "created_at": "2026-11-12T09:00:00Z", "last_activity_at": "2026-11-12T10:00:00Z",
        "image": {"url": "/api/feedback/00000000-0000-0000-0000-000000000001/image",
            "content_type": "image/png", "size": 482113},
        "context": {"client": "web", "os": "linux", "app_version": "0.10.0", "locale": "de",
            "page": "/s/x/c/y"},
        "unread": true,
        "messages": [
            {"id": "00000000-0000-0000-0000-000000000002", "from": "operators",
                "text": "Danke, Tom! Welchen Browser nutzt du?",
                "created_at": "2026-11-12T10:00:00Z", "new": true},
            {"id": "00000000-0000-0000-0000-000000000003", "from": "you", "text": "Firefox.",
                "created_at": "2026-11-12T10:05:00Z", "new": false}
        ]
    });
    let page = json!({"entries": [entry, {"id": "broken"}], "total": 1});
    let read: FeedbackPage = serde_json::from_value(page).unwrap();
    assert_eq!(read.entries.len(), 1, "the unreadable entry is left out");
    assert_eq!(read.total, 1);
    let first = &read.entries[0];
    assert_eq!(serde_json::to_value(first).unwrap(), entry);
    assert_eq!(first.kind, FeedbackKind::Problem);
    assert_eq!(first.status, FeedbackState::Open);
    assert_eq!(first.context.os, Some(DeviceOs::Linux));
    assert_eq!(first.image.as_ref().unwrap().size, 482_113);
    assert_eq!(first.messages[0].from, FeedbackAuthor::Operators);
    assert!(first.messages[0].new && !first.messages[1].new);

    // The public form's context as the API sends it; no image.
    let form: FeedbackEntryContext = serde_json::from_value(json!({"client": "form",
        "os": null, "app_version": null, "locale": "en", "page": null}))
    .unwrap();
    assert_eq!(form.client, FeedbackClient::Form);
    assert!(form.os.is_none() && form.page.is_none());

    let reply: FeedbackMessage = serde_json::from_value(json!({
        "id": "00000000-0000-0000-0000-000000000004", "from": "you", "text": "Noch was.",
        "created_at": "2026-11-12T11:00:00Z", "new": false}))
    .unwrap();
    assert_eq!(reply.from, FeedbackAuthor::You);

    let staged: ImageStaged =
        serde_json::from_value(json!({"image": "00000000-0000-0000-0000-000000000005"})).unwrap();
    let context = FeedbackContext {
        client: FeedbackClient::Desktop,
        os: DeviceOs::Windows,
        app_version: "0.10.0".into(),
        locale: "en".into(),
        page: "/settings/appearance".into(),
    };
    let with_image = NewFeedback {
        kind: FeedbackKind::Idea,
        text: "Mehr Themes".into(),
        image: Some(staged.image),
        context: context.clone(),
        diagnostics: Some(json!({"samples": []})),
    };
    assert_eq!(
        serde_json::to_value(&with_image).unwrap(),
        json!({"kind": "idea", "text": "Mehr Themes", "diagnostics": {"samples": []},
            "image": "00000000-0000-0000-0000-000000000005",
            "context": {"client": "desktop", "os": "windows", "app_version": "0.10.0",
                "locale": "en", "page": "/settings/appearance"}})
    );
    let without = NewFeedback {
        kind: FeedbackKind::Praise,
        text: "Toll".into(),
        image: None,
        context,
        diagnostics: None,
    };
    let body = serde_json::to_value(&without).unwrap();
    assert!(body.get("image").is_none(), "{body}");
    assert!(body.get("diagnostics").is_none(), "{body}");
    assert_eq!(body["kind"], "praise");
}

/// What the app sends along: this build's system and version, the
/// interface's language, and the route without query or fragment.
#[test]
fn the_feedback_context_of_this_app() {
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let context = FeedbackContext::desktop("/operator/feedback?entry=1#x");
    assert_eq!(context.client, FeedbackClient::Desktop);
    assert_eq!(context.os, DeviceOs::THIS_BUILD);
    assert_eq!(context.app_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(context.locale, "en");
    assert_eq!(context.page, "/operator/feedback");
    let expected = if cfg!(target_os = "windows") {
        "(windows)"
    } else if cfg!(target_os = "macos") {
        "(macos)"
    } else {
        "(linux)"
    };
    assert!(gelabber_client::http::USER_AGENT.ends_with(expected));
    assert_eq!(
        serde_json::to_value(DeviceOs::THIS_BUILD).unwrap(),
        expected.trim_matches(['(', ')'])
    );

    assert_eq!(feedback_page("/s/a/c/b#m"), "/s/a/c/b");
    assert_eq!(feedback_page("//evil"), "/");
    assert_eq!(feedback_page("settings"), "/");
    let long = format!("/{}", "ä".repeat(400));
    assert_eq!(feedback_page(&long).chars().count(), FEEDBACK_PAGE_MAX);
}

/// A DM says whether the user blocks the peer (#565), left out while
/// false as the server writes it; a block the other way is not told (#619),
/// and a block list entry reads.
#[test]
fn blocked_dms_and_the_block_list() {
    let mut json: Value = serde_json::from_str(include_str!("fixtures/dm.json")).expect("fixture");
    let dm: DirectMessage = serde_json::from_value(json.clone()).unwrap();
    assert!(!dm.blocked);
    assert_eq!(serde_json::to_value(&dm).unwrap(), json);
    json["blocked"] = Value::Bool(true);
    let dm: DirectMessage = serde_json::from_value(json.clone()).unwrap();
    assert!(dm.blocked);
    assert_eq!(serde_json::to_value(&dm).unwrap(), json);
    let list: Vec<BlockedUser> = serde_json::from_str(
        r#"[{"id":"7cd32018-b2d5-4a9d-af2e-eb2b2a8366ab","name":"Jonas","avatar_url":null,"created_at":"2026-11-15T10:00:00Z"}]"#,
    )
    .unwrap();
    assert_eq!(list[0].name, "Jonas");
}

/// GEL-614: the upload quota names the server's attachment limits.
#[test]
fn the_upload_quota_names_the_attachment_limits() {
    const MIB: u64 = 1024 * 1024;
    let json = serde_json::json!({
        "used": 0, "limit": null, "resets_at": "2026-12-17T00:00:00Z",
        "file_max": 50 * MIB, "message_max": 100 * MIB
    });
    let quota: UploadQuota = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(
        quota.attachment_limits(),
        AttachmentLimits {
            file: 50 * MIB,
            message: 100 * MIB
        }
    );
    assert_eq!(serde_json::to_value(&quota).unwrap(), json);
}

/// GEL-81: a typing frame in the default style names none, one of a newer
/// server may carry a style or a field this app does not know. Both still
/// show typing.
#[test]
fn a_typing_frame_with_and_without_a_style() {
    use serde_json::json;
    let frame = |more: serde_json::Value| {
        let mut frame = json!({"op": "y", "s": uuid::Uuid::from_u128(1),
            "c": uuid::Uuid::from_u128(2), "u": uuid::Uuid::from_u128(3), "on": true});
        let fields = frame.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        match serde_json::from_value(frame).unwrap() {
            ServerFrame::Typing { on: true, st, .. } => TypingStyle::from_wire(st),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(frame(json!({})), TypingStyle::Dots);
    assert_eq!(frame(json!({"st": 1})), TypingStyle::Pulse);
    assert_eq!(frame(json!({"st": 2})), TypingStyle::Still);
    assert_eq!(frame(json!({"st": 9, "new": "field"})), TypingStyle::Dots);
}

/// GEL-231: the account's choice for reactions as the API spells it, both
/// ways, and the gateway frame `rx` that announces one.
#[test]
fn reaction_notices_and_their_frame() {
    use serde_json::json;
    for (choice, word) in [
        (ReactionNotices::Off, "off"),
        (ReactionNotices::Dms, "dms"),
        (ReactionNotices::All, "all"),
    ] {
        let answer = json!({"hide_content": true, "reactions": word, "live_notices": true});
        let privacy: NotificationPrivacy = serde_json::from_value(answer.clone()).unwrap();
        assert_eq!(privacy.reactions, choice);
        assert_eq!(serde_json::to_value(privacy).unwrap(), answer);
    }

    let channel = json!({"op": "rx",
        "message": "00000000-0000-4000-8000-000000000001",
        "channel": "00000000-0000-4000-8000-000000000002",
        "server": "00000000-0000-4000-8000-000000000003",
        "emoji": "👍",
        "from": {"id": "00000000-0000-4000-8000-000000000004", "name": "Ada",
                 "avatar_url": "/api/avatars/ada.png"},
        "others": 3,
        "excerpt": "hallo zusammen",
        "at": "2026-12-17T10:00:00Z"});
    let frame: ServerFrame = serde_json::from_value(channel.clone()).unwrap();
    let ServerFrame::Reaction(notice) = &frame else {
        panic!("{frame:?}");
    };
    assert_eq!(
        notice.message,
        uuid::Uuid::from_u128(0x4000_8000_0000_0000_0001)
    );
    assert_eq!(
        notice.server,
        Some(uuid::Uuid::from_u128(0x4000_8000_0000_0000_0003))
    );
    assert_eq!(notice.emoji, "👍");
    assert_eq!(notice.from.name, "Ada");
    assert_eq!(notice.others, 3);
    assert_eq!(notice.excerpt, "hallo zusammen");
    assert_eq!(serde_json::to_value(&frame).unwrap(), channel);

    // A direct message has no server.
    let mut dm = channel.clone();
    dm.as_object_mut().unwrap().remove("server");
    let frame: ServerFrame = serde_json::from_value(dm.clone()).unwrap();
    let ServerFrame::Reaction(notice) = &frame else {
        panic!("{frame:?}");
    };
    assert_eq!(notice.server, None);
    assert_eq!(serde_json::to_value(&frame).unwrap(), dm);
}

/// GEL-202: the gateway frame `rg` that rings the account into a voice
/// channel, quiet or not, and the one that ends the ring. One this client
/// cannot read ends nothing.
#[test]
fn rings_and_their_frame() {
    use serde_json::json;
    let mut ring = json!({"op": "rg",
        "s": "00000000-0000-4000-8000-000000000001",
        "c": "00000000-0000-4000-8000-000000000002",
        "n": {"id": "00000000-0000-4000-8000-000000000003", "at": "2026-12-20T10:00:00Z",
              "u": {"id": "00000000-0000-4000-8000-000000000004", "name": "Ada",
                    "avatar_url": null}}});
    let frame: ServerFrame = serde_json::from_value(ring.clone()).unwrap();
    let ServerFrame::Ring {
        n: Some(notice), ..
    } = &frame
    else {
        panic!("{frame:?}");
    };
    assert_eq!((notice.u.name.as_str(), notice.q), ("Ada", false));
    assert_eq!(serde_json::to_value(&frame).unwrap(), ring);

    ring["n"]["q"] = json!(true);
    let frame: ServerFrame = serde_json::from_value(ring.clone()).unwrap();
    assert!(matches!(&frame, ServerFrame::Ring { n: Some(n), .. } if n.q));

    ring["n"] = json!({"id": 7});
    assert!(serde_json::from_value::<ServerFrame>(ring.clone()).is_err());
    ring.as_object_mut().unwrap().remove("n");
    let frame: ServerFrame = serde_json::from_value(ring).unwrap();
    assert!(matches!(frame, ServerFrame::Ring { n: None, .. }));
}

/// GEL-322: the frames of a conversation's call as the server sends them.
#[test]
fn a_conversations_call_and_its_frames() {
    use serde_json::json;
    let dm = "00000000-0000-4000-8000-000000000001";
    let ada = "00000000-0000-4000-8000-000000000004";
    let rung = json!({"op": "cr", "c": dm,
        "n": {"id": "00000000-0000-4000-8000-000000000003", "at": "2026-12-20T10:00:00Z",
              "u": {"id": ada, "name": "Ada", "avatar_url": null}, "q": true}});
    let frame: ServerFrame = serde_json::from_value(rung.clone()).unwrap();
    assert!(matches!(&frame, ServerFrame::Call { n: Some(n), .. } if n.q && n.u.name == "Ada"));
    assert_eq!(serde_json::to_value(&frame).unwrap(), rung);
    let over: ServerFrame = serde_json::from_value(json!({"op": "cr", "c": dm})).unwrap();
    assert!(matches!(over, ServerFrame::Call { n: None, .. }));

    for (said, read) in [
        ("ringing", CallAnswer::Ringing),
        ("declined", CallAnswer::Declined),
        ("limited", CallAnswer::Limited),
        ("busy", CallAnswer::Other),
    ] {
        let answers = json!({"op": "cs", "c": dm, "left": 12_500, "people": {ada: said}});
        let ServerFrame::CallAnswers { left, people, .. } =
            serde_json::from_value(answers).unwrap()
        else {
            panic!("the answers");
        };
        assert_eq!(left, 12_500);
        assert_eq!(people[&ada.parse().unwrap()], read, "{said}");
    }

    let removed = json!({"op": "vr", "s": dm, "c": dm, "r": "call_closed"});
    assert!(matches!(
        serde_json::from_value(removed).unwrap(),
        ServerFrame::VoiceRemoved {
            r: Some(RemovalReason::CallClosed),
            ..
        }
    ));
}

/// GEL-322: a v0.31 server does not say `callable`: nobody is called there
/// (remove in v0.33).
#[test]
fn a_conversation_is_callable_only_when_the_server_says_so() {
    use serde_json::json;
    let read = |callable: Option<bool>| {
        let mut dm = json!({
            "id": "00000000-0000-4000-8000-000000000001", "kind": "dm",
            "created_at": "2026-12-01T00:00:00Z",
            "peer": {"id": "00000000-0000-4000-8000-000000000004", "name": "Ada",
                     "avatar_url": null},
        });
        if let Some(callable) = callable {
            dm["callable"] = json!(callable);
        }
        serde_json::from_value::<DirectMessage>(dm)
            .unwrap()
            .callable
    };
    assert_eq!(
        [read(None), read(Some(false)), read(Some(true))],
        [false, false, true]
    );
}

/// GEL-322: a call's line is new only to whom it rang and who missed it.
#[test]
fn a_calls_line_is_new_only_to_whoever_missed_it() {
    use serde_json::json;
    let id = uuid::Uuid::from_u128;
    let line = |kind: &str| -> Message {
        serde_json::from_value(json!({
            "id": id(9), "channel_id": id(8),
            "author": {"id": id(1), "name": "Ada", "avatar_url": null},
            "content": "x", "created_at": "2026-12-01T00:00:00Z", "edited_at": null,
            "revision": 0, "created_order": 1,
            "system": {"kind": kind, "params": {
                "by": {"id": id(1), "name": "Ada"}, "seconds": 90, "missed": [id(3)]}},
        }))
        .unwrap()
    };
    let new_to = |kind: &str| [1, 2, 3].map(|user| line(kind).new_to(id(user)));
    assert_eq!(new_to("call"), [false, false, true]);
    assert_eq!(new_to("group_left"), [false, true, true]);
}

/// GEL-272: a server that knows a kind of channel this client does not
/// keeps its other channels, in the detail and in a template's layout.
#[test]
fn a_channel_of_an_unknown_kind_is_left_out_and_the_server_still_loads() {
    use serde_json::json;
    let mut detail = fixture("server_wohnzimmer");
    let before: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
    let mut stage = detail["channels"][0].clone();
    stage["id"] = json!("00000000-0000-0000-0000-0000000000aa");
    stage["kind"] = json!("stage");
    detail["channels"].as_array_mut().unwrap().insert(0, stage);
    let read: ServerDetail = serde_json::from_value(detail).unwrap();
    assert_eq!(read.channels, before.channels);

    let layout: Layout = serde_json::from_value(json!({
        "categories": [],
        "channels": [
            {"name": "Bühne", "kind": "stage"},
            {"name": "Hilfe", "kind": "forum", "require_tag": true, "tags": [{"name": "Frage"}]},
        ],
    }))
    .unwrap();
    let kinds: Vec<_> = layout.channels.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ChannelKind::Forum]);
}

/// The shapes of forums and posts (GEL-272) as backend/api sends them
/// (`backend/api/tests/forums.rs`).
#[test]
fn forums_posts_and_their_frames() {
    use serde_json::json;
    let id = |n: u128| uuid::Uuid::from_u128(n);
    let mut detail = fixture("server_wohnzimmer");
    detail["forums"] = json!(true);
    let mut forum = detail["channels"][0].clone();
    forum["id"] = json!(id(20));
    forum["kind"] = json!("forum");
    forum["require_tag"] = json!(true);
    forum["tags"] = json!([{"id": id(21), "name": "Frage", "emoji": "❓"},
        {"id": id(22), "name": "Idee", "emoji": null}]);
    detail["channels"].as_array_mut().unwrap().push(forum);
    let read: ServerDetail = serde_json::from_value(detail.clone()).unwrap();
    assert!(read.forums);
    let forum = read.channels.last().unwrap();
    assert!(forum.kind == ChannelKind::Forum && forum.require_tag && forum.tags.len() == 2);
    assert_eq!(serde_json::to_value(&read).unwrap(), detail);

    let card = json!({
        "id": id(30), "server_id": id(6), "forum_id": id(20), "title": "Wie geht das?",
        "author": {"id": id(1), "name": "Ada", "avatar_url": null},
        "created_at": "2026-12-19T12:00:00Z", "last_activity_at": "2026-12-19T13:00:00Z",
        "first_message_id": null, "excerpt": null, "files": 2, "tag_ids": [id(21)],
        "reply_count": 1000, "pinned": true, "closed": false, "following": true,
        "unread_count": 3,
    });
    let read: PostCard = serde_json::from_value(card.clone()).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), card);

    let page: SearchPage = serde_json::from_value(json!({
        "messages": [], "has_more": false, "total": 0, "matched": [], "posts": [card],
        "places": {id(30).to_string(): {"forum_id": id(20), "title": "Wie geht das?"}},
    }))
    .unwrap();
    assert_eq!(page.posts, [read]);
    assert_eq!(page.places[&id(30)].forum_id, id(20));

    let frame = |value| serde_json::from_value::<ServerFrame>(value).unwrap();
    let (s, c, p) = (id(6), id(20), id(30));
    assert_eq!(
        frame(json!({"op": "po", "s": s, "c": c, "p": p})),
        ServerFrame::Post { s, c, p, x: false }
    );
    assert_eq!(
        frame(json!({"op": "po", "s": s, "c": c, "p": p, "x": true})),
        ServerFrame::Post { s, c, p, x: true }
    );
    assert_eq!(frame(json!({"op": "fp"})), ServerFrame::FollowedPosts);
}
