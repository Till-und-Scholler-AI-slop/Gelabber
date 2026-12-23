use crate::Client;
use crate::gateway::GatewayStatus;
use crate::http::ApiError;
use crate::models::{
    DroppedMention, FileEdit, NewMessage, NewPoll, PickedGif, PresignRequest, ReplyTo, Sent,
};
use crate::outbox::Delivery;
use crate::store::{
    Notice, OpState, OutgoingFile, PendingMessage, SendError, SendStage, SendStatus, State,
    connection_lost,
};
use std::sync::Weak;
use uuid::Uuid;

/// A conversation a message is forwarded to, with the nonces of the copy
/// and of the comment after it: the same ones on a retry, for an answer may
/// only have been lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForwardTarget {
    pub channel: Uuid,
    pub nonce: Uuid,
    pub comment_nonce: Uuid,
}

impl ForwardTarget {
    pub fn new(channel: Uuid) -> Self {
        Self {
            channel,
            nonce: Uuid::new_v4(),
            comment_nonce: Uuid::new_v4(),
        }
    }

    pub fn forward_op(&self) -> String {
        format!("forward:{}", self.nonce)
    }

    pub fn comment_op(&self) -> String {
        format!("forward_comment:{}", self.comment_nonce)
    }
}

/// An invite link on its way to a friend (GEL-123), with the nonce of its
/// message: the same one on a retry, for an answer may only have been lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InviteSend {
    pub friend: Uuid,
    pub nonce: Uuid,
}

impl InviteSend {
    pub fn new(friend: Uuid) -> Self {
        Self {
            friend,
            nonce: Uuid::new_v4(),
        }
    }

    pub fn op(&self) -> String {
        format!("invite_send:{}", self.nonce)
    }
}

/// How often an upload that breaks off goes again by itself while the
/// gateway is open; breaks without a connection do not count (GEL-306).
const UPLOAD_RETRIES: u8 = 2;

impl Client {
    /// Sends text, optionally as a reply. A pending row with a fresh nonce
    /// shows at once and is swapped for the server's message.
    pub fn send_message(&self, channel: Uuid, text: &str, reply: Option<ReplyTo>) {
        self.send_with(channel, text, reply, None, Vec::new());
    }

    /// Text and files (uploaded one after another, then bound). The nonce
    /// of its pending row, `None` with nothing to send.
    pub fn send_files(
        &self,
        channel: Uuid,
        text: &str,
        files: Vec<OutgoingFile>,
        reply: Option<ReplyTo>,
    ) -> Option<Uuid> {
        self.send_with(channel, text, reply, None, files)
    }

    /// A GIF, with or without text above it.
    pub fn send_gif(&self, channel: Uuid, text: &str, gif: PickedGif, reply: Option<ReplyTo>) {
        self.send_with(channel, text, reply, Some(gif), Vec::new());
    }

    fn send_with(
        &self,
        channel: Uuid,
        text: &str,
        reply: Option<ReplyTo>,
        gif: Option<PickedGif>,
        files: Vec<OutgoingFile>,
    ) -> Option<Uuid> {
        if text.trim().is_empty() && gif.is_none() && files.is_empty() {
            return None;
        }
        let stage = if files.is_empty() || gif.is_some() {
            SendStage::Bind
        } else {
            SendStage::Presign
        };
        let pending = PendingMessage {
            reply,
            gif,
            files,
            stage,
            ..PendingMessage::new(channel, text.to_owned(), self.http().server_now())
        };
        let nonce = pending.nonce;
        self.stop_typing();
        let this = self.clone();
        self.spawn(async move {
            // Behind the sends waiting for the connection here, never ahead.
            let behind = this.write(|s| {
                let behind = s.queue_ahead(channel);
                let mut row = pending.clone();
                if behind {
                    row.status = SendStatus::Queued;
                }
                s.channel_mut(channel).pending.push(row);
                behind
            });
            if behind {
                this.flush_outbox();
            } else {
                this.deliver(pending).await;
            }
        });
        Some(nonce)
    }

    /// Changes the pending row `nonce` of `channel` for the delivery that
    /// has it on its way. `None`: it is not any more, the live event
    /// confirmed it or the user stopped it meanwhile.
    pub(super) fn update_pending(
        &self,
        epoch: u64,
        channel: Uuid,
        nonce: Uuid,
        f: impl FnOnce(&mut PendingMessage),
    ) -> Option<()> {
        self.write_in(epoch, |s| s.sending_mut(channel, nonce).map(f))?
    }

    /// Uploads the files one after another, after those that arrived, and
    /// answers all their ids, or the stage and the error it ended with.
    /// `None` once the row is not on its way any more.
    async fn upload_files(
        &self,
        epoch: u64,
        pending: &PendingMessage,
    ) -> Option<Result<Vec<Uuid>, (SendStage, ApiError)>> {
        let http = self.http();
        let (channel, nonce) = (pending.channel_id, pending.nonce);
        let mut ids = pending.uploaded.clone();
        for file in pending.files.iter().skip(ids.len()) {
            self.update_pending(epoch, channel, nonce, |p| p.stage = SendStage::Presign)?;
            let size = file.data.len();
            let request = PresignRequest {
                filename: file.filename.clone(),
                content_type: file.content_type.clone(),
                size: size as i64,
                voice: file.voice.clone(),
            };
            let presigned = match http.presign_attachment(channel, &request).await {
                Ok(presigned) => presigned,
                Err(error) => return Some(Err((SendStage::Presign, error))),
            };
            self.update_pending(epoch, channel, nonce, |p| p.stage = SendStage::Upload)?;
            let this = self.clone();
            let mut shown = 0;
            let progress = move |sent: usize| {
                let percent = (sent * 100 / size) as u8;
                if percent != shown {
                    shown = percent;
                    this.update_pending(epoch, channel, nonce, |p| p.percent = percent);
                }
            };
            let put = http
                .put_upload(
                    &presigned.upload_url,
                    &presigned.headers,
                    file.data.clone(),
                    progress,
                )
                .await;
            if let Err(error) = put {
                return Some(Err((SendStage::Upload, error)));
            }
            ids.push(presigned.attachment.id);
            self.update_pending(epoch, channel, nonce, |p| {
                p.arrived = p.arrived.max(ids.len());
                p.uploaded = ids.clone();
                p.percent = 0;
            })?;
        }
        Some(Ok(ids))
    }

    /// [`Self::upload_files`] until "Abbrechen" stops it: `None` then, as
    /// once the row is not on its way any more.
    pub(super) async fn uploads_of(
        &self,
        epoch: u64,
        pending: &PendingMessage,
    ) -> Option<Result<Vec<Uuid>, (SendStage, ApiError)>> {
        if !pending.uploading() {
            return Some(Ok(pending.uploaded.clone()));
        }
        let stop = self.upload_started(pending.nonce);
        let uploaded = tokio::select! {
            biased;
            () = stop.notified() => None,
            uploaded = self.upload_files(epoch, pending) => uploaded,
        };
        self.upload_ended(pending.nonce, &stop);
        uploaded
    }

    /// Uploads the files (a retry continues after those that arrived),
    /// then binds them: each stage is kept on the row, so a failure names
    /// where it stopped (`sendMessageAttempt`). A send the missing
    /// connection stopped is queued and goes again by itself.
    pub(crate) async fn deliver(&self, pending: PendingMessage) -> Delivery {
        let epoch = self.epoch();
        let http = self.http().clone();
        let (channel, nonce) = (pending.channel_id, pending.nonce);
        let result = match self.uploads_of(epoch, &pending).await {
            None => return Delivery::Stopped,
            Some(Err(failure)) => Err(failure),
            Some(Ok(ids)) => {
                // From here on nothing stops it, so a stopped one ends here.
                let bound =
                    self.update_pending(epoch, channel, nonce, |p| p.stage = SendStage::Bind);
                if bound.is_none() {
                    return Delivery::Stopped;
                }
                let body = NewMessage {
                    nonce: Some(nonce),
                    ..pending.body(ids)
                };
                // A repeated nonce answers 200 with the message saved
                // before: the same as a 201 here.
                http.create_message(channel, &body)
                    .await
                    .map_err(|e| (SendStage::Bind, e))
            }
        };
        match result {
            Ok(sent) => {
                self.outbox_sent();
                self.say_dropped(&sent.dropped_mentions);
                let request = self
                    .write_in(epoch, |s| {
                        s.apply_message(sent.message);
                        s.count_request_send(channel)
                    })
                    .unwrap_or(false);
                // A message request counts down what may still go (#563):
                // the store did at once, the fetch confirms it.
                if request {
                    self.load_dm(channel);
                }
                Delivery::Sent
            }
            // The user blocked the peer elsewhere meanwhile (#619): no
            // failed row; the DM reloads to its "blocked" bar.
            Err((_, error)) if error.code() == "blocked" => {
                let dropped = self.write_in(epoch, |s| {
                    s.channel_mut(channel)
                        .pending
                        .retain(|p| p.nonce != nonce || p.status != SendStatus::Sending);
                });
                if dropped.is_some() {
                    self.blocks_changed();
                }
                Delivery::Stopped
            }
            Err((stage, error)) => {
                // The server turned these ids down: a retry uploads the
                // files again.
                let rejected = crate::store::rejected_uploads(&error).is_some();
                let broke = stage == SendStage::Upload && connection_lost(&error);
                let at = chrono::Utc::now();
                let queued = self.write_in(epoch, |s| {
                    let connected = s.gateway == GatewayStatus::Open;
                    let row = s.sending_mut(channel, nonce)?;
                    row.stage = stage;
                    row.percent = 0;
                    if rejected {
                        row.uploaded.clear();
                    }
                    if broke && connected {
                        row.breaks += 1;
                    }
                    row.status = if row.breaks > UPLOAD_RETRIES {
                        SendStatus::Failed(SendError::Request { error, at })
                    } else {
                        SendStatus::after(error, at)
                    };
                    (row.status == SendStatus::Queued).then_some(())
                });
                if queued.flatten().is_some() {
                    self.schedule_outbox_retry();
                    Delivery::Queued
                } else {
                    Delivery::Stopped
                }
            }
        }
    }

    /// Sends a failed pending row again with the same nonce; never one
    /// that lost its files. Behind the sends waiting for the connection in
    /// its conversation. Its uploads may break off as often as at first.
    pub fn retry_send(&self, channel: Uuid, nonce: Uuid) {
        let this = self.clone();
        self.spawn(async move {
            let retry = this.write(|s| {
                let behind = s.queue_ahead(channel);
                let row = s.channel_mut(channel).pending.iter_mut().find(|p| {
                    p.nonce == nonce
                        && matches!(
                            p.status,
                            SendStatus::Failed(SendError::Request { .. } | SendError::Stopped)
                        )
                })?;
                row.breaks = 0;
                row.status = if behind {
                    SendStatus::Queued
                } else {
                    SendStatus::Sending
                };
                Some((behind, row.clone()))
            });
            match retry {
                Some((true, _)) => this.flush_outbox(),
                Some((false, pending)) => {
                    this.deliver(pending).await;
                }
                None => {}
            }
        });
    }

    pub fn discard_pending(&self, channel: Uuid, nonce: Uuid) {
        let this = self.clone();
        self.spawn(async move {
            this.write(|s| s.channel_mut(channel).pending.retain(|p| p.nonce != nonce));
        });
    }

    /// A write to message `id` as the named op; a failed one fetches its
    /// conversation again (`invalidateQueries`): it may be gone or changed.
    fn message_write<T, F, A>(&self, op: String, id: Uuid, work: F, apply: A)
    where
        T: Send + 'static,
        F: Future<Output = Result<T, ApiError>> + Send + 'static,
        A: FnOnce(&mut State, T) + Send + 'static,
    {
        let channel = self.with_state(|s| s.find_message(id).map(|m| m.channel_id));
        let op = self.begin(op);
        let epoch = op.epoch;
        let this = self.clone();
        self.spawn(async move {
            match this.op(&op, work).await {
                Some(value) => {
                    this.write_in(epoch, |s| apply(s, value));
                }
                None => this.write_failed(&op.key, id, channel, epoch).await,
            }
        });
    }

    async fn write_failed(&self, op: &str, id: Uuid, channel: Option<Uuid>, epoch: u64) {
        // Gone on the server: the newer-than-the-page rule of a refetch
        // would keep the row, so it goes here.
        let gone = self.with_state(
            |s| matches!(s.op(op), Some(OpState::Failed(e)) if e.code() == "not_found"),
        );
        if let Some(channel) = channel
            && self.epoch() == epoch
        {
            if gone {
                self.write_in(epoch, |s| s.apply_delete(channel, id));
            }
            self.load_latest(channel, epoch).await;
        }
    }

    /// One notice naming each instance cap the server applied to a
    /// message just sent or edited (GEL-154); none without one.
    pub(super) fn say_dropped(&self, dropped: &[DroppedMention]) {
        let said: Vec<&str> = [DroppedMention::Named, DroppedMention::Everyone]
            .into_iter()
            .filter(|cap| dropped.contains(cap))
            .map(|cap| match cap {
                DroppedMention::Named => gelabber_i18n::chat::send_dropped_named(),
                DroppedMention::Everyone => gelabber_i18n::chat::send_dropped_everyone(),
            })
            .collect();
        if !said.is_empty() {
            self.notify(Notice::Info(said.join(" ")));
        }
    }

    /// Op key `edit:<id>`.
    pub fn edit_message(&self, id: Uuid, content: &str, files: &FileEdit) {
        let http = self.http().clone();
        let content = content.to_owned();
        let files = files.clone();
        let this = self.clone();
        self.message_write(
            format!("edit:{id}"),
            id,
            async move {
                let sent = http.edit_message(id, &content, &files).await?;
                this.say_dropped(&sent.dropped_mentions);
                Ok(sent.message)
            },
            |s, m| s.apply_message(m),
        );
    }

    /// Sets or (blank) clears the alt text of a picture of my message
    /// (#575); the text stays. Op key `alt:<id>`.
    pub fn edit_alt_text(&self, id: Uuid, attachment: Uuid, text: &str) {
        let http = self.http().clone();
        let text = text.trim().to_owned();
        let op = format!("alt:{id}");
        // Pending before anything runs, so the dialog waiting on it never
        // reads a missing or stale state as done.
        self.write(|s| s.ops.insert(op.clone(), OpState::Pending));
        self.message_write(
            op,
            id,
            async move { http.edit_alt_text(id, attachment, &text).await },
            |s, m| s.apply_message(m),
        );
    }

    /// Op key `delete:<id>`.
    pub fn delete_message(&self, id: Uuid) {
        let channel = self.with_state(|s| s.find_message(id).map(|m| m.channel_id));
        let http = self.http().clone();
        self.message_write(
            format!("delete:{id}"),
            id,
            async move { http.delete_message(id).await },
            move |s, ()| {
                if let Some(channel) = channel {
                    s.apply_delete(channel, id);
                }
            },
        );
    }

    /// Adds my reaction, or removes it when I already reacted. Op key
    /// `react:<id>`.
    pub fn toggle_reaction(&self, id: Uuid, emoji: &str) {
        let mine = self.with_state(|s| {
            let me = s.me().map(|u| u.id)?;
            s.find_message(id).map(|m| m.reacted(emoji, me))
        });
        self.set_reaction(id, emoji, !mine.unwrap_or(false));
    }

    pub fn set_reaction(&self, id: Uuid, emoji: &str, on: bool) {
        let http = self.http().clone();
        let emoji = emoji.to_owned();
        self.message_write(
            format!("react:{id}"),
            id,
            async move {
                if on {
                    http.add_reaction(id, &emoji).await
                } else {
                    http.remove_reaction(id, &emoji).await
                }
            },
            |s, m| s.apply_message(m),
        );
    }

    /// A click on an answer of a poll (GEL-90): votes for it or takes the
    /// vote back. It shows at once; the requests follow one at a time, so
    /// quick clicks end in the last one. Op key `poll_vote:<id>`.
    pub fn toggle_poll_vote(&self, id: Uuid, answer: usize) {
        let (start, channel, epoch) = self.write(|s| {
            let channel = s.find_message(id).map(|m| m.channel_id);
            (s.toggle_vote(id, answer), channel, s.epoch())
        });
        if !start {
            return;
        }
        let this = self.clone();
        self.spawn(async move {
            let op = format!("poll_vote:{id}");
            let mut sent = None;
            while let Some(Some(next)) = this.write_in(epoch, |s| s.next_vote(id, sent)) {
                let http = this.http().clone();
                let vote = async move {
                    let (answer, on) = next;
                    if on {
                        http.add_poll_vote(id, answer).await
                    } else {
                        http.remove_poll_vote(id, answer).await
                    }
                };
                let Some(message) = this.op_in(epoch, &op, vote).await else {
                    this.write_in(epoch, |s| s.poll_votes.remove(&id));
                    this.write_failed(&op, id, channel, epoch).await;
                    return;
                };
                sent = Some(next);
                this.write_in(epoch, |s| s.apply_message(message));
            }
        });
    }

    /// Ends a poll before its time. Op key `poll_end:<id>`.
    pub fn end_poll(&self, id: Uuid) {
        let http = self.http().clone();
        self.message_write(
            format!("poll_end:{id}"),
            id,
            async move { http.end_poll(id).await },
            |s, m| s.apply_message(m),
        );
    }

    /// Creates a poll; its dialog waits for the answer. The same `nonce`
    /// creates it once, however often it is sent. Op key `poll_create`.
    pub fn create_poll(&self, channel: Uuid, poll: NewPoll, nonce: Uuid) {
        let op = "poll_create";
        let epoch = self.write(|s| {
            s.ops.insert(op.into(), OpState::Pending);
            s.epoch()
        });
        let http = self.http().clone();
        let this = self.clone();
        self.spawn(async move {
            let body = NewMessage {
                poll: Some(poll),
                nonce: Some(nonce),
                ..NewMessage::default()
            };
            let create = async {
                let sent = http.create_message(channel, &body).await?;
                this.write_in(epoch, |s| s.apply_message(sent.message));
                Ok(())
            };
            this.op_in(epoch, op, create).await;
        });
    }

    /// Forwards the message `of` to each target in turn, each followed by
    /// `comment` as a message of its own unless it is blank (GEL-151).
    /// What already went through is not sent again, so a retry sends only
    /// the rest. Op keys [`ForwardTarget::forward_op`] and
    /// [`ForwardTarget::comment_op`].
    pub fn forward_message(&self, of: Uuid, targets: Vec<ForwardTarget>, comment: &str) {
        let comment = comment.trim().to_owned();
        let (epoch, todo) = self.write(|s| {
            let mut start = |op: String| {
                let open = s.ops.get(&op) != Some(&OpState::Done);
                if open {
                    s.ops.insert(op, OpState::Pending);
                }
                open
            };
            let todo: Vec<_> = targets
                .into_iter()
                .map(|to| {
                    let forward = start(to.forward_op());
                    (to, forward, !comment.is_empty() && start(to.comment_op()))
                })
                .collect();
            if comment.is_empty() {
                // No comment this time: drop one that failed on an earlier try.
                for (to, ..) in &todo {
                    s.ops.remove(&to.comment_op());
                }
            }
            (s.epoch(), todo)
        });
        let http = self.http().clone();
        let this = self.clone();
        self.spawn(async move {
            for (to, forward, say) in todo {
                if forward {
                    let work = http.forward_message(to.channel, of, to.nonce);
                    if !this.forward_step(epoch, to, &to.forward_op(), work).await {
                        this.write_in(epoch, |s| s.ops.remove(&to.comment_op()));
                        continue;
                    }
                }
                if say {
                    let body = NewMessage {
                        content: comment.clone(),
                        nonce: Some(to.comment_nonce),
                        ..NewMessage::default()
                    };
                    let work = http.create_message(to.channel, &body);
                    this.forward_step(epoch, to, &to.comment_op(), work).await;
                }
            }
        });
    }

    /// Sends one message of a forward and shows it; whether it went through.
    async fn forward_step(
        &self,
        epoch: u64,
        to: ForwardTarget,
        op: &str,
        work: impl Future<Output = Result<Sent, ApiError>>,
    ) -> bool {
        let work = self.post_and_show(epoch, to.channel, work);
        self.op_in(epoch, op, work).await.is_some()
    }

    /// Awaits a message `work` posts in `channel` and shows it there.
    async fn post_and_show(
        &self,
        epoch: u64,
        channel: Uuid,
        work: impl Future<Output = Result<Sent, ApiError>>,
    ) -> Result<Sent, ApiError> {
        let sent = work.await;
        match &sent {
            Ok(sent) => {
                let request = self.write_in(epoch, |s| {
                    s.apply_message(sent.message.clone());
                    s.count_request_send(channel)
                });
                self.say_dropped(&sent.dropped_mentions);
                if request == Some(true) {
                    self.load_dm(channel);
                }
            }
            Err(error) if error.code() == "blocked" => self.blocks_changed(),
            Err(_) => {}
        }
        sent
    }

    /// Posts the invite `link` into the DM with a friend, opened or created
    /// first (GEL-123). Op key [`InviteSend::op`]. Once `dialog` is gone a
    /// failure is a toast.
    pub fn send_invite(&self, to: InviteSend, name: &str, link: &str, dialog: Weak<()>) {
        let op = to.op();
        let epoch = self.write(|s| {
            s.ops.insert(op.clone(), OpState::Pending);
            s.epoch()
        });
        let http = self.http().clone();
        let this = self.clone();
        let (name, link) = (name.to_owned(), link.to_owned());
        self.spawn(async move {
            let send = async {
                let dm = http.open_dm(to.friend).await?;
                let channel = dm.id;
                this.write_in(epoch, |s| s.put_dm(dm));
                let body = NewMessage {
                    content: link,
                    nonce: Some(to.nonce),
                    ..NewMessage::default()
                };
                this.post_and_show(epoch, channel, http.create_message(channel, &body))
                    .await
            };
            if this.op_in(epoch, &op, send).await.is_some() || dialog.strong_count() > 0 {
                return;
            }
            let failed = this.with_state(|s| match s.op(&op) {
                Some(OpState::Failed(error)) if s.epoch() == epoch => Some(
                    gelabber_i18n::servers::invite_not_sent_to(&name, error.said()),
                ),
                _ => None,
            });
            if let Some(failed) = failed {
                this.notify(Notice::Error(failed));
            }
        });
    }

    /// A moderator takes reactions off a message (GEL-149): `user`'s, or
    /// with `None` every reaction of `emoji`. Op key `react_remove:<id>`.
    pub fn remove_reactions(&self, id: Uuid, emoji: &str, user: Option<Uuid>) {
        let http = self.http().clone();
        let emoji = emoji.to_owned();
        self.message_write(
            format!("react_remove:{id}"),
            id,
            async move {
                match user {
                    Some(user) => http.remove_user_reaction(id, &emoji, user).await,
                    None => http.clear_reaction(id, &emoji).await,
                }
            },
            |s, m| s.apply_message(m),
        );
    }

    /// Removes a message's link previews for good (author or moderator).
    pub fn suppress_previews(&self, id: Uuid) {
        let http = self.http().clone();
        self.run(
            format!("previews:{id}"),
            async move { http.suppress_previews(id).await },
            |_, ()| {},
        );
    }

    // ---------------------------------------------------------------- read
}
