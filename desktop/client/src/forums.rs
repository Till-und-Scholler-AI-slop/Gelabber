//! Forum channels and their posts (GEL-272): their shapes in the API, and
//! what the client holds of them. A post is a conversation of its own that
//! no server's channel list has; its rights and its notification level are
//! its forum's.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ApiError;
use crate::models::{
    Attachment, Author, Badge, Channel, ChannelKind, DroppedMention, Message, Timestamp,
};
use crate::store::{OutgoingFile, State};

/// Tags of one forum, at most.
pub const FORUM_TAGS_MAX: usize = 20;
/// Characters of a tag's name, at most.
pub const FORUM_TAG_NAME_MAX: usize = 32;
/// Characters of a post's title, at most.
pub const POST_TITLE_MAX: usize = 100;
/// How many announced messages [`State::announces`] remembers.
const ANNOUNCED_KEPT: usize = 64;
/// Posts of one page of a forum's list.
const POSTS_PAGE: u32 = 30;
/// Likewise of a media channel's grid.
const GALLERY_PAGE: u32 = 50;

/// A tag of a forum.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForumTag {
    pub id: Uuid,
    pub name: String,
    pub emoji: Option<String>,
}

/// `PATCH /api/forum-tags/{id}`; a blank emoji removes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ForumTagPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
}

/// What a forum's dialog changed of its tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumTagChanges {
    pub remove: Vec<Uuid>,
    pub update: Vec<(Uuid, ForumTagPatch)>,
    /// Name and emoji.
    pub create: Vec<(String, Option<String>)>,
}

impl ForumTagChanges {
    pub fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.update.is_empty() && self.create.is_empty()
    }
}

/// The changes in an order in which each name is free when its turn comes:
/// the server takes them one by one and refuses a name another tag has. Tags
/// that trade names go through a spare one.
pub(crate) fn renames_in_order(
    tags: &[ForumTag],
    mut left: Vec<(Uuid, ForumTagPatch)>,
) -> Vec<(Uuid, ForumTagPatch)> {
    let mut names: HashMap<Uuid, String> = tags
        .iter()
        .map(|tag| (tag.id, tag.name.to_lowercase()))
        .collect();
    let mut ordered = Vec::new();
    while !left.is_empty() {
        // Who still has the name that the change at `at` gives.
        let holder = |at: usize| {
            let (tag, patch) = &left[at];
            let wanted = patch.name.as_ref()?.to_lowercase();
            left.iter().position(|(other, patch)| {
                other != tag && patch.name.is_some() && names.get(other) == Some(&wanted)
            })
        };
        let free = (0..left.len()).find(|at| holder(*at).is_none());
        let next = match (free, holder(0)) {
            (None, Some(at)) => {
                let tag = left[at].0;
                let spare = ForumTagPatch {
                    name: Some(tag.simple().to_string()),
                    emoji: None,
                };
                (tag, spare)
            }
            (at, _) => left.remove(at.unwrap_or_default()),
        };
        if let Some(name) = &next.1.name {
            names.insert(next.0, name.to_lowercase());
        }
        ordered.push(next);
    }
    ordered
}

/// A post as a forum lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PostCard {
    pub id: Uuid,
    pub server_id: Uuid,
    pub forum_id: Uuid,
    pub title: String,
    pub author: Author,
    pub created_at: Timestamp,
    pub last_activity_at: Timestamp,
    /// `None` once the first message is deleted, and for a reader who may
    /// not read it.
    pub first_message_id: Option<Uuid>,
    /// The start of the first message, on one line.
    pub excerpt: Option<String>,
    /// How many files the first message has.
    pub files: u32,
    /// Those files, in a media channel only (GEL-276).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<Attachment>,
    pub tag_ids: Vec<Uuid>,
    /// 1000 stands for 1000 or more.
    pub reply_count: u32,
    pub pinned: bool,
    pub closed: bool,
    pub following: bool,
    /// 0 unless the account follows the post.
    pub unread_count: i64,
}

/// `GET /api/channels/{id}/posts`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct PostPage {
    /// On the first page only, and not in `posts`.
    #[serde(default)]
    pub pinned: Vec<PostCard>,
    pub posts: Vec<PostCard>,
    #[serde(default)]
    pub next: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PostSort {
    #[default]
    Activity,
    Newest,
}

impl PostSort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Activity => "activity",
            Self::Newest => "newest",
        }
    }
}

/// Which posts a list shows, and in what order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostQuery {
    pub sort: PostSort,
    /// Posts with any of these tags; every post without one.
    pub tags: Vec<Uuid>,
}

/// Where a post is in a list; smaller comes first.
type PostKey = Reverse<(Timestamp, Uuid)>;

impl PostQuery {
    fn shows(&self, card: &PostCard) -> bool {
        self.tags.is_empty() || self.tags.iter().any(|tag| card.tag_ids.contains(tag))
    }

    fn key(&self, card: &PostCard) -> PostKey {
        let at = match self.sort {
            PostSort::Activity => card.last_activity_at,
            PostSort::Newest => card.created_at,
        };
        Reverse((at, card.id))
    }
}

/// A new post; the same `nonce` creates it once, however often it is sent.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPost {
    pub forum: Uuid,
    pub title: String,
    pub tag_ids: Vec<Uuid>,
    pub content: String,
    pub files: Vec<OutgoingFile>,
    pub nonce: Uuid,
}

/// A new post on its way ([`crate::Client::create_post`]), held by the dialog
/// that waits for it. However the dialog goes, dropping this ends the uploads
/// and nothing is created; a request to create it that is out already is not
/// taken back.
#[must_use = "dropping it stops the post"]
pub struct Publication {
    /// Never sent: the task sees it go.
    pub(crate) _held: tokio::sync::oneshot::Sender<()>,
}

/// The op key of [`crate::Client::create_post`]: a post its dialog left
/// behind says nothing to the next one.
pub fn new_post_op(nonce: Uuid) -> String {
    format!("post_create:{nonce}")
}

/// The body of `POST /api/channels/{id}/posts`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PostBody {
    pub title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tag_ids: Vec<Uuid>,
    pub content: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attachment_ids: Vec<Uuid>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attachment_descriptions: BTreeMap<Uuid, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attachment_spoilers: BTreeMap<Uuid, bool>,
    pub nonce: Uuid,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CreatedPost {
    #[serde(flatten)]
    pub post: PostCard,
    #[serde(default)]
    pub dropped_mentions: Vec<DroppedMention>,
}

/// `PATCH /api/posts/{id}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PostPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag_ids: Option<Vec<Uuid>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
}

/// The post a search hit is in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HitPlace {
    pub forum_id: Uuid,
    pub title: String,
}

/// Where a post is and what it is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostPlace {
    pub server: Uuid,
    pub forum: Uuid,
    pub title: String,
}

/// The posts of a forum as far as they are read, by id
/// ([`State::posts`] holds the cards).
#[derive(Debug, Default)]
pub struct PostList {
    pub query: PostQuery,
    pub pinned: Vec<Uuid>,
    pub posts: Vec<Uuid>,
    /// Where the next page goes on; `None` at the end.
    pub next: Option<String>,
    /// The last post of the last page as it was read, where `next` goes on.
    end: Option<PostKey>,
    pub loaded: bool,
    pub loading: bool,
    pub loading_more: bool,
    pub error: Option<ApiError>,
    /// The number of the last read: the answer to an earlier one is dropped.
    pub(crate) read: u64,
}

impl PostList {
    pub fn is_empty(&self) -> bool {
        self.pinned.is_empty() && self.posts.is_empty()
    }

    fn drop_post(&mut self, post: Uuid) {
        self.pinned.retain(|id| *id != post);
        self.posts.retain(|id| *id != post);
    }
}

/// What the channel of a server's address holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holds {
    Messages,
    /// It is a forum.
    Posts,
    /// The server lists no such channel: it is a post, or nothing.
    MaybeReplies,
}

/// The op key of [`crate::Client::load_post`].
pub fn post_op(post: Uuid) -> String {
    format!("post:{post}")
}

impl State {
    /// What `channel` in the address of `server` holds, as far as the
    /// server's detail is loaded.
    pub(crate) fn holds(&self, server: Uuid, channel: Uuid) -> Holds {
        let Some(detail) = self.raw_detail(server) else {
            return Holds::Messages;
        };
        match detail.channels.iter().find(|c| c.id == channel) {
            Some(c) if c.kind.holds_posts() => Holds::Posts,
            // A v0.31 server has no posts (remove in v0.33).
            None if detail.forums => Holds::MaybeReplies,
            _ => Holds::Messages,
        }
    }

    /// Where the post `id` is, for places outside it: without its title
    /// while its forum's content notice is not confirmed, so that only the
    /// forum is named. `None` for what is no post this client has heard of.
    pub fn post_place(&self, id: Uuid) -> Option<PostPlace> {
        let mut place = self.stored_place(id)?;
        if self.content_hidden(place.server, place.forum) {
            place.title.clear();
        }
        Some(place)
    }

    fn stored_place(&self, id: Uuid) -> Option<PostPlace> {
        if let Some(card) = self.posts.get(&id) {
            return Some(PostPlace {
                server: card.server_id,
                forum: card.forum_id,
                title: card.title.clone(),
            });
        }
        let followed = self.read.get(&id).and_then(|row| {
            Some(PostPlace {
                server: row.server_id?,
                forum: row.forum_id?,
                title: row.title.clone().unwrap_or_default(),
            })
        });
        followed.or_else(|| self.mentioned_posts.get(&id).cloned())
    }

    /// The channel of the server's list that `id` belongs to: a post's
    /// forum, else `id` itself. Rights, the selected row and the
    /// notification level go by it.
    pub fn listed_channel(&self, id: Uuid) -> Uuid {
        self.stored_place(id).map_or(id, |place| place.forum)
    }

    /// The followed posts, the most recently active first.
    pub fn followed_posts(&self) -> Vec<(Uuid, PostPlace)> {
        let mut rows: Vec<_> = self
            .read
            .values()
            .filter(|row| row.forum_id.is_some())
            .collect();
        rows.sort_by_key(|row| Reverse((row.latest_order, row.channel_id)));
        rows.into_iter()
            .filter_map(|row| Some((row.channel_id, self.post_place(row.channel_id)?)))
            .collect()
    }

    /// Whether `id` is a post this client holds that the account does not
    /// follow.
    pub(crate) fn unfollowed(&self, id: Uuid) -> bool {
        !self.read.contains_key(&id) && self.posts.get(&id).is_some_and(|card| !card.following)
    }

    /// The unread row whose level and mute hold in `channel`: its own, for a
    /// post the account does not follow its forum's.
    pub fn notify_row(&self, channel: Uuid) -> Option<&crate::ReadState> {
        let row = self.read.get(&channel);
        row.or_else(|| self.read.get(&self.listed_channel(channel)))
    }

    /// Whether `id` is a post the account follows; one that was quiet for
    /// long has no unread row, only its card says so.
    pub fn follows(&self, id: Uuid) -> bool {
        let row = self.read.get(&id);
        row.is_some_and(|row| row.forum_id.is_some())
            || self.posts.get(&id).is_some_and(|card| card.following)
    }

    /// Whether `message` was not announced yet. A post's can come twice, as
    /// `mp` and from its topic.
    pub(crate) fn announces(&mut self, message: &Message) -> bool {
        let key = (message.id, message.revision);
        if self.announced.contains(&key) {
            return false;
        }
        self.announced.truncate(ANNOUNCED_KEPT - 1);
        self.announced.push_front(key);
        true
    }

    /// How many replies of a followed post are unread.
    pub fn post_unread(&self, post: Uuid) -> i64 {
        if self.view.channel == Some(post) {
            return 0;
        }
        let card = || self.posts.get(&post).map_or(0, |card| card.unread_count);
        self.read.get(&post).map_or_else(card, |r| r.unread_count)
    }

    /// The badges of the followed posts of `forum` together.
    pub(crate) fn posts_badge(&self, forum: Uuid, now: Timestamp) -> Badge {
        self.read
            .values()
            .filter(|row| row.forum_id == Some(forum))
            .fold(Badge::default(), |sum, row| {
                sum + row.badge(self.view.channel, now)
            })
    }

    /// The forum `id` in a loaded server's list.
    pub fn forum(&self, id: Uuid) -> Option<&Channel> {
        self.channel(id)
            .filter(|c| c.id == id && c.kind.holds_posts())
    }

    /// Whether `forum` is a media channel, which lists only posts that still
    /// have a file.
    fn gallery(&self, forum: Uuid) -> bool {
        self.forum(forum)
            .is_some_and(|c| c.kind == ChannelKind::Media)
    }

    /// How many posts of `forum` one page has.
    pub(crate) fn posts_page(&self, forum: Uuid) -> u32 {
        if self.gallery(forum) {
            GALLERY_PAGE
        } else {
            POSTS_PAGE
        }
    }

    /// What `card` is called: its title, or whose it is where a media
    /// channel's has none.
    pub fn post_title(&self, card: &PostCard) -> String {
        if !card.title.is_empty() {
            return card.title.clone();
        }
        let author = &card.author;
        let server = Some(card.server_id);
        let shown = self.shown(server, author.id, author.shown_name(), None);
        gelabber_i18n::forums::post_untitled(shown.name)
    }

    /// A card from the server: the forum's list moves it to its place. A
    /// pinned one stays where it is, a new pin leads.
    pub fn take_post(&mut self, card: PostCard) {
        let id = card.id;
        self.gone_posts.remove(&id);
        let left = card.media.is_empty() && self.gallery(card.forum_id);
        if let Some(list) = self.post_lists.get_mut(&card.forum_id)
            && list.loaded
        {
            let pin = list.pinned.iter().position(|row| *row == id);
            list.drop_post(id);
            if left || !list.query.shows(&card) {
                // It lost its files, or the tags the list asks for.
            } else if card.pinned {
                list.pinned.insert(pin.unwrap_or(0), id);
            } else {
                let key = list.query.key(&card);
                let known = &self.posts;
                let older = |row: &Uuid| known.get(row).is_some_and(|c| list.query.key(c) > key);
                match list.posts.iter().position(older) {
                    Some(at) => list.posts.insert(at, id),
                    // Older than all that is read: its page brings it.
                    None if list.next.is_some() && list.end.is_some_and(|end| key > end) => {}
                    None => list.posts.push(id),
                }
            }
        }
        self.posts.insert(id, card);
    }

    /// The files `nonce` uploaded are bound, or not wanted any more.
    pub(crate) fn forget_post_uploads(&mut self, nonce: Uuid) {
        self.post_uploads.take_if(|(of, _)| *of == nonce);
    }

    /// The followed posts as the server has them after a time offline: one
    /// renamed meanwhile. Its card would keep the old title.
    pub(crate) fn retitle_posts(&mut self, rows: &[crate::ReadState]) {
        for row in rows {
            if let Some(title) = &row.title
                && let Some(card) = self.posts.get_mut(&row.channel_id)
            {
                card.title.clone_from(title);
            }
        }
    }

    /// The post was deleted, or the account no longer sees it.
    pub fn drop_post(&mut self, post: Uuid) {
        if let Some(place) = self.stored_place(post) {
            self.gone_posts.insert(post, place.forum);
        }
        self.posts.remove(&post);
        self.mentioned_posts.remove(&post);
        self.read.remove(&post);
        self.channels.remove(&post);
        self.typing.remove(&post);
        for list in self.post_lists.values_mut() {
            list.drop_post(post);
        }
    }

    /// The page number `read` of `forum`; `first` replaces what is there.
    pub(crate) fn take_posts(&mut self, forum: Uuid, read: u64, first: bool, page: PostPage) {
        let Some(list) = self.post_lists.get_mut(&forum).filter(|l| l.read == read) else {
            return;
        };
        list.loading = false;
        list.loading_more = false;
        list.loaded = true;
        list.error = None;
        list.next = page.next;
        list.end = page.posts.last().map(|card| list.query.key(card));
        if first {
            list.pinned.clear();
            list.posts.clear();
        }
        for card in page.pinned {
            list.pinned.push(card.id);
            self.posts.insert(card.id, card);
        }
        for card in page.posts {
            // It moved here from a page read before.
            if !list.pinned.contains(&card.id) && !list.posts.contains(&card.id) {
                list.posts.push(card.id);
            }
            self.posts.insert(card.id, card);
        }
    }

    /// What is held of `server`'s posts goes with it.
    pub(crate) fn forget_posts(&mut self, server: Uuid) {
        let posts: Vec<Uuid> = self
            .posts
            .values()
            .filter(|card| card.server_id == server)
            .map(|card| card.id)
            .chain(
                self.read
                    .values()
                    .filter(|r| r.server_id == Some(server) && r.forum_id.is_some())
                    .map(|r| r.channel_id),
            )
            .collect();
        for post in posts {
            self.drop_post(post);
            self.gone_posts.remove(&post);
            self.ops.remove(&post_op(post));
        }
        self.mentioned_posts.retain(|_, p| p.server != server);
    }
}

#[cfg(test)]
pub(crate) mod tests;
