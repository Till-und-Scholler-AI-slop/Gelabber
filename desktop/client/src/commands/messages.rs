use crate::Client;
use crate::http::ApiError;
use crate::models::{DroppedMention, NewMessage, PickedGif, PresignRequest, ReplyTo};
use crate::outbox::Delivery;
use crate::store::{
    Notice, OpState, OutgoingFile, PendingMessage, SendError, SendStage, SendStatus, State,
};
use uuid::Uuid;

impl Client {
    /// Sends text, optionally as a reply. A pending row with a fresh nonce
    /// shows at once and is swapped for the server's message.
    pub fn send_message(&self, channel: Uuid, text: &str, reply: Option<ReplyTo>) {
        self.send_with(channel, text, reply, None, Vec::new());
    }

    /// Text and files (uploaded one after another, then bound).
    pub fn send_files(
        &self,
        channel: Uuid,
        text: &str,
        files: Vec<OutgoingFile>,
        reply: Option<ReplyTo>,
    ) {
        self.send_with(channel, text, reply, None, files);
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
    ) {
        if text.trim().is_empty() && gif.is_none() && files.is_empty() {
            return;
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
    }

    /// Changes the pending row `nonce` of `channel`, if it is still there
    /// (the live event may have confirmed it meanwhile).
    fn update_pending(
        &self,
        epoch: u64,
        channel: Uuid,
        nonce: Uuid,
        f: impl FnOnce(&mut PendingMessage),
    ) {
        self.write_in(epoch, |s| {
            if let Some(row) = s
                .channel_mut(channel)
                .pending
                .iter_mut()
                .find(|p| p.nonce == nonce)
            {
                f(row);
            }
        });
    }

    /// Uploads the files one after another (a retry continues after those
    /// that arrived), then binds them: each stage is kept on the row, so a
    /// failure names where it stopped (`sendMessageAttempt`). A send the
    /// missing connection stopped is queued and goes again by itself.
    pub(crate) async fn deliver(&self, pending: PendingMessage) -> Delivery {
        let epoch = self.epoch();
        let http = self.http().clone();
        let (channel, nonce) = (pending.channel_id, pending.nonce);
        let mut ids = pending.uploaded.clone();
        let mut failure = None;
        if pending.gif.is_none() {
            for file in pending.files.iter().skip(ids.len()) {
                self.update_pending(epoch, channel, nonce, |p| p.stage = SendStage::Presign);
                let request = PresignRequest {
                    filename: file.filename.clone(),
                    content_type: file.content_type.clone(),
                    size: file.data.len() as i64,
                };
                let presigned = match http.presign_attachment(channel, &request).await {
                    Ok(presigned) => presigned,
                    Err(error) => {
                        failure = Some((SendStage::Presign, error));
                        break;
                    }
                };
                self.update_pending(epoch, channel, nonce, |p| p.stage = SendStage::Upload);
                let put = http
                    .put_upload(
                        &presigned.upload_url,
                        &presigned.headers,
                        file.data.as_ref().clone(),
                    )
                    .await;
                if let Err(error) = put {
                    failure = Some((SendStage::Upload, error));
                    break;
                }
                ids.push(presigned.attachment.id);
                let uploaded = ids.clone();
                self.update_pending(epoch, channel, nonce, |p| {
                    p.arrived = p.arrived.max(uploaded.len());
                    p.uploaded = uploaded;
                });
            }
        }
        let result = match failure {
            Some(failure) => Err(failure),
            None => {
                self.update_pending(epoch, channel, nonce, |p| p.stage = SendStage::Bind);
                let attachment_descriptions = pending
                    .files
                    .iter()
                    .zip(&ids)
                    .filter_map(|(file, id)| {
                        let text = file.description.as_deref()?.trim();
                        (!text.is_empty()).then(|| (*id, text.to_owned()))
                    })
                    .collect();
                let body = NewMessage {
                    content: pending.content.clone(),
                    attachment_ids: pending.gif.is_none().then_some(ids),
                    attachment_descriptions,
                    gif: pending.gif.as_ref().map(|g| g.pick.clone()),
                    reply_to: pending.reply.map(|r| r.id),
                    reply_mention: pending.reply.map(|r| r.mention),
                    nonce: Some(nonce),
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
                    s.channel_mut(channel).pending.retain(|p| p.nonce != nonce);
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
                let status = SendStatus::after(error, chrono::Utc::now());
                let queued = status == SendStatus::Queued;
                self.update_pending(epoch, channel, nonce, |row| {
                    row.stage = stage;
                    if rejected {
                        row.uploaded.clear();
                    }
                    row.status = status;
                });
                if queued {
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
    /// its conversation.
    pub fn retry_send(&self, channel: Uuid, nonce: Uuid) {
        let this = self.clone();
        self.spawn(async move {
            let retry = this.write(|s| {
                let behind = s.queue_ahead(channel);
                let row = s.channel_mut(channel).pending.iter_mut().find(|p| {
                    p.nonce == nonce
                        && matches!(p.status, SendStatus::Failed(SendError::Request { .. }))
                })?;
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
        let this = self.clone();
        self.spawn(async move {
            let epoch = this.epoch();
            match this.op(&op, work).await {
                Some(value) => {
                    this.write_in(epoch, |s| apply(s, value));
                }
                None => {
                    // Gone on the server: the newer-than-the-page rule of a
                    // refetch would keep the row, so it goes here.
                    let gone = this.with_state(|s| {
                        matches!(s.op(&op), Some(OpState::Failed(e)) if e.code() == "not_found")
                    });
                    if let Some(channel) = channel
                        && this.epoch() == epoch
                    {
                        if gone {
                            this.write_in(epoch, |s| s.apply_delete(channel, id));
                        }
                        this.load_latest(channel, epoch).await;
                    }
                }
            }
        });
    }

    /// One notice naming each instance cap the server applied to a
    /// message just sent or edited (GEL-154); none without one.
    fn say_dropped(&self, dropped: &[DroppedMention]) {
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
    pub fn edit_message(&self, id: Uuid, content: &str) {
        let http = self.http().clone();
        let content = content.to_owned();
        let this = self.clone();
        self.message_write(
            format!("edit:{id}"),
            id,
            async move {
                let sent = http.edit_message(id, &content).await?;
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
