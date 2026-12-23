use super::tests::{routes, signed_in, wait};
use super::*;
use crate::forums::tests::{card, detail, followed};
use crate::forums::{NewPost, PostCard, PostPatch, PostQuery, PostSort};
use crate::gateway::GatewayEvent;
use crate::models::Personal;

const SERVER: Uuid = Uuid::from_u128(6);
const FORUM: Uuid = Uuid::from_u128(20);
const POST: Uuid = Uuid::from_u128(1);

/// Signed in, with the server's detail and nothing open.
fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.write(|s| {
        s.view = crate::View::default();
        let detail = serde_json::from_value(detail()).unwrap();
        s.server_details.insert(SERVER, detail);
        s.server_fetched.insert(SERVER, std::time::Instant::now());
        s.servers_fetched = Some(std::time::Instant::now());
    });
    client
}

fn count(seen: &parking_lot::Mutex<Vec<String>>, start: &str) -> usize {
    let seen = seen.lock();
    seen.iter().filter(|line| line.starts_with(start)).count()
}

fn posts(line: &str) -> (&'static str, String) {
    if line.starts_with(&format!("GET /api/channels/{FORUM}/posts")) {
        let page =
            serde_json::json!({"pinned": [], "posts": [card(1, "Eins", 30)], "next": "2026|x"});
        return ("200 OK", page.to_string());
    }
    if line.starts_with(&format!("GET /api/posts/{POST} ")) {
        return ("200 OK", card(1, "Eins, neu", 30).to_string());
    }
    if line.starts_with(&format!("PUT /api/channels/{POST}/read ")) {
        // The server leaves out that the post is not followed.
        let mut row = serde_json::to_value(followed(1, 0, 5)).unwrap();
        row.as_object_mut().unwrap().remove("following");
        return ("200 OK", row.to_string());
    }
    if line.contains("/messages?") {
        return ("200 OK", r#"{"messages":[],"has_more":false}"#.into());
    }
    if line.starts_with("GET /api/messages/unread ") {
        return ("200 OK", "[]".into());
    }
    ("404 Not Found", r#"{"error":"not_found"}"#.into())
}

fn post_frame(gone: bool) -> GatewayEvent {
    GatewayEvent::Frame(ServerFrame::Post {
        s: SERVER,
        c: FORUM,
        p: POST,
        x: gone,
    })
}

#[test]
fn a_forum_opens_with_its_posts_and_a_post_with_its_messages() {
    let (url, seen) = routes(posts);
    let client = client(&url);
    client.open_server_channel(SERVER, FORUM);
    wait("the list", || {
        client.with_state(|s| s.post_lists.get(&FORUM).is_some_and(|l| l.loaded))
    });
    assert_eq!(
        count(&seen, &format!("GET /api/channels/{FORUM}/messages")),
        0
    );

    client.load_more_posts(FORUM);
    let next = format!("GET /api/channels/{FORUM}/posts?sort=activity&limit=30&before=2026%7Cx ");
    wait("the next page", || count(&seen, &next) == 1);

    client.open_server_channel(SERVER, POST);
    wait("the post", || {
        client.with_state(|s| {
            s.posts.get(&POST).is_some_and(|p| p.title == "Eins, neu")
                && s.messages(POST).is_some_and(|h| h.loaded)
        })
    });
}

/// "Load more", a post, and back to the forum.
#[test]
fn a_forum_opened_again_keeps_the_pages_loaded_before() {
    let (url, seen) = routes(|line| {
        if line.starts_with(&format!("GET /api/channels/{FORUM}/posts")) {
            let page = if line.contains("before=2026%7Cx ") {
                serde_json::json!({"posts": [card(2, "Zwei", 20)], "next": "2026|y"})
            } else {
                serde_json::json!({
                    "pinned": [], "posts": [card(1, "Eins", 30)], "next": "2026|x",
                })
            };
            return ("200 OK", page.to_string());
        }
        posts(line)
    });
    let client = client(&url);
    let listed = |len: usize| {
        client.with_state(|s| {
            let list = s.post_lists.get(&FORUM);
            list.is_some_and(|l| l.loaded && !l.loading && l.posts.len() == len)
        })
    };
    client.open_server_channel(SERVER, FORUM);
    wait("the list", || listed(1));
    client.load_more_posts(FORUM);
    wait("the next page", || listed(2));

    client.open_server_channel(SERVER, POST);
    wait("the post", || {
        client.with_state(|s| s.messages(POST).is_some_and(|h| h.loaded))
    });
    let first = format!("GET /api/channels/{FORUM}/posts?sort=activity&limit=30 ");
    let before = count(&seen, &first);
    client.open_server_channel(SERVER, FORUM);
    wait("the list read again", || {
        count(&seen, &first) > before && client.with_state(|s| !s.post_lists[&FORUM].loading)
    });
    client.with_state(|s| {
        let list = &s.post_lists[&FORUM];
        assert_eq!(list.posts, [Uuid::from_u128(1), Uuid::from_u128(2)]);
        assert_eq!(list.next.as_deref(), Some("2026|y"));
    });
}

/// A list of three pages is read again, and by another sort before the
/// second page is there: the third is not asked for.
#[test]
fn a_newer_read_of_a_forum_ends_the_one_before() {
    static SECOND: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let (url, seen) = routes(|line| {
        if !line.starts_with(&format!("GET /api/channels/{FORUM}/posts")) {
            return posts(line);
        }
        let (post, next) = if line.contains("before=2026%7Cx ") {
            drop(SECOND.lock());
            (card(2, "Zwei", 20), "2026|y")
        } else if line.contains("before=") {
            (card(3, "Drei", 10), "2026|z")
        } else {
            (card(1, "Eins", 30), "2026|x")
        };
        let page = serde_json::json!({"pinned": [], "posts": [post], "next": next});
        ("200 OK", page.to_string())
    });
    let client = client(&url);
    client.write(|s| {
        let list = s.post_lists.entry(FORUM).or_default();
        list.posts = [1, 2, 3].map(Uuid::from_u128).to_vec();
        list.loaded = true;
    });
    let page = |sort: &str, before: &str| {
        let line = format!("GET /api/channels/{FORUM}/posts?sort={sort}&limit=30{before} ");
        count(&seen, &line)
    };
    let held = SECOND.lock();
    let (this, epoch) = (client.clone(), client.epoch());
    let read = client
        .runtime()
        .spawn(async move { this.read_posts(FORUM, epoch).await });
    wait("the second page", || {
        page("activity", "&before=2026%7Cx") == 1
    });
    let query = PostQuery {
        sort: PostSort::Newest,
        ..PostQuery::default()
    };
    client.set_post_query(FORUM, query);
    drop(held);
    client.runtime().block_on(read).unwrap();
    assert_eq!(page("activity", "&before=2026%7Cy"), 0);
    wait("the list by its new sort", || {
        client.with_state(|s| s.post_lists[&FORUM].posts == [Uuid::from_u128(1)])
    });
}

/// From its forum, whose list has the card, while the card alone cannot be
/// read again.
#[test]
fn a_post_opens_with_its_messages_when_its_card_fails_to_load() {
    let (url, _) = routes(|line| {
        if line.starts_with(&format!("GET /api/posts/{POST} ")) {
            return (
                "500 Internal Server Error",
                r#"{"error":"internal"}"#.into(),
            );
        }
        posts(line)
    });
    let client = client(&url);
    client.open_server_channel(SERVER, FORUM);
    wait("the list", || {
        client.with_state(|s| s.post_lists.get(&FORUM).is_some_and(|l| l.loaded))
    });
    client.open_server_channel(SERVER, POST);
    wait("the messages", || {
        client.with_state(|s| s.messages(POST).is_some_and(|h| h.loaded))
    });
    client.with_state(|s| assert_eq!(s.posts[&POST].title, "Eins"));
}

#[test]
fn a_burst_of_changes_reads_the_post_once() {
    let (url, seen) = routes(posts);
    let client = client(&url);
    client.open_server_channel(SERVER, FORUM);
    wait("the list", || {
        client.with_state(|s| s.post_lists.get(&FORUM).is_some_and(|l| l.loaded))
    });
    for _ in 0..4 {
        client.on_gateway(post_frame(false));
    }
    wait("the new title", || {
        client.with_state(|s| s.posts[&POST].title == "Eins, neu")
    });
    assert_eq!(count(&seen, &format!("GET /api/posts/{POST} ")), 1);
}

/// Deleted while it is open: said once, and the page learns where to go.
#[test]
fn a_post_deleted_on_screen_says_so_and_leads_to_its_forum() {
    let (url, _) = routes(posts);
    let client = client(&url);
    client.open_server_channel(SERVER, POST);
    wait("the post", || {
        client.with_state(|s| s.view.channel == Some(POST) && s.posts.contains_key(&POST))
    });
    client.on_gateway(post_frame(true));
    client.on_gateway(post_frame(true));
    let said = Notice::Info(gelabber_i18n::forums::post_gone("Eins, neu"));
    assert_eq!(client.take_notices(), [said]);
    client.with_state(|s| {
        assert_eq!(s.gone_posts.get(&POST), Some(&FORUM));
        assert!(!s.posts.contains_key(&POST));
    });
}

/// Before the forum's content notice is confirmed (GEL-264) nothing says the
/// title.
#[test]
fn a_post_deleted_behind_its_forums_notice_is_not_named() {
    let (url, _) = routes(posts);
    let client = client(&url);
    client.write(|s| {
        let detail = s.server_details.get_mut(&SERVER).unwrap();
        detail.channel_notices = vec![FORUM];
        let mut channels = detail.channels.iter_mut();
        let forum = channels.find(|c| c.id == FORUM).unwrap();
        forum.content_warning = Some(crate::ContentWarning::Spoiler);
        s.take_post(serde_json::from_value(card(1, "Eins", 30)).unwrap());
        s.view = crate::View {
            server: Some(SERVER),
            channel: Some(POST),
        };
    });
    client.on_gateway(post_frame(true));
    assert_eq!(client.take_notices(), []);
    client.with_state(|s| assert_eq!(s.gone_posts.get(&POST), Some(&FORUM)));
}

fn naming() -> serde_json::Value {
    serde_json::json!({
        "id": Uuid::from_u128(9), "channel_id": POST,
        "author": {"id": Uuid::from_u128(2), "name": "Ada", "avatar_url": null},
        "content": "Schau mal", "created_at": "2026-12-19T12:00:00Z",
        "revision": 1, "created_order": 1, "mentions": [Uuid::from_u128(1)],
    })
}

/// `named`: what the server says of it.
fn mention(named: Option<bool>) -> GatewayEvent {
    let mut frame =
        serde_json::json!({"op": "mp", "s": SERVER, "c": FORUM, "t": "Grüße", "d": naming()});
    if let Some(named) = named {
        frame["p"] = named.into();
    }
    GatewayEvent::Frame(serde_json::from_value(frame).unwrap())
}

/// `mp`: the account does not follow the post, so nothing else tells of it.
#[test]
fn a_mention_in_a_post_not_followed_is_announced_with_its_place() {
    let (url, _) = routes(posts);
    let client = client(&url);
    let tapped = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let taps = tapped.clone();
    client.set_event_tap(Some(std::sync::Arc::new(move |event: &EventFrame| {
        taps.lock().push((event.c, event.personal));
    })));
    client.on_gateway(mention(Some(true)));
    let notices = client.take_notices();
    assert!(
        matches!(
            &notices[..],
            [Notice::Message { server: SERVER, message, personal: Personal::Named }]
                if message.content == "Schau mal"
        ),
        "{notices:?}"
    );
    assert_eq!(*tapped.lock(), [(Some(POST), Personal::Named)]);
    let place = client.with_state(|s| s.post_place(POST)).unwrap();
    assert_eq!((place.forum, place.title.as_str()), (FORUM, "Grüße"));
}

/// Through `@here` in a followed post that was quiet. A v0.32 server does
/// not say which it is (remove in v0.34).
#[test]
fn a_mention_of_everyone_in_a_post_is_not_one_of_the_account() {
    let (url, _) = routes(posts);
    for (named, said) in [
        (Some(false), Personal::Reply),
        (Some(true), Personal::Named),
        (None, Personal::Named),
    ] {
        let client = client(&url);
        client.on_gateway(mention(named));
        let notices = client.take_notices();
        assert!(
            matches!(&notices[..], [Notice::Message { personal, .. }] if *personal == said),
            "{named:?}: {notices:?}"
        );
    }
}

/// While it is open its topic brings every reply; only a mention is said.
#[test]
fn an_open_post_that_is_not_followed_raises_nothing_by_itself() {
    let (url, _) = routes(posts);
    let client = client(&url);
    let reply = |id: u128| {
        serde_json::json!({
            "id": Uuid::from_u128(id), "channel_id": POST,
            "author": {"id": Uuid::from_u128(2), "name": "Ada", "avatar_url": null},
            "content": "Neu", "created_at": "2026-12-19T12:00:00Z",
            "revision": 1, "created_order": id,
        })
    };
    let event = |id: u128| {
        let event = serde_json::json!({"t": "c", "s": SERVER, "c": POST, "n": id, "d": reply(id)});
        GatewayEvent::Event(serde_json::from_value(event).unwrap())
    };
    client.write(|s| s.take_post(serde_json::from_value(card(1, "Eins", 30)).unwrap()));
    client.on_gateway(event(7));
    assert_eq!(client.take_notices(), []);
    client.write(|s| s.apply_read_states(vec![followed(1, 1, 5)]));
    client.on_gateway(event(8));
    assert!(matches!(
        &client.take_notices()[..],
        [Notice::Message { .. }]
    ));
}

#[test]
fn following_or_not_reads_the_unread_rows_again() {
    let (url, seen) = routes(|line| match line.starts_with("DELETE") {
        true => ("204 No Content", String::new()),
        false => posts(line),
    });
    let client = client(&url);
    client.write(|s| {
        let mut post: PostCard = serde_json::from_value(card(1, "Eins", 30)).unwrap();
        post.following = true;
        s.take_post(post);
        s.apply_read_states(vec![followed(1, 2, 5)]);
    });
    client.follow_post(POST, false);
    wait("the row gone", || client.with_state(|s| s.read.is_empty()));
    assert!(!client.with_state(|s| s.posts[&POST].following));
    assert_eq!(
        count(&seen, &format!("DELETE /api/posts/{POST}/follow ")),
        1
    );

    // On another device: the row and the open post's card are read again.
    client.open_server_channel(SERVER, POST);
    wait("the post", || {
        client.with_state(|s| s.messages(POST).is_some_and(|h| h.loaded))
    });
    seen.lock().clear();
    client.on_gateway(GatewayEvent::Frame(ServerFrame::FollowedPosts));
    wait("both again", || {
        count(&seen, "GET /api/messages/unread ") == 1
            && count(&seen, &format!("GET /api/posts/{POST} ")) == 1
    });
}

/// Announcing a file and taking it.
fn upload(line: &str) -> Option<(&'static str, String)> {
    if line.starts_with(&format!("POST /api/channels/{FORUM}/attachments ")) {
        let presigned = serde_json::json!({
            "attachment": {
                "id": Uuid::from_u128(80), "filename": "a.txt", "content_type": "text/plain",
                "size": 2, "width": null, "height": null, "url": "/a", "spoiler": false,
            },
            "id": Uuid::from_u128(80), "expires_in": 60, "upload_url": "/upload", "headers": {},
        });
        return Some(("201 Created", presigned.to_string()));
    }
    let taken = line.starts_with("PUT /upload ");
    taken.then(|| ("200 OK", String::new()))
}

fn with_file(nonce: Uuid) -> NewPost {
    NewPost {
        forum: FORUM,
        title: "Eins".into(),
        tag_ids: Vec::new(),
        content: String::new(),
        files: vec![crate::OutgoingFile {
            filename: "a.txt".into(),
            content_type: "text/plain".into(),
            data: std::sync::Arc::new(b"ab".to_vec()),
            ..crate::OutgoingFile::default()
        }],
        nonce,
    }
}

/// Neither once its dialog went nor once the account did.
#[test]
fn a_post_that_is_not_wanted_any_more_is_not_created_after_its_upload() {
    static UPLOADS: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let (url, seen) = routes(|line| {
        if line.starts_with("PUT /upload ") {
            drop(UPLOADS.lock());
        }
        upload(line).unwrap_or_else(|| posts(line))
    });
    let client = client(&url);
    for signs_out in [false, true] {
        seen.lock().clear();
        let held = UPLOADS.lock();
        let mut post = Some(client.create_post(with_file(Uuid::new_v4())));
        wait("the upload", || count(&seen, "PUT /upload ") == 1);
        match signs_out {
            true => client.write(|s| s.reset_account()),
            false => drop(post.take()),
        }
        drop(held);
        wait("the end", || !client.busy());
        let asked = count(&seen, &format!("POST /api/channels/{FORUM}/posts "));
        assert_eq!(asked, 0, "signs out: {signs_out}");
    }
}

/// A new post that did not go through keeps its files: the retry with the
/// same nonce uploads none of them a second time.
#[test]
fn a_post_sent_again_does_not_upload_its_files_again() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static TRIES: AtomicUsize = AtomicUsize::new(0);
    let (url, seen) = routes(|line| {
        if let Some(answer) = upload(line) {
            return answer;
        }
        if line.starts_with(&format!("POST /api/channels/{FORUM}/posts ")) {
            return match TRIES.fetch_add(1, Ordering::SeqCst) {
                0 => (
                    "500 Internal Server Error",
                    r#"{"error":"internal"}"#.into(),
                ),
                _ => ("201 Created", card(1, "Eins", 30).to_string()),
            };
        }
        posts(line)
    });
    let client = client(&url);
    let nonce = Uuid::from_u128(77);
    let new = with_file(nonce);
    let key = crate::new_post_op(nonce);
    let _first = client.create_post(new.clone());
    wait("the failure", || {
        client.with_state(|s| matches!(s.op(&key), Some(OpState::Failed(_))))
    });
    let _again = client.create_post(new);
    wait("the post", || {
        client.with_state(|s| s.created_post == Some((nonce, POST)))
    });
    assert_eq!(count(&seen, "PUT /upload "), 1);
    assert_eq!(
        count(&seen, &format!("POST /api/channels/{FORUM}/posts ")),
        2
    );
}

#[test]
fn a_refused_close_or_pin_says_what_failed() {
    let (url, _) = routes(|line| match line.starts_with("PATCH") {
        true => ("409 Conflict", r#"{"error":"pins_full"}"#.into()),
        false => posts(line),
    });
    let client = client(&url);
    let patch = PostPatch {
        pinned: Some(true),
        ..PostPatch::default()
    };
    client.update_post(POST, patch);
    let mut notices = Vec::new();
    let start = std::time::Instant::now();
    while notices.is_empty() && start.elapsed() < std::time::Duration::from_secs(5) {
        notices = client.take_notices();
    }
    assert!(
        matches!(&notices[..], [Notice::Failed { failed, error, .. }]
            if *failed == gelabber_i18n::forums::post_not_saved()
                && crate::error_message(error.code()) == gelabber_i18n::forums::error_pins_full()),
        "{notices:?}"
    );
}

/// A followed post that was quiet for long: `mp` brings its new message, and
/// the post's topic, subscribed after `fp`, may bring it again.
#[test]
fn a_message_from_mp_and_from_the_posts_topic_is_announced_once() {
    let (url, _) = routes(posts);
    let client = client(&url);
    let event = serde_json::json!({"t": "c", "s": SERVER, "c": POST, "n": 7, "d": naming()});
    let event = || GatewayEvent::Event(serde_json::from_value(event.clone()).unwrap());
    client.on_gateway(mention(Some(true)));
    client.write(|s| s.apply_read_states(vec![followed(1, 1, 5)]));
    client.on_gateway(event());
    assert_eq!(client.take_notices().len(), 1);
    client.on_gateway(mention(Some(true)));
    assert_eq!(client.take_notices(), []);
}

/// Reading a post answers with its row, followed or not.
#[test]
fn a_post_that_is_read_is_not_followed_by_it() {
    let (url, _) = routes(posts);
    let client = client(&url);
    client.write(|s| {
        s.take_post(serde_json::from_value(card(1, "Eins", 30)).unwrap());
        s.channel_mut(POST).read_failed = true;
    });
    client.mark_read(POST);
    wait("the answer", || {
        client.with_state(|s| s.messages(POST).is_some_and(|h| !h.read_failed))
    });
    client.mark_conversation_read(POST);
    wait("the menu's answer", || {
        client.with_state(|s| s.op(&format!("read:{POST}")) == Some(&OpState::Done))
    });
    client.with_state(|s| {
        assert!(!s.read.contains_key(&POST));
        assert!(s.followed_posts().is_empty());
        assert!(
            !s.desired_topics()
                .contains(&crate::models::Topic::channel(SERVER, POST))
        );
    });
}

/// GEL-272: the row of the unread counts brings the title of a post that was
/// renamed while nobody told this client.
#[test]
fn a_followed_post_renamed_while_offline_has_its_new_title_after_the_reconnect() {
    let (url, _) = routes(|line| {
        if line.starts_with("GET /api/messages/unread ") {
            let mut row = serde_json::to_value(followed(1, 0, 5)).unwrap();
            row["title"] = "Umbenannt".into();
            return ("200 OK", serde_json::json!([row]).to_string());
        }
        if line.starts_with(&format!("GET /api/servers/{SERVER} ")) {
            return ("200 OK", detail().to_string());
        }
        posts(line)
    });
    let client = client(&url);
    client.write(|s| s.take_post(serde_json::from_value(card(1, "Eins", 30)).unwrap()));
    client.on_gateway(GatewayEvent::Ready);
    wait("the new title", || {
        client.with_state(|s| s.posts.get(&POST).is_some_and(|p| p.title == "Umbenannt"))
    });
}

/// Someone else deleted both tags meanwhile: the rest is saved, and nothing
/// failed.
#[test]
fn a_tag_that_is_gone_does_not_stop_the_other_changes() {
    let (url, seen) = routes(|line| {
        if line.starts_with(&format!("POST /api/channels/{FORUM}/tags ")) {
            let tag = serde_json::json!({"id": Uuid::from_u128(93), "name": "Neu", "emoji": null});
            return ("201 Created", tag.to_string());
        }
        posts(line)
    });
    let client = client(&url);
    let patch = crate::ForumTagPatch {
        name: Some("Ton".into()),
        emoji: None,
    };
    let changes = crate::ForumTagChanges {
        remove: vec![Uuid::from_u128(91)],
        update: vec![(Uuid::from_u128(92), patch)],
        create: vec![("Neu".into(), None)],
    };
    client.save_forum_tags(SERVER, FORUM, changes);
    let key = format!("forum_tags:{FORUM}");
    wait("the changes", || {
        client.with_state(|s| s.op(&key).is_some_and(|op| *op != OpState::Pending))
    });
    assert_eq!(
        client.with_state(|s| s.op(&key).cloned()),
        Some(OpState::Done)
    );
    assert_eq!(
        count(&seen, &format!("POST /api/channels/{FORUM}/tags ")),
        1
    );
}
