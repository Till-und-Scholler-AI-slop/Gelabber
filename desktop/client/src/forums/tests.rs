use super::*;
use crate::models::{ReadState, ServerDetail, Topic};
use crate::store::View;
use serde_json::{Value, json};

const SERVER: Uuid = Uuid::from_u128(6);
const FORUM: Uuid = Uuid::from_u128(20);
const TEXT: Uuid = Uuid::from_u128(21);

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// A card whose last message is `active` minutes after noon.
pub(crate) fn card(post: u128, title: &str, active: u32) -> Value {
    json!({
        "id": id(post), "server_id": SERVER, "forum_id": FORUM, "title": title,
        "author": {"id": id(2), "name": "Ada", "avatar_url": null},
        "created_at": "2026-12-19T12:00:00Z",
        "last_activity_at": format!("2026-12-19T12:{active:02}:00Z"),
        "first_message_id": id(post + 500), "excerpt": "Hallo", "files": 0, "tag_ids": [],
        "reply_count": 0, "pinned": false, "closed": false, "following": false,
        "unread_count": 0,
    })
}

fn read(value: Value) -> PostCard {
    serde_json::from_value(value).unwrap()
}

pub(crate) fn detail() -> Value {
    let channel = |id: Uuid, kind: &str| {
        json!({
            "id": id, "server_id": SERVER, "category_id": null, "name": kind, "kind": kind,
            "created_at": "2026-10-01T00:00:00Z", "limited": false, "role_ids": [],
        })
    };
    json!({
        "id": SERVER, "name": "Team", "owner_id": id(1), "created_at": "2026-10-01T00:00:00Z",
        "icon_url": null, "default_notify_level": "all", "afk_timeout_s": 900, "blocked": false,
        "role": "owner", "permissions": [], "member_permissions": [],
        "description": "", "role_choice": false, "join_approval": false,
        "join_message_required": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "categories": [], "members": [], "roles": [], "emoji": [],
        "channels": [channel(FORUM, "forum"), channel(TEXT, "text")],
    })
}

/// The unread row of a followed post.
pub(crate) fn followed(post: u128, unread: i64, latest: i64) -> ReadState {
    serde_json::from_value(json!({
        "channel_id": id(post), "server_id": SERVER, "forum_id": FORUM, "title": "Grüße",
        "following": true, "read_message_id": null, "read_at": null, "read_order": null,
        "membership_at": "2026-10-01T00:00:00Z", "latest_order": latest,
        "unread_count": unread, "mention_count": unread, "suppress_everyone": false, "content_hidden": false,
    }))
    .unwrap()
}

/// The open list, by last activity: posts 1 to 3, the pinned 9 above.
fn listing(next: Option<&str>) -> State {
    let mut state = State::default();
    let detail: ServerDetail = serde_json::from_value(detail()).unwrap();
    state.server_details.insert(SERVER, detail);
    state.post_lists.insert(FORUM, PostList::default());
    let mut pinned = card(9, "Regeln", 1);
    pinned["pinned"] = json!(true);
    let posts = [
        card(1, "Eins", 30),
        card(2, "Zwei", 20),
        card(3, "Drei", 10),
    ];
    let page = PostPage {
        pinned: vec![read(pinned)],
        posts: posts.into_iter().map(read).collect(),
        next: next.map(str::to_owned),
    };
    state.take_posts(FORUM, 0, true, page);
    state
}

fn shown(state: &State) -> (Vec<u128>, Vec<u128>) {
    let list = &state.post_lists[&FORUM];
    let ids = |ids: &[Uuid]| ids.iter().map(Uuid::as_u128).collect();
    (ids(&list.pinned), ids(&list.posts))
}

#[test]
fn a_changed_post_moves_to_its_place_in_the_open_list() {
    let mut state = listing(None);
    state.take_post(read(card(3, "Drei", 40)));
    assert_eq!(shown(&state), (vec![9], vec![3, 1, 2]));
    // A new one, then a pin and its end.
    state.take_post(read(card(4, "Vier", 25)));
    assert_eq!(shown(&state), (vec![9], vec![3, 1, 4, 2]));
    let mut pinned = card(1, "Eins", 30);
    pinned["pinned"] = json!(true);
    state.take_post(read(pinned));
    assert_eq!(shown(&state), (vec![1, 9], vec![3, 4, 2]));
    state.take_post(read(card(1, "Eins", 30)));
    assert_eq!(shown(&state), (vec![9], vec![3, 1, 4, 2]));
    state.drop_post(id(4));
    assert_eq!(shown(&state), (vec![9], vec![3, 1, 2]));
}

/// "Load more" goes on after the last post as it was read, so that one and
/// all above its place stay in the list.
#[test]
fn a_changed_last_post_stays_in_a_list_with_more_pages() {
    let mut state = listing(Some("ts|id"));
    state.take_post(read(card(3, "Umbenannt", 10)));
    assert_eq!(shown(&state), (vec![9], vec![1, 2, 3]));
    // A reply that is deleted again.
    state.take_post(read(card(3, "Drei", 40)));
    assert_eq!(shown(&state), (vec![9], vec![3, 1, 2]));
    state.take_post(read(card(3, "Drei", 10)));
    assert_eq!(shown(&state), (vec![9], vec![1, 2, 3]));
}

/// The last pin leads, whatever is written in the others.
#[test]
fn a_changed_pinned_post_keeps_its_place() {
    let mut state = listing(None);
    let pin = |active| {
        let mut pin = card(8, "Alt", active);
        pin["pinned"] = json!(true);
        read(pin)
    };
    state.take_post(pin(0));
    assert_eq!(shown(&state).0, [8, 9]);
    let mut rules = card(9, "Regeln", 50);
    rules["pinned"] = json!(true);
    state.take_post(read(rules));
    assert_eq!(shown(&state).0, [8, 9]);
}

/// A post the list would show further down than it is read comes with its
/// page; one that no longer has the chosen tag leaves.
#[test]
fn a_deleted_account_leaves_its_post_without_name_and_text() {
    let mut state = listing(None);
    state.drop_author_messages(SERVER, id(3));
    assert_eq!(state.posts[&id(1)].excerpt.as_deref(), Some("Hallo"));
    state.drop_author_messages(SERVER, id(2));
    let post = &state.posts[&id(1)];
    assert!(post.author.deleted);
    assert_eq!((&post.excerpt, post.first_message_id), (&None, None));
    assert_eq!(shown(&state).1, [1, 2, 3]);
}

/// A media channel lists only posts that still have a file (GEL-276).
#[test]
fn a_post_without_files_leaves_the_gallery() {
    let mut state = listing(None);
    let kind = |state: &mut State, kind: ChannelKind| {
        let channels = &mut state.server_details.get_mut(&SERVER).unwrap().channels;
        channels.iter_mut().find(|c| c.id == FORUM).unwrap().kind = kind;
    };
    let mut filled = card(2, "", 50);
    filled["media"] =
        json!([{"id": id(80), "filename": "a.png", "content_type": "image/png", "size": 9}]);
    state.take_post(read(card(3, "Drei", 10)));
    assert_eq!(shown(&state).1, [1, 2, 3], "a forum's posts need no file");

    kind(&mut state, ChannelKind::Media);
    state.take_post(read(filled.clone()));
    state.take_post(read(card(3, "Drei", 55)));
    assert_eq!(shown(&state).1, [2, 1]);
    assert!(state.posts.contains_key(&id(3)), "links still reach it");
    state.take_post(read(card(2, "", 50)));
    assert_eq!(shown(&state).1, [1]);
    state.take_post(read(filled));
    assert_eq!(shown(&state).1, [2, 1]);
}

#[test]
fn a_changed_post_outside_the_list_stays_out() {
    let mut state = listing(Some("ts|id"));
    state.take_post(read(card(5, "Alt", 5)));
    assert_eq!(shown(&state), (vec![9], vec![1, 2, 3]));

    let tag = id(70);
    let list = state.post_lists.get_mut(&FORUM).unwrap();
    list.query.tags = vec![tag];
    state.take_post(read(card(2, "Zwei", 50)));
    assert_eq!(shown(&state), (vec![9], vec![1, 3]));
    let mut tagged = card(2, "Zwei", 50);
    tagged["tag_ids"] = json!([tag]);
    state.take_post(read(tagged));
    assert_eq!(shown(&state), (vec![9], vec![2, 1, 3]));
}

/// The second page of a list whose order moved meanwhile repeats a post.
#[test]
fn a_post_that_moved_between_two_pages_is_listed_once() {
    let mut state = listing(Some("ts|id"));
    let page = PostPage {
        posts: vec![read(card(3, "Drei", 10)), read(card(5, "Fünf", 5))],
        ..PostPage::default()
    };
    state.take_posts(FORUM, 0, false, page.clone());
    assert_eq!(shown(&state), (vec![9], vec![1, 2, 3, 5]));
    // The answer for a sort that was changed since says nothing.
    state.post_lists.get_mut(&FORUM).unwrap().read = 1;
    state.take_posts(FORUM, 0, true, page);
    assert_eq!(shown(&state), (vec![9], vec![1, 2, 3, 5]));
}

#[test]
fn a_forum_counts_the_unread_replies_of_its_followed_posts() {
    let mut state = listing(None);
    let now = chrono::Utc::now();
    state.apply_read_states(vec![followed(1, 2, 5), followed(2, 3, 9)]);
    assert_eq!(state.channel_badge(FORUM, now).count, 5);
    assert_eq!(state.channel_badge(TEXT, now).count, 0);
    assert_eq!(state.server_badge(SERVER, now).count, 5);
    // The one being read counts no more.
    state.view = View {
        server: Some(SERVER),
        channel: Some(id(2)),
    };
    assert_eq!(state.channel_badge(FORUM, now).count, 2);

    let order: Vec<Uuid> = state.followed_posts().into_iter().map(|p| p.0).collect();
    assert_eq!(order, [id(2), id(1)], "the most recently active first");
}

/// Followed posts tell of new replies wherever the user is; the forum
/// itself only while it is open.
#[test]
fn the_topics_of_followed_posts_and_of_the_open_forum_are_subscribed() {
    let mut state = listing(None);
    let topics = |state: &State, channel: Uuid| {
        let all = state.desired_topics();
        all.contains(&Topic::channel(SERVER, channel))
    };
    state.view.server = Some(SERVER);
    assert!(topics(&state, TEXT) && !topics(&state, FORUM));
    state.view.channel = Some(FORUM);
    assert!(topics(&state, FORUM));

    state.view = View::default();
    assert!(!topics(&state, id(1)));
    state.apply_read_states(vec![followed(1, 0, 5)]);
    assert!(topics(&state, id(1)));
}

/// A post stands for its forum wherever a channel of the list is asked for.
#[test]
fn a_post_has_the_rights_and_settings_of_its_forum() {
    let mut state = listing(None);
    assert_eq!(state.listed_channel(id(1)), FORUM);
    assert_eq!(state.channel(id(1)).map(|c| c.id), Some(FORUM));
    assert_eq!(state.listed_channel(TEXT), TEXT);
    // Not on a page read here, but followed.
    assert_eq!(state.listed_channel(id(8)), id(8));
    state.apply_read_states(vec![followed(8, 1, 5)]);
    let place = state.post_place(id(8)).unwrap();
    assert_eq!((place.forum, place.title.as_str()), (FORUM, "Grüße"));
}

#[test]
fn a_server_that_is_left_takes_its_posts_along() {
    let mut state = listing(None);
    state.apply_read_states(vec![followed(1, 2, 5)]);
    state.channel_mut(id(1)).loaded = true;
    state.forget_server(SERVER);
    assert!(state.posts.is_empty() && state.post_lists.is_empty());
    assert!(state.read.is_empty() && state.messages(id(1)).is_none());
}

/// The rows of a forum itself and of its followed posts are kept, that of
/// any other post is not, and an unfollowed one takes the row it had along.
#[test]
fn only_followed_posts_have_an_unread_row() {
    let mut state = listing(None);
    let mut forum = followed(1, 0, 5);
    (forum.channel_id, forum.forum_id, forum.following) = (FORUM, None, false);
    let mut stranger = followed(2, 1, 5);
    stranger.following = false;
    state.apply_read_states(vec![forum, followed(1, 1, 5), stranger.clone()]);
    let kept = |state: &State| {
        let mut ids: Vec<u128> = state.read.keys().map(Uuid::as_u128).collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(kept(&state), [1, FORUM.as_u128()]);
    state.take_read_states(vec![stranger.clone()]);
    assert_eq!(kept(&state), [1, FORUM.as_u128()]);
    stranger.channel_id = id(1);
    state.apply_read_states(vec![stranger]);
    assert_eq!(kept(&state), [FORUM.as_u128()]);
}

/// The server's rule: a name another tag has is refused, whatever its case.
fn rename(names: &[&str], wanted: &[&str]) -> (Vec<String>, usize) {
    let mut tags: Vec<ForumTag> = (0u128..)
        .zip(names)
        .map(|(n, name)| ForumTag {
            id: id(n),
            name: (*name).to_owned(),
            emoji: None,
        })
        .collect();
    let update = tags.iter().zip(wanted).filter(|(tag, to)| tag.name != **to);
    let update = update.map(|(tag, to)| {
        let name = Some((*to).to_owned());
        (tag.id, ForumTagPatch { name, emoji: None })
    });
    let steps = renames_in_order(&tags, update.collect());
    for (tag, patch) in &steps {
        let name = patch.name.clone().unwrap();
        let taken = |t: &ForumTag| t.id != *tag && t.name.to_lowercase() == name.to_lowercase();
        assert!(!tags.iter().any(taken), "{name} is taken");
        assert!(name.chars().count() <= FORUM_TAG_NAME_MAX);
        tags.iter_mut().find(|t| t.id == *tag).unwrap().name = name;
    }
    (tags.into_iter().map(|t| t.name).collect(), steps.len())
}

#[test]
fn renamed_tags_take_a_name_once_it_is_free() {
    let check = |names: &[&str], wanted: &[&str], steps: usize| {
        let (named, taken) = rename(names, wanted);
        assert_eq!(
            (named, taken),
            (wanted.iter().map(|w| (*w).to_owned()).collect(), steps)
        );
    };
    check(&["A", "B"], &["B", "C"], 2);
    check(&["A", "B"], &["b", "a"], 3);
    check(&["A", "B", "C", "D"], &["B", "C", "A", "E"], 5);
    check(&["Ton"], &["TON"], 1);
}

/// A post the account does not follow has no unread row: what its forum's
/// row says of the content warning (GEL-264) holds for it.
#[test]
fn a_posts_previews_are_hidden_with_its_forum() {
    let mut state = State::default();
    let post = PostPlace {
        server: SERVER,
        forum: FORUM,
        title: "Regelfrage".into(),
    };
    state.mentioned_posts.insert(id(40), post);
    let row = |channel: Uuid, hidden: bool| -> ReadState {
        let mut row = followed(1, 0, 1);
        (row.channel_id, row.forum_id, row.title) = (channel, None, None);
        row.content_hidden = hidden;
        row
    };
    state.apply_read_states(vec![row(FORUM, true), row(TEXT, false)]);
    assert!(state.content_hidden(SERVER, id(40)));
    assert!(!state.content_hidden(SERVER, TEXT));
    // A channel with no row yet, of a server with something to confirm.
    assert!(state.content_hidden(SERVER, id(77)));
    state.apply_read_states(vec![row(FORUM, false), row(TEXT, false)]);
    assert!(!state.content_hidden(SERVER, id(40)));
    assert!(!state.content_hidden(SERVER, id(77)));
}
