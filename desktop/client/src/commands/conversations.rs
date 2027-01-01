use crate::Client;
use crate::api::HistoryQuery;
use crate::forums::{Holds, post_op};
use crate::http::ApiError;
use crate::models::{Conversation, MessagePage, cursor};
use crate::store::{ChannelMessages, OpState, PAGE_SIZE, State, View};
use uuid::Uuid;

/// The server gives at most this many messages before the one asked for,
/// and as many after it (`/context`).
const CONTEXT_SIDE: u32 = 30;

/// The most messages the server gives in one page (`LIMIT_MAX`).
const LIMIT_MAX: u32 = 100;

impl Client {
    /// Fetches the newest page of a conversation again (retry after an
    /// error). Rows apart from it stay: the list asks for their pages again.
    pub fn reload_channel(&self, channel: Uuid) {
        let epoch = self.epoch();
        let again = self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            let apart = h.apart.as_mut()?;
            apart.failed = false;
            h.error = None;
            Some(h.stale)
        });
        if again == Some(Some(false)) {
            return;
        }
        let this = self.clone();
        self.spawn(async move { this.reread(channel, epoch).await });
    }

    /// From rows apart from them to the newest messages.
    pub fn load_newest(&self, channel: Uuid) {
        let this = self.clone();
        let epoch = self.epoch();
        self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            h.loading = true;
            if let Some(apart) = &mut h.apart {
                apart.failed = false;
            }
        });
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
            if opened {
                // Rows apart from the newest are for reading on from the
                // first unread message.
                this.write_in(epoch, |s| {
                    let many = s.many_unread(channel);
                    if let Some(h) = s.channels.get_mut(&channel)
                        && (h.stale || !many)
                    {
                        h.forget_apart();
                    }
                });
            }
            let fetch = this.with_state(|s| {
                !hidden(s)
                    && s.channels
                        .get(&channel)
                        .is_none_or(|h| !h.loading && h.error.is_none() && (!h.loaded || h.stale))
            });
            if fetch {
                let first = this.with_state(|s| {
                    s.many_unread(channel) && s.messages(channel).is_none_or(|h| !h.loaded)
                });
                if !first || !this.read_unread(channel, epoch).await {
                    this.reread(channel, epoch).await;
                }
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
    async fn load_latest(&self, channel: Uuid, epoch: u64) {
        let newest = |h: &ChannelMessages| h.apart.as_ref().map(|apart| apart.newest);
        let result = loop {
            let started = self.write_in(epoch, |s| {
                let h = s.channel_mut(channel);
                h.loading = true;
                h.error = None;
                newest(h)
            });
            let Some(asked) = started else {
                return;
            };
            let query = HistoryQuery::latest(PAGE_SIZE);
            let result = self.page(channel, &query, epoch, |_| true).await;
            // Rows went apart meanwhile: what came live before that is not
            // held any more, and may not be in the page.
            let apart = self.with_state(|s| s.messages(channel).and_then(newest));
            if result.is_err() || apart.is_none() || apart == asked {
                break result;
            }
        };
        self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            match result {
                // A stale history keeps its older pages and live rows.
                Ok(page) => {
                    h.merge_latest(page);
                    h.loading = false;
                }
                Err(error) => {
                    h.loading = false;
                    match &mut h.apart {
                        Some(apart) => apart.failed = true,
                        None => h.error = Some(error),
                    }
                }
            }
        });
    }

    /// [`Self::read_again`], with `loading` and the error row.
    pub(super) async fn reread(&self, channel: Uuid, epoch: u64) {
        let started = self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            if h.apart.is_none() {
                h.loading = true;
                h.error = None;
            }
            h.apart.is_none()
        });
        let Some(newest) = started else {
            return;
        };
        let result = self.read_again(channel, epoch).await;
        self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            if newest {
                h.loading = false;
            }
            if let Err(error) = result {
                h.error = Some(error);
            }
        });
    }

    /// What the conversation shows, read again after missed events: the
    /// newest page, or the rows apart from it. These also when they came
    /// while the newest page was on its way: it would take their place.
    pub(super) async fn read_again(&self, channel: Uuid, epoch: u64) -> Result<(), ApiError> {
        let apart = |h: &ChannelMessages| h.apart.is_some();
        // The reader may go from one to the other meanwhile.
        loop {
            let apart_now = self.with_state(|s| s.messages(channel).is_some_and(apart));
            if apart_now && !self.reread_apart(channel, epoch).await? {
                return Ok(());
            }
            let query = HistoryQuery::latest(PAGE_SIZE);
            let page = self.page(channel, &query, epoch, |h| !apart(h)).await?;
            let apart = self.write_in(epoch, |s| {
                let h = s.channel_mut(channel);
                if h.apart.is_none() {
                    h.merge_latest(page);
                    h.loading = false;
                }
                h.apart.is_some()
            });
            if apart != Some(true) {
                return self.recheck(channel, epoch).await;
            }
        }
    }

    /// Reads the rows before the newest page again, page by page, when
    /// events were missed since they came: some may be deleted or edited.
    async fn recheck(&self, channel: Uuid, epoch: u64) -> Result<(), ApiError> {
        let place = |h: &ChannelMessages| Some((h.unsure()?, h.gaps));
        let now = || self.with_state(|s| s.messages(channel).and_then(place));
        let mut next = self.with_state(|s| s.messages(channel)?.recheck());
        while let (Some(from), Some((unsure, gaps))) = (next, now()) {
            let query = HistoryQuery::after(cursor(from), LIMIT_MAX);
            let page = self.http().messages(channel, &query).await?;
            let taken = self.write_in(epoch, |s| {
                let h = s.channel_mut(channel);
                // Missed again: the rows are read again after that.
                if h.gaps != gaps {
                    return None;
                }
                h.take_recheck(page, from, unsure)
            });
            next = taken.flatten();
        }
        Ok(())
    }

    /// Reads the rows apart from the newest again, page by page. True when
    /// the reader reached the newest meanwhile.
    async fn reread_apart(&self, channel: Uuid, epoch: u64) -> Result<bool, ApiError> {
        let range = self.with_state(|s| {
            let h = s.messages(channel)?;
            let (first, last) = (h.messages.first()?, h.messages.last()?);
            Some((first.created_at, last.order_key(), h.gaps))
        });
        if let Some((first, last, gaps)) = range {
            let mut from = (first, Uuid::nil());
            while from < last {
                let query = HistoryQuery::after(cursor(from), PAGE_SIZE);
                let page = self
                    .page(channel, &query, epoch, |h| h.reaches(from))
                    .await?;
                let end = page.messages.last().map(|m| m.order_key());
                let same = self.write_in(epoch, |s| {
                    let h = s.channel_mut(channel);
                    let same = h.reaches(from);
                    if same {
                        h.take_newer(page, from);
                    }
                    same
                });
                if same != Some(true) {
                    // Other rows took their place, just read.
                    break;
                }
                let Some(end) = end else { break };
                from = end;
            }
            self.write_in(epoch, |s| {
                let h = s.channel_mut(channel);
                if h.apart.is_some() {
                    h.rechecked(gaps);
                }
            });
        }
        let joined = self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            h.stale = false;
            h.apart.is_none()
        });
        Ok(joined == Some(true))
    }

    /// Shows the conversation around its first unread message instead of at
    /// its end; `loading` until then. If that fails, the rows stay.
    pub fn load_unread(&self, channel: Uuid) {
        let this = self.clone();
        let epoch = self.epoch();
        self.write_in(epoch, |s| s.channel_mut(channel).loading = true);
        self.spawn(async move {
            this.read_unread(channel, epoch).await;
        });
    }

    async fn read_unread(&self, channel: Uuid, epoch: u64) -> bool {
        let started = self.write_in(epoch, |s| {
            let read = s.read.get(&channel)?.clone();
            let h = s.channel_mut(channel);
            h.loading = true;
            let newest = h.latest().last().map(|m| m.created_order);
            Some((newest.max(read.latest_order).unwrap_or_default(), read))
        });
        let Some(Some((newest, read))) = started else {
            self.write_in(epoch, |s| s.channel_mut(channel).loading = false);
            return false;
        };
        let read = || async {
            let Some(id) = read.last_read() else {
                let joined = cursor((read.membership_at, Uuid::nil()));
                return self.sides(channel, joined).await;
            };
            match (self.around(channel, id).await, read.read_at) {
                // Deleted since: its place is still known.
                (Err(e), Some(at)) if e.is_gone() => self.sides(channel, cursor((at, id))).await,
                (answer, _) => answer,
            }
        };
        let around = self.unmissed(channel, epoch, |_| true, read).await;
        let done = self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            h.loading = false;
            match around {
                Ok(page) if !page.messages.is_empty() => {
                    h.set_apart(page, newest);
                    true
                }
                _ => false,
            }
        });
        done == Some(true)
    }

    /// What `read` brings of `channel`, read again when events were missed
    /// meanwhile: what they said of its messages may not be in it. Not once
    /// its place among the rows is gone.
    async fn unmissed<F: Future<Output = Result<MessagePage, ApiError>>>(
        &self,
        channel: Uuid,
        epoch: u64,
        fits: impl Fn(&ChannelMessages) -> bool,
        read: impl Fn() -> F,
    ) -> Result<MessagePage, ApiError> {
        loop {
            let gaps = self.write_in(epoch, |s| {
                let h = s.channel_mut(channel);
                h.asked = true;
                h.gaps
            });
            let page = read().await;
            let missed = |h: &ChannelMessages| Some(h.gaps) != gaps && fits(h);
            let missed = self.with_state(|s| s.messages(channel).is_some_and(missed));
            if page.is_err() || !missed || self.epoch() != epoch {
                return page;
            }
        }
    }

    /// [`Self::unmissed`] for one page.
    async fn page(
        &self,
        channel: Uuid,
        query: &HistoryQuery,
        epoch: u64,
        fits: impl Fn(&ChannelMessages) -> bool,
    ) -> Result<MessagePage, ApiError> {
        let read = || self.http().messages(channel, query);
        self.unmissed(channel, epoch, fits, read).await
    }

    /// The messages around `id`.
    async fn around(&self, channel: Uuid, id: Uuid) -> Result<MessagePage, ApiError> {
        let context = self.http().message_context(channel, id).await?;
        let above = context.messages.iter().position(|m| m.id == id);
        Ok(MessagePage {
            has_more: above.is_none_or(|above| above >= CONTEXT_SIDE as usize),
            messages: context.messages,
        })
    }

    /// The messages on both sides of a place without one.
    async fn sides(&self, channel: Uuid, at: String) -> Result<MessagePage, ApiError> {
        let above = HistoryQuery::before(at.clone(), CONTEXT_SIDE);
        let below = HistoryQuery::after(at, PAGE_SIZE);
        let http = self.http();
        let (above, below) = tokio::try_join!(
            http.messages(channel, &above),
            http.messages(channel, &below)
        )?;
        Ok(MessagePage {
            has_more: above.has_more,
            messages: [above.messages, below.messages].concat(),
        })
    }

    /// The next page towards the newest message, while the rows are apart
    /// from it.
    pub fn load_newer(&self, channel: Uuid) {
        let epoch = self.epoch();
        let started = self.write_in(epoch, |s| {
            let h = s.channel_mut(channel);
            let apart = h.apart.as_mut().filter(|apart| !apart.loading)?;
            apart.loading = true;
            apart.failed = false;
            Some(apart.end)
        });
        let Some(Some(from)) = started else {
            return;
        };
        let this = self.clone();
        self.spawn(async move {
            let query = HistoryQuery::after(cursor(from), PAGE_SIZE);
            let follows = |h: &ChannelMessages| h.apart.as_ref().is_some_and(|a| a.end == from);
            let result = this.page(channel, &query, epoch, follows).await;
            this.write_in(epoch, |s| {
                let h = s.channel_mut(channel);
                match result {
                    Ok(page) if follows(h) => h.take_newer(page, from),
                    result => {
                        if let Some(apart) = &mut h.apart {
                            apart.loading = false;
                            apart.failed = result.is_err();
                        }
                    }
                }
            });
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
            let query = HistoryQuery::before(cursor.clone(), PAGE_SIZE);
            let fits = |h: &ChannelMessages| h.oldest_cursor().as_ref() == Some(&cursor);
            let result = this.page(channel, &query, epoch, fits).await;
            this.write_in(epoch, |s| {
                let h = s.channel_mut(channel);
                match result {
                    Ok(page) if fits(h) => h.prepend(page),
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
