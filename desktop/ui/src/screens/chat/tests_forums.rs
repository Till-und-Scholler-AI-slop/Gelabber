//! A forum's list of posts and an open post (GEL-272), against a stand-in
//! API that keeps the posts.

use std::sync::Arc;

use chrono::{Duration, Utc};
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::small_row::testing;
use super::tests_menu::open_group;
use crate::app::testkit::{
    ALLGEMEIN, EPOCH, FakeApi, HOME, LENA, Reply, click, click_last, click_role, focused_label,
    launcher, press_at, query, wait_for, wait_for_label, wait_for_path, wait_for_text,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::{painted, wait_for_painted};
use crate::screens::settings::prefs;
use crate::setup::Launcher;

type AnyHarness<'a> = egui_kittest::Harness<'a, Launcher>;
pub(crate) type Harness = egui_kittest::Harness<'static, Launcher>;

pub(crate) const HILFE: &str = "00000000-0000-4000-8000-0000000000c9";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const TROLL: &str = "00000000-0000-4000-8000-00000000007e";

const MICROPHONE: &str = "Mein Mikrofon knackt";
const CARDS: &str = "Wie viele Karten?";
const RULES: &str = "So fragst du richtig";
const BACK: &str = "Zurück zu hilfe";
const CLOSED: &str = "Dieser Beitrag ist geschlossen.";

pub(crate) fn tag_id(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000003{n:02}")
}

pub(crate) fn post_id(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000002{n:02}")
}

pub(crate) fn first_message(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000004{n:02}")
}

pub(crate) fn page_of(post: u8) -> String {
    format!("/s/{HOME}/c/{}", post_id(post))
}

/// Post `n`, last written in `hours` ago.
pub(crate) fn card(n: u8, title: &str, hours: i64) -> Value {
    let at = Utc::now() - Duration::hours(hours) - Duration::minutes(5);
    json!({
        "id": post_id(n), "server_id": HOME, "forum_id": HILFE, "title": title,
        "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
        "created_at": at - Duration::hours(i64::from(n)), "last_activity_at": at,
        "first_message_id": first_message(n), "excerpt": "Weiß jemand Rat?", "files": 0,
        "tag_ids": [], "reply_count": 0, "pinned": false, "closed": false,
        "following": false, "unread_count": 0,
    })
}

/// How far Lena has read `post`.
fn read_row(post: &Value) -> Value {
    json!({
        "channel_id": post["id"], "server_id": HOME, "forum_id": HILFE,
        "title": post["title"], "following": post["following"],
        "read_message_id": null, "read_at": null, "read_order": null,
        "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
        "unread_count": post["unread_count"], "mention_count": post["unread_count"],
        "suppress_everyone": false, "content_hidden": false,
    })
}

/// What the stand-in keeps of the forum `hilfe`.
pub(crate) struct Board {
    pub posts: Vec<Value>,
    pub forum: Value,
    pub permissions: Vec<&'static str>,
    /// Unread rows besides those of the followed posts.
    pub rows: Vec<Value>,
    /// `METHOD path` and body of every write.
    pub writes: Vec<(String, Value)>,
    /// Answered to a new post instead of taking it.
    pub refuse: Option<Reply>,
    /// The forum's content notice waits to be confirmed.
    pub unconfirmed: bool,
    /// This many members besides those the server has.
    pub crowd: u8,
    /// Taken by a test, uploads are not answered until it lets go.
    pub uploads: Arc<Mutex<()>>,
    /// Answers to other reads, by their path.
    pub reads: Vec<(String, Value)>,
}

impl Board {
    pub fn new(posts: Vec<Value>) -> Self {
        Self {
            posts,
            forum: json!({
                "id": HILFE, "server_id": HOME,
                "category_id": "00000000-0000-4000-8000-0000000000b1",
                "name": "hilfe", "kind": "forum", "created_at": "2026-01-01T00:00:00Z",
                "limited": false, "role_ids": [],
                "topic": "Fragen zu Spielen und Technik. **Eine Frage je Beitrag.**",
                "tags": [
                    {"id": tag_id(1), "name": "Technik", "emoji": "🎧"},
                    {"id": tag_id(2), "name": "Regeln", "emoji": null},
                ],
                "require_tag": false,
            }),
            permissions: vec![
                "view_channels",
                "send_messages",
                "send_files",
                "add_reactions",
            ],
            rows: Vec::new(),
            writes: Vec::new(),
            refuse: None,
            unconfirmed: false,
            crowd: 0,
            uploads: Arc::default(),
            reads: Vec::new(),
        }
    }

    pub fn allowed(mut self, permission: &'static str) -> Self {
        self.permissions.push(permission);
        self
    }

    fn post(&mut self, id: &str) -> Option<&mut Value> {
        self.posts.iter_mut().find(|p| p["id"] == id)
    }

    /// The first page, or what follows it when `before` is asked for.
    fn page(&self, asked: &str) -> Value {
        let part = |name: &str| {
            asked
                .split('&')
                .find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
                .map(|v| v.replace("%2C", ","))
        };
        let tags = part("tags");
        let mut posts: Vec<&Value> = self
            .posts
            .iter()
            .filter(|p| {
                tags.as_deref().is_none_or(|tags| {
                    let of = p["tag_ids"].as_array().unwrap();
                    of.iter().any(|t| tags.contains(t.as_str().unwrap()))
                })
            })
            .collect();
        let by = match part("sort").as_deref() {
            Some("newest") => "created_at",
            _ => "last_activity_at",
        };
        posts.sort_by_key(|p| std::cmp::Reverse(p[by].as_str().unwrap().to_owned()));
        let (pinned, posts): (Vec<&Value>, Vec<&Value>) =
            posts.into_iter().partition(|p| p["pinned"] == true);
        let after = part("before").map_or(0, |n| n.parse().unwrap());
        let page: Vec<&Value> = posts.iter().skip(after).take(30).copied().collect();
        let end = after + page.len();
        json!({
            "pinned": if after == 0 { pinned } else { Vec::new() },
            "posts": page,
            "next": (end < posts.len()).then(|| end.to_string()),
        })
    }

    fn unread(&self) -> Value {
        let followed = self.posts.iter().filter(|p| p["following"] == true);
        let rows = self.rows.iter().cloned();
        followed.map(read_row).chain(rows).collect()
    }

    fn messages(&mut self, id: &str) -> Value {
        let Some(post) = self.post(id) else {
            return json!({"messages": [], "has_more": false});
        };
        let first = json!({
            "id": post["first_message_id"], "channel_id": id, "author": post["author"],
            "content": post["excerpt"], "created_at": post["created_at"], "edited_at": null,
            "revision": 0, "created_order": 1,
            "attachments": post.get("media").cloned().unwrap_or(json!([])),
        });
        json!({"messages": [first], "has_more": false})
    }

    fn answer(&mut self, method: &str, path: &str, body: &str) -> Option<Reply> {
        let sent = serde_json::from_str(body).unwrap_or(Value::Null);
        if method != "GET" {
            self.writes.push((format!("{method} {path}"), sent.clone()));
        }
        if path == "/users/me/blocks" {
            return Some(Reply::json(json!([{
                "id": TROLL, "name": "Troll", "avatar_url": null,
                "created_at": "2026-11-01T00:00:00Z",
            }])));
        }
        if path == "/messages/unread" {
            return Some(Reply::json(self.unread()));
        }
        if let Some(id) = path
            .strip_prefix("/channels/")
            .and_then(|p| p.strip_suffix("/read"))
            && method == "PUT"
        {
            let post = self.post(id)?;
            post["unread_count"] = json!(0);
            return Some(Reply::json(read_row(post)));
        }
        if let Some(reply) = self.manage(method, path, &sent) {
            return Some(reply);
        }
        if path == format!("/channels/{HILFE}/posts") {
            if method == "GET" {
                return Some(Reply::json(self.page(&query())));
            }
            if let Some(refused) = self.refuse.take() {
                return Some(refused);
            }
            let mut post = card(90, sent["title"].as_str().unwrap(), 0);
            post["excerpt"] = sent["content"].clone();
            post["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
            post["following"] = json!(true);
            self.posts.push(post.clone());
            return Some(Reply::status(201, post));
        }
        if let Some(rest) = path.strip_prefix("/posts/") {
            let (id, follow) = match rest.strip_suffix("/follow") {
                Some(id) => (id, true),
                None => (rest, false),
            };
            let Some(post) = self.post(id) else {
                return Some(Reply::error(404, "not_found"));
            };
            if follow {
                post["following"] = json!(method == "PUT");
                return Some(Reply::status(204, Value::Null));
            }
            if method == "DELETE" {
                self.posts.retain(|p| p["id"] != id);
                return Some(Reply::status(204, Value::Null));
            }
            for (field, value) in sent.as_object().into_iter().flatten() {
                post[field] = value.clone();
            }
            return Some(Reply::json(post.clone()));
        }
        if let Some(id) = path
            .strip_prefix("/channels/")
            .and_then(|p| p.strip_suffix("/messages"))
            && id != HILFE
            && method == "GET"
            && self.post(id).is_some()
        {
            return Some(Reply::json(self.messages(id)));
        }
        if method == "POST" && path == format!("/channels/{HILFE}/attachments") {
            let id = first_message(80);
            return Some(Reply::json(json!({
                "id": id, "upload_url": format!("/upload/{id}"), "headers": {},
                "expires_in": 900,
                "attachment": {"id": id, "filename": sent["filename"],
                               "content_type": sent["content_type"], "size": sent["size"]},
            })));
        }
        if path.starts_with("/upload/") {
            return Some(Reply::json(Value::Null));
        }
        if path == format!("/servers/{HOME}/messages/search")
            || path == format!("/channels/{HILFE}/messages/search")
        {
            return Some(Reply::json(json!({
                "messages": [{
                    "id": first_message(50), "channel_id": post_id(2),
                    "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
                    "content": "Bei mir knackt nichts", "created_at": "2026-12-01T10:00:00Z",
                    "edited_at": null, "revision": 0, "created_order": 1,
                }],
                "has_more": false, "total": 1, "matched": ["knackt"],
                "posts": [self.posts[0]],
                "places": {post_id(2): {"forum_id": HILFE, "title": CARDS}},
            })));
        }
        let mut reads = self.reads.iter();
        if method == "GET"
            && let Some((_, answer)) = reads.find(|(read, _)| read == path)
        {
            return Some(Reply::json(answer.clone()));
        }
        let mut reply = workspace(method, path)?;
        let server = match path {
            "/servers" => &mut reply.body[0],
            _ => &mut reply.body,
        };
        if server.get("permissions").is_some() {
            server["role"] = json!("member");
            server["permissions"] = json!(self.permissions);
        }
        if let Some(members) = server.get_mut("members").and_then(Value::as_array_mut) {
            for n in 0..self.crowd {
                let mut member = members[0].clone();
                member["user_id"] = json!(format!("00000000-0000-4000-8000-0000000010{n:02}"));
                member["name"] = json!(format!("Person {n}"));
                member["username"] = json!(format!("person{n}"));
                member["role"] = json!("member");
                members.push(member);
            }
        }
        if let Some(channels) = server.get_mut("channels") {
            let channels = channels.as_array_mut().unwrap();
            for channel in channels.iter_mut() {
                channel["topic"] = Value::Null;
            }
            channels.extend(Some(self.forum.clone()).filter(|f| !f.is_null()));
            if self.unconfirmed {
                server["channel_notices"] = json!([HILFE]);
            }
        }
        Some(reply)
    }

    /// The forum and its tags, as those who manage channels change them.
    fn manage(&mut self, method: &str, path: &str, sent: &Value) -> Option<Reply> {
        if method == "POST" && path == format!("/servers/{HOME}/channels") {
            for field in ["name", "kind"] {
                self.forum[field] = sent[field].clone();
            }
            return Some(Reply::json(self.forum.clone()));
        }
        if method == "PATCH" && path == format!("/channels/{HILFE}") {
            for (field, value) in sent.as_object()? {
                self.forum[field] = value.clone();
            }
            return Some(Reply::json(self.forum.clone()));
        }
        let tags = self.forum["tags"].as_array_mut()?;
        if method == "POST" && path == format!("/channels/{HILFE}/tags") {
            let mut tag = sent.clone();
            tag["id"] = json!(tag_id(10 + tags.len() as u8));
            tags.push(tag.clone());
            return Some(Reply::status(201, tag));
        }
        let id = path.strip_prefix("/forum-tags/")?;
        if method == "DELETE" {
            tags.retain(|tag| tag["id"] != id);
            return Some(Reply::status(204, Value::Null));
        }
        let name = sent["name"].as_str().map(str::to_lowercase);
        let same = |tag: &Value| tag["name"].as_str().map(str::to_lowercase) == name;
        if name.is_some() && tags.iter().any(|tag| tag["id"] != id && same(tag)) {
            let taken = json!({"error": "validation", "fields": {"name": "taken"}});
            return Some(Reply::status(422, taken));
        }
        let tag = tags.iter_mut().find(|tag| tag["id"] == id)?;
        for (field, value) in sent.as_object()? {
            tag[field] = value.clone();
        }
        Some(Reply::json(tag.clone()))
    }

    /// The app at `path`.
    pub fn open(self, path: &str) -> (Arc<Mutex<Self>>, FakeApi, Harness) {
        let uploads = self.uploads.clone();
        let board = Arc::new(Mutex::new(self));
        let answers = board.clone();
        let api = FakeApi::with_gateway(true, move |method, path, body| {
            if path.starts_with("/upload/") {
                drop(uploads.lock());
            }
            answers.lock().answer(method, path, body)
        });
        let harness = launcher(&api, path);
        (board, api, harness)
    }

    /// The app at the forum, with what its page starts with.
    pub fn open_forum(self, shown: &str) -> (Arc<Mutex<Self>>, FakeApi, Harness) {
        let (board, api, mut harness) = self.open(&format!("/s/{HOME}/c/{HILFE}"));
        wait_for_label(&mut harness, shown);
        wait_until_idle(&mut harness);
        (board, api, harness)
    }
}

/// The write `METHOD path`, once.
pub(crate) fn wrote(board: &Mutex<Board>, line: &str) -> Option<Value> {
    let board = board.lock();
    let mut found = board.writes.iter().filter(|(l, _)| l == line);
    let body = found.next().map(|(_, body)| body.clone());
    assert!(found.next().is_none(), "{line} went twice");
    body
}

fn patch(board: &Mutex<Board>, post: u8) -> Option<Value> {
    wrote(board, &format!("PATCH /posts/{}", post_id(post)))
}

/// Three posts, one of them pinned and one closed; Lena follows "Mikrofon".
pub(crate) fn three() -> Board {
    let mut microphone = card(1, MICROPHONE, 2);
    microphone["tag_ids"] = json!([tag_id(1)]);
    microphone["reply_count"] = json!(3);
    microphone["following"] = json!(true);
    microphone["unread_count"] = json!(2);
    let mut cards = card(2, CARDS, 30);
    cards["tag_ids"] = json!([tag_id(2)]);
    cards["closed"] = json!(true);
    cards["reply_count"] = json!(1000);
    let mut rules = card(3, RULES, 200);
    rules["pinned"] = json!(true);
    Board::new(vec![microphone, cards, rules])
}

/// The titles of the cards, from the top.
fn titles(harness: &AnyHarness<'_>) -> Vec<String> {
    let of_card = |n: &egui_kittest::Node| {
        let facts = n.accesskit_node().description();
        facts.is_some_and(|facts| facts.contains("Antwort"))
    };
    let mut cards: Vec<_> = harness
        .query_all_by_role(Role::Link)
        .filter(of_card)
        .map(|n| (n.rect().top(), n.accesskit_node().label().unwrap()))
        .collect();
    cards.sort_by(|a, b| a.0.total_cmp(&b.0));
    cards.into_iter().map(|(_, title)| title).collect()
}

/// What a card says besides its title.
pub(crate) fn facts(harness: &Harness, title: &str) -> String {
    let card = harness.get_by_role_and_label(Role::Link, title);
    card.accesskit_node().description().unwrap_or_default()
}

fn changed(api: &FakeApi, post: u8, gone: bool) {
    let mut frame = json!({"op": "po", "s": HOME, "c": HILFE, "p": post_id(post)});
    if gone {
        frame["x"] = json!(true);
    }
    api.gateway.push(frame);
}

/// The menu under the open post's title: the large one, else the header's.
pub(super) fn open_menu(harness: &mut Harness) -> Vec<String> {
    let chat = super::chat_state(&harness.ctx);
    let (post, _) = chat.lock().shown.expect("a page");
    let large = harness.ctx.read_response(super::pane::post_title_id(post));
    let name = large.or_else(|| harness.ctx.read_response(super::header::name_id(post)));
    let at = name.expect("the title").rect.center();
    press_at(harness, at);
    wait_for_label(harness, "Link kopieren");
    let entries = harness.query_all_by_role(Role::MenuItem);
    entries.filter_map(|n| n.accesskit_node().label()).collect()
}

#[test]
fn the_cards_say_what_their_posts_are_and_pinned_ones_come_first() {
    let _config = TempConfig::new("forum-cards");
    let (_board, _api, harness) = three().open_forum(MICROPHONE);
    assert_eq!(titles(&harness), [RULES, MICROPHONE, CARDS]);
    // By the calendar: 8 or 9 days, depending on the time of day.
    let active = Utc::now() - Duration::hours(200) - Duration::minutes(5);
    let age = super::time::format_from_now(active, Utc::now());
    assert_eq!(
        facts(&harness, RULES),
        format!("Angepinnt, Jonas, 0 Antworten, {age}")
    );
    assert_eq!(
        facts(&harness, MICROPHONE),
        "2 ungelesene Antworten, Jonas, 3 Antworten, vor 2 Stunden, 🎧 Technik"
    );
    let closed = facts(&harness, CARDS);
    assert!(closed.starts_with("Geschlossen, Jonas, 999+ Antworten, "));
    assert!(closed.ends_with(", Regeln"), "{closed}");
}

#[test]
fn the_order_and_the_tags_are_chosen_over_the_cards() {
    let _config = TempConfig::new("forum-order");
    let mut board = three();
    // Written later than "Mikrofon", and quiet since.
    board.posts[1]["created_at"] = json!(Utc::now());
    let (_board, api, mut harness) = board.open_forum(MICROPHONE);
    click(&mut harness, "Sortieren: Letzte Aktivität");
    wait_for_label(&mut harness, "Neueste");
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::MenuItemRadio, "Neueste");
    wait_for(&mut harness, "the new order", |h| {
        titles(h) == [RULES, CARDS, MICROPHONE]
    });
    assert!(prefs::get(&harness.ctx).newest_posts_first);

    click_role(&mut harness, Role::Button, "🎧 Technik");
    wait_for(&mut harness, "the posts with the tag", |h| {
        titles(h) == [MICROPHONE]
    });
    // Any of the chosen tags.
    click_role(&mut harness, Role::Button, "Regeln");
    wait_for(&mut harness, "the posts with either tag", |h| {
        titles(h) == [CARDS, MICROPHONE]
    });
    let asked = format!(
        "GET /api/channels/{HILFE}/posts?sort=newest&tags={}%2C{}&limit=30",
        tag_id(1),
        tag_id(2)
    );
    assert!(api.asked(&asked));
}

#[test]
fn no_post_with_the_chosen_tag_says_so() {
    let _config = TempConfig::new("forum-none-tagged");
    let mut board = three();
    board.posts.remove(0);
    let (_board, _api, mut harness) = board.open_forum(CARDS);
    click_role(&mut harness, Role::Button, "🎧 Technik");
    wait_for_label(&mut harness, "Keine Beiträge mit diesen Tags");
    // The way back stays.
    click_role(&mut harness, Role::Button, "🎧 Technik");
    wait_for_label(&mut harness, CARDS);
}

#[test]
fn an_empty_forum_shows_its_guideline_and_offers_the_first_post() {
    let _config = TempConfig::new("forum-empty");
    let (_board, _api, mut harness) = Board::new(Vec::new()).open_forum("Noch keine Beiträge");
    harness.get_by_label("Leitfaden");
    click(&mut harness, "Neuer Beitrag");
    wait_for_label(&mut harness, "Veröffentlichen");
}

/// Files go into a post, not into the list: nothing there takes them.
#[test]
fn files_over_the_list_outline_nothing() {
    let _config = TempConfig::new("forum-drop");
    let outlined = |harness: &mut Harness| {
        let dashes = |h: &Harness| {
            let shapes = h.output().shapes.iter();
            let line = |s: &&egui::epaint::ClippedShape| match &s.shape {
                egui::Shape::Vec(parts) => {
                    parts
                        .iter()
                        .all(|p| matches!(p, egui::Shape::LineSegment { .. }))
                        && parts.len() > 20
                }
                egui::Shape::LineSegment { .. } => true,
                _ => false,
            };
            shapes.filter(line).count()
        };
        let before = dashes(harness);
        harness.input_mut().hovered_files.push(egui::HoveredFile {
            path: Some("liste.txt".into()),
            mime: String::new(),
        });
        harness.run_steps(2);
        dashes(harness) > before
    };
    let (_board, _api, mut harness) = three().open_forum(MICROPHONE);
    assert!(!outlined(&mut harness));
    drop(harness);
    let (_board, _api, mut harness) = three().open(&page_of(1));
    wait_for_label(&mut harness, BACK);
    wait_until_idle(&mut harness);
    assert!(outlined(&mut harness));
}

#[test]
fn further_posts_load_at_the_end() {
    let _config = TempConfig::new("forum-more");
    let posts = (1..=32).map(|n| card(n, &format!("Frage {n}"), i64::from(n)));
    let (_board, _api, mut harness) = Board::new(posts.collect()).open_forum("Frage 1");
    assert_eq!(titles(&harness).len(), 30);
    // The focus brings it into view.
    harness.get_by_label("Weitere Beiträge laden").focus();
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the rest", |h| titles(h).len() == 32);
    assert!(harness.query_by_label("Weitere Beiträge laden").is_none());
}

/// Another member's changes show without a word from the reader.
#[test]
fn a_new_reply_moves_its_post_up_and_a_deleted_post_goes() {
    let _config = TempConfig::new("forum-live");
    let mut board = three();
    board.posts.push(card(4, "Alt", 300));
    let (board, api, mut harness) = board.open_forum("Alt");
    {
        let mut board = board.lock();
        let post = board.post(&post_id(4)).unwrap();
        post["last_activity_at"] = json!(Utc::now());
        post["reply_count"] = json!(1);
    }
    changed(&api, 4, false);
    wait_for(&mut harness, "the post at the top", |h| {
        titles(h) == [RULES, "Alt", MICROPHONE, CARDS]
    });
    assert_eq!(facts(&harness, "Alt"), "Jonas, 1 Antwort, in dieser Minute");

    changed(&api, 1, true);
    wait_for(&mut harness, "the post to go", |h| {
        titles(h) == [RULES, "Alt", CARDS]
    });
}

#[test]
fn a_post_by_someone_blocked_keeps_its_text_to_itself() {
    let _config = TempConfig::new("forum-blocked");
    let mut board = three();
    board.posts[0]["author"] = json!({"id": TROLL, "name": "Troll", "avatar_url": null});
    board.posts[0]["excerpt"] = json!("Etwas Gemeines");
    board.posts.truncate(1);
    let (_board, _api, harness) = board.open_forum(MICROPHONE);
    assert!(painted(&harness, "Beitrag einer blockierten Person"));
    assert!(!painted(&harness, "Etwas Gemeines"));
}

#[test]
fn who_may_not_write_reads_why_and_cannot_post() {
    let _config = TempConfig::new("forum-read-only");
    let mut board = three();
    board.permissions = vec!["view_channels"];
    let (_board, _api, harness) = board.open_forum(MICROPHONE);
    let button = harness.get_by_label("Neuer Beitrag");
    assert!(button.accesskit_node().is_disabled());
    harness.get_by_label("Du kannst hier nicht schreiben.");
}

/// Only followed posts count, and on the forum, which has no messages
/// itself; a post is no row of its own.
#[test]
fn the_forums_row_counts_the_unread_replies_of_followed_posts() {
    let _config = TempConfig::new("forum-row");
    let mut board = three();
    // Not followed.
    board.posts[1]["unread_count"] = json!(7);
    let (_board, _api, mut harness) = board.open(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "hilfe, 2 ungelesene Benachrichtigungen");
    assert!(harness.query_by_label_contains(MICROPHONE).is_none());
    assert!(!painted(&harness, "@ 2"), "replies are no mentions");

    click(&mut harness, "hilfe, 2 ungelesene Benachrichtigungen");
    wait_for_label(&mut harness, MICROPHONE);
    click_role(&mut harness, Role::Link, MICROPHONE);
    wait_for_path(&mut harness, &page_of(1));
    // Read, the post counts no more.
    wait_for(&mut harness, "the plain row", |h| {
        h.query_by_role_and_label(Role::Link, "hilfe").is_some()
    });
}

#[test]
fn a_post_opens_as_a_chat_and_leads_back_to_its_forum() {
    let _config = TempConfig::new("post-open");
    let (_board, _api, mut harness) = three().open_forum(MICROPHONE);
    click_role(&mut harness, Role::Link, MICROPHONE);
    wait_for_path(&mut harness, &page_of(1));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    harness.get_by_role_and_label(
        Role::MultilineTextInput,
        &format!("Nachricht an {MICROPHONE}"),
    );
    assert!(painted(&harness, "🎧 Technik"));
    click(&mut harness, BACK);
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{HILFE}"));
    wait_for_label(&mut harness, MICROPHONE);
}

#[test]
fn a_closed_post_takes_no_replies_until_a_moderator_opens_it() {
    let _config = TempConfig::new("post-closed");
    let (_board, _api, mut harness) = three().open(&page_of(2));
    wait_for_label(&mut harness, CLOSED);
    let fields = |h: &AnyHarness<'_>| h.query_all_by_role(Role::MultilineTextInput).count();
    assert_eq!(fields(&harness), 0);
    assert!(harness.query_by_label("Wieder öffnen").is_none());

    let (board, _api, mut harness) = three().allowed("manage_messages").open(&page_of(2));
    wait_for_label(&mut harness, CLOSED);
    click(&mut harness, "Wieder öffnen");
    wait_for(&mut harness, "the composer", |h| {
        h.query_by_label(CLOSED).is_none() && fields(h) == 1
    });
    assert_eq!(patch(&board, 2), Some(json!({"closed": false})));
}

/// Closed, a post takes no replies; what is there can still be changed.
#[test]
fn an_own_message_of_a_closed_post_can_be_edited() {
    let _config = TempConfig::new("post-closed-edit");
    let mut board = three();
    board.posts[1]["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
    let (_board, _api, mut harness) = board.open(&page_of(2));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    harness.get_by_label("Weiß jemand Rat?").click_secondary();
    wait_for_label(&mut harness, "Nachricht bearbeiten");
    harness.get_by_role_and_label(Role::MenuItem, "Löschen");
    assert!(harness.query_by_label("Antworten").is_none());
}

#[test]
fn a_posts_menu_offers_what_the_reader_may_do() {
    let _config = TempConfig::new("post-menu");
    let common = ["Als gelesen markieren", "Folgen", "Link kopieren"];
    let offered = |mut board: Board, own: bool| {
        if own {
            board.posts[1]["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
        }
        board.posts[1]["closed"] = json!(false);
        let (_board, _api, mut harness) = board.open(&page_of(2));
        wait_for_label(&mut harness, "Weiß jemand Rat?");
        let entries = open_menu(&mut harness);
        assert_eq!(entries[..3], common);
        entries[3..].to_vec()
    };
    assert_eq!(offered(three(), false), Vec::<String>::new());
    assert_eq!(offered(three(), true), ["Titel ändern", "Tags ändern"]);
    assert_eq!(
        offered(three().allowed("pin_messages"), false),
        ["Beitrag anpinnen"]
    );
    assert_eq!(
        offered(three().allowed("manage_messages"), false),
        [
            "Tags ändern",
            "Beitrag anpinnen",
            "Beitrag schließen",
            "Beitrag löschen"
        ]
    );
}

#[test]
fn a_posts_title_and_tags_are_changed_in_their_dialogs() {
    let _config = TempConfig::new("post-edit");
    let mut board = three();
    board.posts[0]["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
    let (board, _api, mut harness) = board.open(&page_of(1));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    open_menu(&mut harness);
    click(&mut harness, "Titel ändern");
    wait_for_label(&mut harness, "Speichern");
    let title = harness.get_by_role_and_label(Role::TextInput, "Titel");
    assert_eq!(title.accesskit_node().value().as_deref(), Some(MICROPHONE));
    title.focus();
    harness.key_press(egui::Key::End);
    harness.event(egui::Event::Text(" sehr".into()));
    harness.step();
    harness.key_press(egui::Key::Enter);
    let longer = format!("{MICROPHONE} sehr");
    wait_for(&mut harness, "the dialog to close", |h| {
        h.query_by_label("Speichern").is_none()
    });
    assert_eq!(patch(&board, 1), Some(json!({"title": longer})));
    // The header may have been drawn before the answer that closed it.
    wait_for_painted(&mut harness, &longer);

    board.lock().writes.clear();
    open_menu(&mut harness);
    click(&mut harness, "Tags ändern");
    wait_for_label(&mut harness, "Speichern");
    click(&mut harness, "Regeln");
    click(&mut harness, "Speichern");
    wait_for(&mut harness, "the dialog to close", |h| {
        h.query_by_label("Speichern").is_none()
    });
    let tags = json!({"tag_ids": [tag_id(1), tag_id(2)]});
    assert_eq!(patch(&board, 1), Some(tags));
}

#[test]
fn a_post_is_followed_and_left_from_its_menu() {
    let _config = TempConfig::new("post-follow");
    let (board, _api, mut harness) = three().open(&page_of(1));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    open_menu(&mut harness);
    click(&mut harness, "Nicht mehr folgen");
    let line = format!("/posts/{}/follow", post_id(1));
    wait_for(&mut harness, "the post left", |_| {
        wrote(&board, &format!("DELETE {line}")).is_some()
    });
    wait_until_idle(&mut harness);
    open_menu(&mut harness);
    click(&mut harness, "Folgen");
    wait_for(&mut harness, "the post followed", |_| {
        wrote(&board, &format!("PUT {line}")).is_some()
    });
}

#[test]
fn a_moderator_deletes_a_post_after_a_question() {
    let _config = TempConfig::new("post-delete");
    let (board, _api, mut harness) = three().allowed("manage_messages").open(&page_of(1));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    open_menu(&mut harness);
    click(&mut harness, "Beitrag löschen");
    wait_for_label(&mut harness, "Beitrag löschen?");
    assert_eq!(board.lock().posts.len(), 3);
    click_last(&mut harness, Role::Button, "Beitrag löschen");
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{HILFE}"));
    wait_for(&mut harness, "the other posts", |h| {
        titles(h) == [RULES, CARDS]
    });
}

#[test]
fn a_post_deleted_by_someone_else_leads_to_its_forum() {
    let _config = TempConfig::new("post-gone");
    let (board, api, mut harness) = three().open(&page_of(1));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    wait_until_idle(&mut harness);
    board.lock().posts.remove(0);
    changed(&api, 1, true);
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{HILFE}"));
    wait_for_label(
        &mut harness,
        &format!("Der Beitrag „{MICROPHONE}“ wurde gelöscht."),
    );
}

/// Titles first, then the messages, each under its forum and post.
#[test]
fn a_search_finds_posts_by_title_and_messages_in_them() {
    let _config = TempConfig::new("forum-search");
    let (_board, api, mut harness) = three().open_forum(MICROPHONE);
    click(&mut harness, "Nachschlagen");
    wait_for(&mut harness, "the field with the keyboard", |h| {
        focused_label(h).as_deref() == Some("Suchen")
    });
    harness.event(egui::Event::Text("knackt".into()));
    let hit = format!("Zur Nachricht von Jonas in hilfe › {CARDS}: Bei mir knackt nichts");
    wait_for_label(&mut harness, &hit);
    let title = harness
        .get_by_role_and_label(Role::Button, MICROPHONE)
        .rect();
    assert!(title.bottom() <= harness.get_by_label(&hit).rect().top());
    click(&mut harness, "Bereich: Dieser Server");
    wait_for_label(&mut harness, "Dieses Forum");
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::MenuItemRadio, "Dieses Forum");
    let here = format!("GET /api/channels/{HILFE}/messages/search?q=knackt");
    wait_for(&mut harness, "the search in the forum", |_| {
        api.asked_starting(&here)
    });
    wait_for_label(&mut harness, &hit);

    testing::press(&mut harness, &hit);
    wait_for_path(&mut harness, &page_of(2));
}

/// A followed post is found by its title, beside its forum's name.
#[test]
fn the_quick_switcher_opens_a_followed_post() {
    let _config = TempConfig::new("forum-switcher");
    let (_board, _api, mut harness) = three().open(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "hilfe, 2 ungelesene Benachrichtigungen");
    wait_until_idle(&mut harness);
    crate::screens::shell::overlays::open_switcher(&harness.ctx.clone());
    let field = gelabber_i18n::shell::switcher_placeholder();
    wait_for_label(&mut harness, field);
    harness.get_by_label(field).focus();
    harness.run_steps(2);
    harness.event(egui::Event::Text("mikrofon knackt".into()));
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    wait_for_path(&mut harness, &page_of(1));
}

/// A post can be closed or in a forum the reader does not write in, and its
/// unread row says neither.
#[test]
fn a_message_is_not_forwarded_to_a_followed_post() {
    let _config = TempConfig::new("forum-forward");
    let (_board, _api, mut harness) = three().open(&page_of(1));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    wait_until_idle(&mut harness);
    harness.get_by_label("Weiß jemand Rat?").click_secondary();
    wait_for_label(&mut harness, "Weiterleiten");
    click_role(&mut harness, Role::MenuItem, "Weiterleiten");
    wait_for(&mut harness, "the conversations", |h| {
        h.query_by_role_and_label(Role::ListBoxOption, "#allgemein")
            .is_some()
    });
    let options = harness.query_all_by_role(Role::ListBoxOption);
    let names: Vec<String> = options.filter_map(|n| n.accesskit_node().label()).collect();
    assert!(!names.iter().any(|n| n.contains(MICROPHONE)), "{names:?}");
}

/// Marked unread, a post would count for its followers alone.
#[test]
fn only_a_followed_post_is_marked_unread() {
    let _config = TempConfig::new("forum-mark-unread");
    for (post, offered) in [(1, true), (3, false)] {
        let (_board, _api, mut harness) = three().open(&page_of(post));
        wait_for_label(&mut harness, "Weiß jemand Rat?");
        wait_until_idle(&mut harness);
        harness.get_by_label("Weiß jemand Rat?").click_secondary();
        if offered {
            open_group(&mut harness, "Mehr", "Als ungelesen markieren");
        } else {
            // Alone it needs no "Mehr".
            wait_for_label(&mut harness, "Melden");
            assert!(harness.query_by_label("Mehr").is_none());
            assert!(harness.query_by_label("Als ungelesen markieren").is_none());
        }
    }
}

/// No card of the overview stands for a forum: its row in the sidebar does.
#[test]
fn unread_replies_keep_the_overview_from_saying_that_everything_was_read() {
    let _config = TempConfig::new("forum-overview");
    let read = "Alles gelesen";
    for (unread, all_read) in [(2, false), (0, true)] {
        let mut board = three();
        board.posts[0]["unread_count"] = json!(unread);
        let mut row = read_row(&board.posts[0]);
        for (field, value) in [
            ("channel_id", json!(ALLGEMEIN)),
            ("unread_count", json!(0)),
            ("mention_count", json!(0)),
        ] {
            row[field] = value;
        }
        let fields = row.as_object_mut().unwrap();
        fields.retain(|field, _| !["forum_id", "title", "following"].contains(&field.as_str()));
        board.rows.push(row);
        let (_board, _api, mut harness) = board.open(&format!("/s/{HOME}"));
        let forum = match unread {
            0 => "hilfe".to_owned(),
            n => format!("hilfe, {n} ungelesene Benachrichtigungen"),
        };
        wait_for_label(&mut harness, &forum);
        wait_until_idle(&mut harness);
        assert_eq!(painted(&harness, read), all_read, "{unread} unread");
    }
}

/// The hit of the post that is open: the search makes way for it.
#[test]
fn a_search_hit_of_the_open_post_closes_the_search() {
    let _config = TempConfig::new("post-search");
    let (_board, _api, mut harness) = three().open(&page_of(1));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    wait_until_idle(&mut harness);
    click(&mut harness, "Nachschlagen");
    wait_for(&mut harness, "the field with the keyboard", |h| {
        focused_label(h).as_deref() == Some("Suchen")
    });
    harness.event(egui::Event::Text("knackt".into()));
    let hits = |h: &AnyHarness<'_>| {
        let named = h.query_all_by_role_and_label(Role::Button, MICROPHONE);
        named.map(|n| n.rect()).collect::<Vec<_>>()
    };
    // Beside the post's own title.
    wait_for(&mut harness, "the post among the hits", |h| {
        hits(h).len() == 2
    });
    wait_until_idle(&mut harness);
    let found = hits(&harness);
    let found = found.iter().max_by(|a, b| a.left().total_cmp(&b.left()));
    press_at(&mut harness, found.expect("the hit").center());
    wait_for(&mut harness, "the search to close", |h| {
        h.query_by_label("Suchen").is_none()
    });
    assert!(harness.query_by_label("Weiß jemand Rat?").is_some());
}

/// The forum goes while one of its posts is open: deleted, or no longer
/// visible to the reader.
fn forum_goes(config: &str, event: Value) {
    let _config = TempConfig::new(config);
    let (board, api, mut harness) = three().open(&page_of(1));
    wait_for_label(&mut harness, "Weiß jemand Rat?");
    wait_until_idle(&mut harness);
    {
        let mut board = board.lock();
        board.forum = Value::Null;
        board.posts.clear();
    }
    api.gateway
        .push(json!({"op": "e", "t": "e", "s": HOME, "n": 1, "ep": EPOCH, "d": event}));
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_until_idle(&mut harness);
}

#[test]
fn an_open_post_whose_forum_is_deleted_leads_to_the_first_channel() {
    forum_goes("forum-gone", json!({"k": "a", "channel_deleted": HILFE}));
}

#[test]
fn an_open_post_whose_forum_is_hidden_leads_to_the_first_channel() {
    forum_goes("forum-hidden", json!({"k": "a"}));
}

#[test]
fn a_post_of_another_server_leads_to_the_first_channel() {
    let _config = TempConfig::new("post-elsewhere");
    let mut board = three();
    board.posts[0]["server_id"] = json!(first_message(99));
    let (_board, _api, mut harness) = board.open(&page_of(1));
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
}

/// Before the forum's content notice (GEL-264) is confirmed, what names a
/// post elsewhere names its forum alone; confirmed, the title is there.
#[test]
fn a_post_is_named_elsewhere_only_after_its_forums_notice() {
    let _config = TempConfig::new("post-notice");
    let mut board = three();
    board.forum["content_warning"] = json!("spoiler");
    board.unconfirmed = true;
    let message = |n: u8, channel: &str, more: Value| {
        let mut message = json!({
            "id": first_message(n), "channel_id": channel,
            "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
            "content": "Hallo Lena", "created_at": "2026-12-01T10:00:00Z", "edited_at": null,
            "revision": 0, "created_order": n,
        });
        for (field, value) in more.as_object().unwrap() {
            message[field] = value.clone();
        }
        message
    };
    let post = post_id(1);
    let origin = json!({
        "server_id": HOME, "channel_id": post, "channel_name": MICROPHONE,
        "forum_name": "hilfe", "forum_id": HILFE, "message_id": first_message(1),
    });
    let forward = json!({"created_at": "2026-12-01T09:00:00Z", "origin": origin});
    let place = json!({
        "message": message(61, &post, json!({"mentions": [LENA]})),
        "server_id": HOME, "server_name": "Wohnzimmer", "channel_name": MICROPHONE,
        "channel_kind": "post", "forum_name": "hilfe", "forum_id": HILFE, "peer": null,
    });
    board.reads = vec![
        (
            format!("/channels/{ALLGEMEIN}/messages"),
            json!({
                "messages": [message(60, ALLGEMEIN, json!({"forward": forward}))],
                "has_more": false,
            }),
        ),
        (
            "/me/mentions".into(),
            json!({"mentions": [place], "has_more": false}),
        ),
        ("/me/bookmarks/marks".into(), json!({"marks": []})),
        (
            "/me/bookmarks".into(),
            json!({"bookmarks": [{
                "message_id": first_message(61), "remind_at": null, "due": false,
                "created_at": "2026-12-19T08:00:00Z", "saved": place,
            }]}),
        ),
        (
            "/me/scheduled".into(),
            json!({"max": 25, "messages": [{
                "id": first_message(62), "channel_id": post,
                "target": {"kind": "channel", "server_id": HOME, "server_name": "Wohnzimmer",
                           "channel_name": MICROPHONE, "forum_name": "hilfe", "forum_id": HILFE},
                "content": "Bis später", "attachments": [], "reply_to": null,
                "send_at": Utc::now() + Duration::days(2),
                "created_at": "2026-01-01T00:00:00Z", "failure": null,
            }]}),
        ),
    ];
    let (_board, api, mut harness) = board.open(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_painted(&mut harness, "Weitergeleitet, hilfe");
    wait_until_idle(&mut harness);
    api.gateway.push(json!({
        "op": "mp", "s": HOME, "c": HILFE, "t": MICROPHONE, "p": true,
        "d": message(63, &post, json!({"mentions": [LENA], "created_at": Utc::now()})),
    }));
    wait_for_painted(&mut harness, "Neue Nachricht");

    type Open = fn(&mut Harness);
    use crate::screens::shell::overlays::{self, InboxView};
    let places: [(&str, Open, &str); 5] = [
        (
            "the switcher",
            |h| overlays::open_switcher(&h.ctx.clone()),
            "hilfe",
        ),
        (
            "the mentions",
            |h| overlays::open_inbox(&h.ctx.clone(), InboxView::Mentions),
            "hilfe",
        ),
        (
            "the unread ones",
            |h| overlays::open_inbox(&h.ctx.clone(), InboxView::Unread { server: None }),
            "hilfe",
        ),
        (
            "the saved messages",
            |h| overlays::open_saved(&h.ctx.clone()),
            "hilfe",
        ),
        (
            "the scheduled messages",
            |h| overlays::open_scheduled(&h.ctx.clone()),
            "hilfe",
        ),
    ];
    let titled = |h: &Harness| {
        let labels = h
            .query_all(egui_kittest::kittest::By::new())
            .filter_map(|n| n.accesskit_node().label());
        painted(h, MICROPHONE) || labels.into_iter().any(|l| l.contains(MICROPHONE))
    };
    assert!(!titled(&harness), "the forwarded message and the popup");
    for (what, open, forum) in places {
        open(&mut harness);
        wait_for_painted(&mut harness, forum);
        wait_until_idle(&mut harness);
        assert!(!titled(&harness), "{what}");
        harness.key_press(egui::Key::Escape);
        wait_until_idle(&mut harness);
    }

    api.gateway.push(json!({"op": "ca", "s": HOME, "c": HILFE}));
    wait_for_painted(
        &mut harness,
        &format!("Weitergeleitet, hilfe › {MICROPHONE}"),
    );
    for (what, open, _) in places {
        open(&mut harness);
        let label = |h: &AnyHarness<'_>| {
            let mut nodes = h.query_all_by_label_contains(MICROPHONE);
            nodes.any(|n| n.accesskit_node().role() != Role::Unknown)
        };
        wait_for(&mut harness, what, |h| label(h));
        harness.key_press(egui::Key::Escape);
        wait_until_idle(&mut harness);
    }
}

/// `mp` says that the message names the account; nothing in it has to, here
/// a reply to it.
#[test]
fn a_reply_from_mp_pops_up_where_only_mentions_do() {
    let _config = TempConfig::new("post-mention");
    let mut board = three();
    let mut forum = read_row(&card(2, "", 1));
    forum["channel_id"] = json!(HILFE);
    forum.as_object_mut().unwrap().remove("forum_id");
    forum["level"] = json!("mentions");
    forum["suppress_everyone"] = json!(true);
    board.rows.push(forum);
    let (_board, api, mut harness) = board.open(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the socket", |_| {
        api.gateway.subscribed(HOME, Some(ALLGEMEIN))
    });
    wait_until_idle(&mut harness);
    api.gateway.push(json!({
        "op": "mp", "s": HOME, "c": HILFE, "t": CARDS, "p": true,
        "d": {
            "id": first_message(70), "channel_id": post_id(2),
            "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
            "content": "Sieben sind es", "created_at": Utc::now(), "edited_at": null,
            "revision": 1, "created_order": 1, "mentions": [LENA],
        },
    }));
    wait_for_text(&mut harness, "Sieben sind es");
}

/// The popup of a reply does not say that it names the account.
#[test]
fn a_reply_in_a_followed_post_pops_up_as_a_reply() {
    let _config = TempConfig::new("post-reply");
    let mut board = three();
    board.posts[0]["following"] = json!(true);
    let (_board, api, mut harness) = board.open(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the socket", |_| {
        api.gateway.subscribed(HOME, Some(ALLGEMEIN))
    });
    wait_until_idle(&mut harness);
    // The first after a quiet time comes as `mp` to who follows the post.
    api.gateway.push(json!({
        "op": "mp", "s": HOME, "c": HILFE, "t": MICROPHONE, "p": false,
        "d": {
            "id": first_message(71), "channel_id": post_id(1),
            "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
            "content": "Bei mir auch", "created_at": Utc::now(), "edited_at": null,
            "revision": 1, "created_order": 1, "mentions": [],
        },
    }));
    wait_for_text(&mut harness, "Bei mir auch");
    assert!(
        harness
            .query_all_by_label_contains("erwähnt")
            .next()
            .is_none()
    );
}
