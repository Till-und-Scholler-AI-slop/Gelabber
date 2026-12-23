//! Forums (GEL-272): their lists of posts, the open post's card, writing,
//! changing and following posts, and a forum's tags.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::oneshot;
use uuid::Uuid;

use super::PendingOp;
use crate::Client;
use crate::forums::{
    CreatedPost, ForumTagChanges, NewPost, PostBody, PostPatch, PostQuery, PostSort, Publication,
    new_post_op, post_op, renames_in_order,
};
use crate::http::ApiError;
use crate::models::{EventFrame, EventKind, Personal, PresignRequest};
use crate::store::{Notice, OpState, PendingMessage, rejected_uploads};

/// `po` frames of a burst are read together after this long.
const CHANGED_DEBOUNCE: Duration = Duration::from_millis(300);
/// More changed posts than this read the forum's list instead.
const CHANGED_ALONE: usize = 5;

impl Client {
    /// Reads the loaded pages of `forum` again, at least the first; what is
    /// shown stays until the answer.
    pub fn reload_posts(&self, forum: Uuid) {
        let this = self.clone();
        let epoch = self.epoch();
        self.spawn(async move { this.read_posts(forum, epoch).await });
    }

    /// Shows `forum`'s posts by another sort or filter.
    pub fn set_post_query(&self, forum: Uuid, query: PostQuery) {
        self.write(|s| {
            let list = s.post_lists.entry(forum).or_default();
            list.query = query;
            list.pinned.clear();
            list.posts.clear();
            list.next = None;
            list.loaded = false;
            list.loading = true;
            list.error = None;
            // An answer for the choice before is dropped.
            list.read += 1;
        });
        self.reload_posts(forum);
    }

    /// The sort a forum opens with before its list was read.
    pub fn sort_new_forums(&self, forum: Uuid, sort: PostSort) {
        if self.with_state(|s| s.post_lists.contains_key(&forum)) {
            return;
        }
        self.write(|s| s.post_lists.entry(forum).or_default().query.sort = sort);
    }

    pub(super) async fn read_posts(&self, forum: Uuid, epoch: u64) {
        let started = self.write_in(epoch, |s| {
            let list = s.post_lists.entry(forum).or_default();
            list.loading = true;
            list.loading_more = false;
            list.error = None;
            list.read += 1;
            let loaded = list.posts.len();
            (list.query.clone(), list.read, loaded, s.posts_page(forum))
        });
        let Some((query, read, loaded, limit)) = started else {
            return;
        };
        // A newer read of the list, or another account, wants no more pages.
        let current = || {
            self.with_state(|s| {
                let list = s.post_lists.get(&forum);
                s.epoch() == epoch && list.is_some_and(|l| l.read == read)
            })
        };
        let mut result = self.http().posts(forum, &query, limit, None).await;
        while let Ok(all) = &mut result
            && all.posts.len() < loaded
            && current()
            && let Some(before) = all.next.take()
        {
            match self.http().posts(forum, &query, limit, Some(before)).await {
                Ok(page) => {
                    all.posts.extend(page.posts);
                    all.next = page.next;
                }
                Err(error) => result = Err(error),
            }
        }
        self.write_in(epoch, |s| match result {
            Ok(page) => s.take_posts(forum, read, true, page),
            Err(error) => {
                if let Some(list) = s.post_lists.get_mut(&forum).filter(|l| l.read == read) {
                    list.loading = false;
                    list.error = Some(error);
                }
            }
        });
    }

    /// The next page of `forum`, while there is one.
    pub fn load_more_posts(&self, forum: Uuid) {
        let epoch = self.epoch();
        let started = self.write(|s| {
            let list = s.post_lists.get_mut(&forum)?;
            if list.loading || list.loading_more {
                return None;
            }
            let before = list.next.clone()?;
            list.loading_more = true;
            list.error = None;
            Some((list.query.clone(), before, list.read, s.posts_page(forum)))
        });
        let Some((query, before, read, limit)) = started else {
            return;
        };
        let this = self.clone();
        self.spawn(async move {
            let result = this.http().posts(forum, &query, limit, Some(before)).await;
            this.write_in(epoch, |s| match result {
                Ok(page) => s.take_posts(forum, read, false, page),
                Err(error) => {
                    if let Some(list) = s.post_lists.get_mut(&forum).filter(|l| l.read == read) {
                        list.loading_more = false;
                        list.error = Some(error);
                    }
                }
            });
        });
    }

    /// `GET /api/posts/{id}`. Op key [`post_op`]. A post that is gone
    /// leaves the state.
    pub fn load_post(&self, post: Uuid) {
        let op = self.begin(post_op(post));
        let this = self.clone();
        self.spawn(async move {
            this.read_post(&op, post).await;
        });
    }

    /// The answer goes to `State::posts`.
    pub(super) async fn read_post(&self, op: &PendingOp, post: Uuid) {
        if self.epoch() != op.epoch {
            return;
        }
        // The page takes the end of the op without a card for the answer
        // that there is no such post here.
        match self.http().post(post).await {
            Ok(card) => {
                self.write_in(op.epoch, |s| {
                    s.take_post(card);
                    s.ops.insert(op.key.clone(), OpState::Done);
                });
            }
            Err(error) => {
                let current = self.write_in(op.epoch, |s| {
                    if error.is_gone() {
                        s.drop_post(post);
                    }
                });
                if current.is_some() {
                    self.fail_op(&op.key, error);
                }
            }
        }
    }

    /// `po`: the post is new, changed or (`gone`) deleted.
    pub(super) fn post_changed(&self, forum: Uuid, post: Uuid, gone: bool) {
        if gone {
            self.inner.changed_posts.lock().remove(&post);
            self.post_deleted(forum, post);
            return;
        }
        let first = {
            let mut changed = self.inner.changed_posts.lock();
            changed.insert(post);
            changed.len() == 1
        };
        if !first {
            return;
        }
        let weak = self.weak();
        let timer = self.timer();
        self.runtime().spawn(async move {
            let _timer = timer;
            tokio::time::sleep(CHANGED_DEBOUNCE).await;
            if let Some(client) = Client::from_weak(&weak) {
                client.reread_changed_posts().await;
            }
        });
    }

    async fn reread_changed_posts(&self) {
        let mut changed: Vec<Uuid> = self.inner.changed_posts.lock().drain().collect();
        let epoch = self.epoch();
        // A forum on screen lists all of them.
        let view = self.with_state(|s| s.view.channel);
        if changed.len() > CHANGED_ALONE {
            let forum = view.filter(|v| self.with_state(|s| s.forum(*v).is_some()));
            if let Some(forum) = forum {
                self.read_posts(forum, epoch).await;
                return;
            }
            changed.retain(|post| Some(*post) == view);
        }
        let read = changed.into_iter().map(|post| async move {
            let card = self.http().post(post).await;
            self.write_in(epoch, |s| match card {
                Ok(card) => s.take_post(card),
                Err(error) if error.is_gone() => {
                    s.drop_post(post);
                }
                Err(_) => {}
            });
        });
        futures_util::future::join_all(read).await;
    }

    /// The page still on the post goes to its forum; this says why, but not
    /// while the forum's content notice, before the title, stands there.
    fn post_deleted(&self, forum: Uuid, post: Uuid) {
        let open = self.write(|s| {
            let open = s.post_place(post).filter(|place| {
                s.view.channel == Some(post) && !s.content_hidden(place.server, place.forum)
            });
            let open = open.map(|place| match s.posts.get(&post) {
                Some(card) => s.post_title(card),
                None => place.title,
            });
            s.drop_post(post);
            s.gone_posts.insert(post, forum);
            open
        });
        if let Some(title) = open {
            let text = gelabber_i18n::forums::post_gone(&title);
            self.notify(Notice::Info(text));
        }
        self.sync_topics();
    }

    /// `mp`: a message names the account in a post it has no topic for, one
    /// it does not follow or one that was quiet for long. It is announced
    /// as if the topic had brought it. `named`: it names the account
    /// personally; a v0.32 server does not say (remove in v0.34).
    pub(super) fn post_mention(
        &self,
        server: Uuid,
        forum: Uuid,
        title: String,
        message: serde_json::Value,
        named: Option<bool>,
    ) {
        let mut event = EventFrame {
            t: EventKind::C,
            s: server,
            c: None,
            n: 0,
            ep: None,
            i: None,
            d: Some(message),
            r: None,
            personal: Personal::Reply,
        };
        let Some(message) = event.message() else {
            return;
        };
        let post = message.channel_id;
        event.c = Some(post);
        event.i = Some(message.id);
        let announced = self.write(|s| {
            let place = crate::PostPlace {
                server,
                forum,
                title,
            };
            s.mentioned_posts.insert(post, place);
            let me = s.me()?.id;
            if named.unwrap_or_else(|| message.mentions.contains(&me)) {
                event.personal = Personal::Named;
            }
            // Edited to name the account.
            if event.names_now(me) {
                event.t = EventKind::E;
            }
            let blocked = s.blocks_user(message.author.id);
            let message = event.announced(me).filter(|_| !blocked)?;
            s.announces(&message).then_some(message)
        });
        if let Some(message) = announced {
            self.notify(Notice::Message {
                server,
                message: Box::new(message),
                personal: event.personal,
            });
            self.tap(&event);
        }
    }

    /// Hands `event` to the system notifications.
    pub(super) fn tap(&self, event: &EventFrame) {
        let tap = self.inner.event_tap.read().clone();
        if let Some(tap) = tap {
            tap(event);
        }
    }

    /// `fp`: the followed posts changed somewhere.
    pub(super) fn followed_posts_changed(&self) {
        self.refresh_unread();
        let open = self.with_state(|s| s.view.channel.filter(|c| s.posts.contains_key(c)));
        if let Some(post) = open {
            self.load_post(post);
        }
    }

    /// Creates a post; its dialog waits for the answer and takes
    /// `State::created_post`. It goes on while the dialog holds what this
    /// returns. Op key [`new_post_op`].
    pub fn create_post(&self, new: NewPost) -> Publication {
        let nonce = new.nonce;
        let op = self.begin(new_post_op(nonce));
        let (held, gone) = oneshot::channel();
        let this = self.clone();
        self.spawn(async move {
            let epoch = op.epoch;
            let work = this.upload_and_post(epoch, new, gone);
            let Some(created) = this.op(&op, work).await else {
                return;
            };
            let Some(created) = created else {
                this.write_in(epoch, |s| {
                    s.ops.remove(&op.key);
                    s.forget_post_uploads(nonce);
                });
                return;
            };
            this.say_dropped(&created.dropped_mentions);
            this.write_in(epoch, |s| {
                s.forget_post_uploads(nonce);
                s.created_post = Some((nonce, created.post.id));
                s.take_post(created.post);
            });
            // Whoever writes a post follows it.
            this.refresh_unread();
        });
        Publication { _held: held }
    }

    /// `None` when the dialog went before the post was asked for, or the
    /// account did.
    async fn upload_and_post(
        &self,
        epoch: u64,
        new: NewPost,
        gone: oneshot::Receiver<()>,
    ) -> Result<Option<CreatedPost>, ApiError> {
        let ids = tokio::select! {
            biased;
            _ = gone => return Ok(None),
            ids = self.upload_post_files(epoch, &new) => ids?,
        };
        if self.epoch() != epoch {
            return Ok(None);
        }
        let message = PendingMessage {
            files: new.files,
            ..PendingMessage::new(new.forum, new.content, self.http().server_now())
        }
        .body(ids);
        let body = PostBody {
            title: new.title,
            tag_ids: new.tag_ids,
            content: message.content,
            attachment_ids: message.attachment_ids.unwrap_or_default(),
            attachment_descriptions: message.attachment_descriptions,
            attachment_spoilers: message.attachment_spoilers,
            nonce: new.nonce,
        };
        let created = self.http().create_post(new.forum, &body).await;
        if let Err(error) = &created
            && rejected_uploads(error).is_some()
        {
            self.write_in(epoch, |s| s.forget_post_uploads(new.nonce));
        }
        created.map(Some)
    }

    /// The files' ids; those that arrived on an earlier try stay.
    async fn upload_post_files(&self, epoch: u64, new: &NewPost) -> Result<Vec<Uuid>, ApiError> {
        let http = self.http();
        let mut ids = Vec::new();
        for file in &new.files {
            let known = self.with_state(|s| {
                let (nonce, files) = s.post_uploads.as_ref()?;
                let same = |(data, _): &&(Arc<Vec<u8>>, Uuid)| Arc::ptr_eq(data, &file.data);
                (*nonce == new.nonce).then(|| files.iter().find(same).map(|(_, id)| *id))?
            });
            if let Some(id) = known {
                ids.push(id);
                continue;
            }
            let request = PresignRequest {
                filename: file.filename.clone(),
                content_type: file.content_type.clone(),
                size: file.data.len() as i64,
                voice: file.voice.clone(),
            };
            let presigned = http.presign_attachment(new.forum, &request).await?;
            let (url, headers) = (&presigned.upload_url, &presigned.headers);
            http.put_upload(url, headers, file.data.clone(), |_| {})
                .await?;
            let id = presigned.attachment.id;
            ids.push(id);
            self.write_in(epoch, |s| {
                let held = s
                    .post_uploads
                    .take()
                    .filter(|(nonce, _)| *nonce == new.nonce);
                let (_, mut files) = held.unwrap_or((new.nonce, Vec::new()));
                files.push((file.data.clone(), id));
                s.post_uploads = Some((new.nonce, files));
            });
        }
        Ok(ids)
    }

    /// Op key `post_pin:<id>`, `post_close:<id>`, or `post_edit:<id>` for
    /// the title and the tags, whose dialog shows the failure.
    pub fn update_post(&self, post: Uuid, patch: PostPatch) {
        let kind = match &patch {
            p if p.pinned.is_some() => "post_pin",
            p if p.closed.is_some() => "post_close",
            _ => "post_edit",
        };
        let http = self.http().clone();
        self.run(
            format!("{kind}:{post}"),
            async move { http.update_post(post, &patch).await.map_err(forum_full) },
            |s, card| s.take_post(card),
        );
    }

    /// The post with every reply. Op key `post_delete:<id>`.
    pub fn delete_post(&self, forum: Uuid, post: Uuid) {
        let op = self.begin(format!("post_delete:{post}"));
        let this = self.clone();
        self.spawn(async move {
            if this.op(&op, this.http().delete_post(post)).await.is_some() {
                this.post_deleted(forum, post);
            }
        });
    }

    /// Op key `post_follow:<id>`.
    pub fn follow_post(&self, post: Uuid, on: bool) {
        let op = self.begin(format!("post_follow:{post}"));
        let this = self.clone();
        self.spawn(async move {
            let done = this.op(&op, this.http().follow_post(post, on)).await;
            if done.is_some() {
                this.write_in(op.epoch, |s| {
                    if let Some(card) = s.posts.get_mut(&post) {
                        card.following = on;
                    }
                });
                this.reload_unread().await;
            }
        });
    }

    /// Op key `forum_tags:<forum>`.
    pub fn save_forum_tags(&self, server: Uuid, forum: Uuid, changes: ForumTagChanges) {
        if changes.is_empty() {
            return;
        }
        let (this, epoch) = (self.clone(), self.epoch());
        self.spawn(async move {
            this.apply_forum_tags(epoch, forum, changes).await;
            let _ = this.reload_server(server).await;
        });
    }

    /// The server has no change of all at once: they go one after the
    /// other, up to one that fails. A tag someone else deleted meanwhile
    /// needs none.
    pub(super) async fn apply_forum_tags(&self, epoch: u64, forum: Uuid, changes: ForumTagChanges) {
        if changes.is_empty() {
            return;
        }
        let http = self.http();
        let update = self.with_state(|s| {
            let tags = s.forum(forum).map_or(&[][..], |f| &f.tags);
            renames_in_order(tags, changes.update)
        });
        let work = async {
            for tag in changes.remove {
                unless_gone(http.delete_forum_tag(tag).await)?;
            }
            for (tag, patch) in update {
                unless_gone(http.update_forum_tag(tag, &patch).await.map(drop))?;
            }
            for (name, emoji) in changes.create {
                http.create_forum_tag(forum, &name, emoji.as_deref())
                    .await?;
            }
            Ok(())
        };
        self.op_in(epoch, &format!("forum_tags:{forum}"), work)
            .await;
    }
}

fn unless_gone(changed: Result<(), ApiError>) -> Result<(), ApiError> {
    changed.or_else(|error| match error.code() {
        "not_found" => Ok(()),
        _ => Err(error),
    })
}

/// A forum's full pins read differently from those of a channel's messages,
/// which share the server's code.
fn forum_full(mut error: ApiError) -> ApiError {
    if let ApiError::Api { code, .. } = &mut error
        && code == "pins_full"
    {
        *code = "forum_pins_full".into();
    }
    error
}
