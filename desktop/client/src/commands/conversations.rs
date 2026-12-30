use crate::Client;
use crate::api::HistoryQuery;
use crate::forums::{Holds, post_op};
use crate::models::Conversation;
use crate::store::{OpState, PAGE_SIZE, State, View};
use uuid::Uuid;

impl Client {
    /// Fetches the newest page of a conversation again (retry after an
    /// error, or a jump back to the present).
    pub fn reload_channel(&self, channel: Uuid) {
        let this = self.clone();
        let epoch = self.epoch();
        self.spawn(async move { this.load_latest(channel, epoch).await });
    }

    /// Opens a text channel or DM: history (first page) once. Marking it
    /// read is the pane's (at the newest row, focused). The server is looked up; for a route with both
    /// ids use [`Self::open_server_channel`]. Cheap to call every frame.
    pub fn open_channel(&self, channel: Uuid) {
        let server = self.with_state(|s| {
            s.channel(channel)
                .and_then(|c| c.server_id)
                .map(Some)
                .or_else(|| s.is_conversation(channel).then_some(None))
        });
        match server {
            Some(server) => self.open_conversation(server, channel),
            // Unknown yet: a DM not in the list, or a server not loaded.
            None => self.load_dm(channel),
        }
    }

    /// The DM page's own fetch of its conversation (`useDm`), also for one
    /// the list has: op key `dm_load:<id>`, whose failure the page shows.
    /// A gone DM leaves the list; one the user closed is opened again with
    /// its peer and comes back into it (GEL-282).
    pub fn load_dm(&self, channel: Uuid) {
        let op = self.begin(format!("dm_load:{channel}"));
        let this = self.clone();
        self.spawn(async move {
            let (epoch, key) = (op.epoch, &op.key);
            let http = this.http().clone();
            match this.op(&op, http.dm(channel)).await {
                Some(Conversation::Group(group)) => {
                    let added = this.write_in(epoch, |s| {
                        let known = s.group(group.id).is_some();
                        s.put_dm(group);
                        !known
                    });
                    if added == Some(true) {
                        this.open_conversation(None, channel);
                    }
                }
                Some(Conversation::Dm(dm)) if dm.request.is_some_and(|r| r.incoming) => {
                    // Someone's message request: kept with the requests.
                    this.write_in(epoch, |s| {
                        let list = s.dm_requests.get_or_insert_with(Vec::new);
                        match list.iter_mut().find(|d| d.id == dm.id) {
                            Some(known) => *known = dm,
                            None => list.insert(0, dm),
                        }
                    });
                    this.open_conversation(None, channel);
                }
                Some(Conversation::Dm(mut dm)) => {
                    if dm.closed_at.is_some() {
                        match this.op_in(epoch, key, http.open_dm(dm.peer.id)).await {
                            Some(open) => dm = open,
                            None => return,
                        }
                    }
                    let added = this.write_in(epoch, |s| {
                        let known = s.dms.iter().any(|d| d.id() == dm.id);
                        s.put_dm(dm);
                        !known
                    });
                    if added == Some(true) {
                        this.open_conversation(None, channel);
                    }
                }
                None => {
                    let gone = this.with_state(
                        |s| matches!(s.op(key), Some(OpState::Failed(e)) if e.is_gone()),
                    );
                    if gone {
                        this.write_in(epoch, |s| s.dms.retain(|d| d.id() != channel));
                    }
                }
            }
        });
    }

    /// `/s/{server}/c/{channel}`.
    pub fn open_server_channel(&self, server: Uuid, channel: Uuid) {
        self.open_conversation(Some(server), channel);
    }

    /// `/d/{id}`.
    pub fn open_dm(&self, dm: Uuid) {
        self.open_conversation(None, dm);
    }

    /// A forum opens with its posts instead of messages, a post with its
    /// card, which says whose rights it has.
    pub(super) fn open_conversation(&self, server: Option<Uuid>, channel: Uuid) {
        if server.is_some() {
            self.refresh_if_stale(server);
        }
        let view = View {
            server,
            channel: Some(channel),
        };
        // Behind a content notice not confirmed yet the history is not read
        // (GEL-264).
        let hidden = move |s: &State| server.is_some_and(|id| s.content_hidden(id, channel));
        // Errors are not retried every frame; `reload_channel` does.
        let (needed, opened) = self.with_state(|s| {
            let history = s.channels.get(&channel);
            let history_ok = hidden(s)
                || history
                    .is_some_and(|h| (h.loaded && !h.stale) || h.loading || h.error.is_some());
            let detail_ok = server.is_none_or(|id| {
                s.server_details.contains_key(&id) || s.op(&format!("server:{id}")).is_some()
            });
            let shown_ok = match server.map_or(Holds::Messages, |id| s.holds(id, channel)) {
                Holds::Posts => s.post_lists.get(&channel).is_some_and(|l| l.read > 0),
                Holds::MaybeReplies => match s.op(&post_op(channel)) {
                    Some(OpState::Failed(_)) if !s.posts.contains_key(&channel) => true,
                    Some(_) => history_ok,
                    None => false,
                },
                Holds::Messages => history_ok,
            };
            let opened = s.view != view;
            (opened || !shown_ok || !detail_ok, opened)
        });
        if !needed || !self.inner.opening.lock().insert(view) {
            return;
        }
        // The account the view is opened for: a sign-out meanwhile drops it.
        let epoch = self.epoch();
        let this = self.clone();
        self.spawn(async move {
            if !this.change_view(view, epoch) {
                this.inner.opening.lock().remove(&view);
                return;
            }
            if let Some(id) = server
                && !this.with_state(|s| {
                    s.server_details.contains_key(&id) || s.op(&format!("server:{id}")).is_some()
                })
            {
                let key = format!("server:{id}");
                let work = this.reload_server(id);
                this.op_in(epoch, &key, work).await;
            }
            match this.with_state(|s| server.map(|id| s.holds(id, channel))) {
                Some(Holds::Posts) => {
                    this.read_posts(channel, epoch).await;
                    this.inner.opening.lock().remove(&view);
                    return;
                }
                Some(Holds::MaybeReplies) => {
                    let key = post_op(channel);
                    // What is held of it may be old: nothing told this
                    // client of a change while it was not open. If it cannot
                    // be read again, the replies still are.
                    if opened || this.with_state(|s| s.op(&key).is_none()) {
                        let op = this.begin(key);
                        this.read_post(&op, channel).await;
                    }
                    if !this.with_state(|s| s.posts.contains_key(&channel)) {
                        this.inner.opening.lock().remove(&view);
                        return;
                    }
                }
                Some(Holds::Messages) | None => {}
            }
            let fetch = this.with_state(|s| {
                !hidden(s)
                    && s.channels
                        .get(&channel)
                        .is_none_or(|h| !h.loading && h.error.is_none() && (!h.loaded || h.stale))
            });
            if fetch {
                this.load_latest(channel, epoch).await;
            }
            this.inner.opening.lock().remove(&view);
        });
    }

    /// False when the account of `epoch` signed out meanwhile.
    pub(super) fn change_view(&self, view: View, epoch: u64) -> bool {
        let previous = self.with_state(|s| (s.epoch == epoch).then_some(s.view));
        let Some(previous) = previous else {
            return false;
        };
        if previous == view {
            return true;
        }
        if previous.channel != view.channel {
            self.stop_typing();
        }
        let changed = self.write_in(epoch, |s| {
            s.view = view;
            if view.server.is_some() {
                s.last_server = view.server;
            }
        });
        if changed.is_some() {
            self.sync_topics();
        }
        changed.is_some()
    }

    /// Leaves every view (the DM list, settings without a server).
    pub fn close_view(&self) {
        let this = self.clone();
        let epoch = self.epoch();
        self.spawn(async move {
            this.change_view(View::default(), epoch);
        });
    }

    /// The newest page, for the account of `epoch`: nothing once it
    /// signed out, also when that happened before this started.
    pub(super) async fn load_latest(&self, channel: Uuid, epoch: u64) {
        let started = self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            h.loading = true;
            h.error = None;
            h.gaps
        });
        let Some(gaps) = started else {
            return;
        };
        let result = self
            .http()
            .messages(channel, &HistoryQuery::latest(PAGE_SIZE))
            .await;
        self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            match result {
                // A stale history keeps its older pages and live rows.
                Ok(page) => {
                    h.merge_latest(page, gaps);
                    h.loading = false;
                }
                Err(error) => {
                    h.loading = false;
                    h.error = Some(error);
                }
            }
        });
    }

    /// The next older page, while `has_more`.
    pub fn load_older(&self, channel: Uuid) {
        let cursor = self.with_state(|s| {
            s.channels
                .get(&channel)
                .filter(|h| h.loaded && h.has_more && !h.loading_older)
                .and_then(|h| h.oldest_cursor())
        });
        let Some(cursor) = cursor else {
            return;
        };
        let this = self.clone();
        self.spawn(async move {
            let epoch = this.epoch();
            this.write(|s| s.channel_mut(channel).loading_older = true);
            let result = this
                .http()
                .messages(channel, &HistoryQuery::before(cursor.clone(), PAGE_SIZE))
                .await;
            this.write_in(epoch, |s| {
                let h = s.channel_mut(channel);
                match result {
                    Ok(page) if h.oldest_cursor() == Some(cursor) => h.prepend(page),
                    // The rows it belongs in front of are gone.
                    Ok(_) => h.loading_older = false,
                    Err(error) => {
                        h.loading_older = false;
                        h.error = Some(error);
                    }
                }
            });
        });
    }
}
