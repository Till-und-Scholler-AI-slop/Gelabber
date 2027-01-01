use crate::api::READ_RESTORE_MAX;
use crate::gateway::FocusClaim;
use crate::http::ApiError;
use crate::models::{ClientFrame, PresenceMode, ReadPosition, ReadState, ReadTarget};
use crate::store::{Notice, OpState, State, Undo, profile_op};
use crate::{Client, presence};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

const TYPING_REFRESH: Duration = Duration::from_millis(3_000);
const TICK: Duration = Duration::from_millis(400);

impl Client {
    /// Marks a conversation read up to its newest message.
    pub fn mark_read(&self, channel: Uuid) {
        let this = self.clone();
        self.spawn(async move { this.mark_read_to(channel, None).await });
    }

    /// Marks a conversation read up to the newest message held of it, which
    /// its list shows: one that the server has and this client does not
    /// know of yet stays unread.
    pub fn mark_seen(&self, channel: Uuid) {
        let newest = self.with_state(|s| {
            let rows = s.messages(channel)?.latest();
            rows.last().map(|m| m.id)
        });
        let Some(newest) = newest else { return };
        let this = self.clone();
        self.spawn(async move { this.mark_read_to(channel, Some(newest)).await });
    }

    async fn mark_read_to(&self, channel: Uuid, message: Option<Uuid>) {
        // A voice channel has a chat to read too (GEL-211).
        let known = self.with_state(|s| s.is_conversation(channel) || s.channel(channel).is_some());
        if !known {
            return;
        }
        let epoch = self.epoch();
        let result = self.http().mark_read(channel, message).await;
        self.write_in(epoch, |s| {
            // Deleted meanwhile: the list marks the one before it.
            let gone = |e: &ApiError| message.is_some() && e.is_gone();
            let failed = result.as_ref().is_err_and(|e| !gone(e));
            if let Ok(row) = result {
                s.apply_read_states(vec![row]);
            }
            if failed || s.channels.contains_key(&channel) {
                s.channel_mut(channel).read_failed = failed;
            }
        });
    }

    /// "Als gelesen markieren" on one conversation (a row menu): op key
    /// `read:<id>`, whose failure is a toast, as the web's `notifyError`
    /// there. Reading it marks it by itself.
    pub fn mark_conversation_read(&self, channel: Uuid) {
        self.mark_target_read(format!("read:{channel}"), ReadTarget::Conversation(channel));
    }

    /// "Als gelesen markieren" from a menu, the quick switcher or Shift+Esc
    /// (GEL-195, GEL-225): op key `read:<id>`, or `read_all` for every
    /// conversation, whose failure is a toast. Once it went through, `text`
    /// shows with "Rückgängig", which puts back the read positions it
    /// moved.
    pub fn mark_read_with_undo(&self, target: ReadTarget, text: String) {
        let op = match target {
            ReadTarget::Conversation(id)
            | ReadTarget::Server(id)
            | ReadTarget::Category(id)
            | ReadTarget::Forum(id) => format!("read:{id}"),
            ReadTarget::All(_) => "read_all".to_owned(),
        };
        let before = self.with_state(|s| s.read.clone());
        self.mark_target_read_then(op, target, move |rows| {
            Some(Notice::Undoable {
                text,
                undo: Undo::Read(moved_from(&before, rows)),
            })
        });
    }

    /// Marks `target` read under the op key `op`: the notification dialog
    /// uses one without a toast and shows the failure itself.
    pub fn mark_target_read(&self, op: impl Into<String>, target: ReadTarget) {
        self.mark_target_read_then(op.into(), target, |_| None);
    }

    /// `done` gets the answered rows before they are applied and returns
    /// the notice to show.
    fn mark_target_read_then(
        &self,
        op: String,
        target: ReadTarget,
        done: impl FnOnce(&[ReadState]) -> Option<Notice> + Send + 'static,
    ) {
        let http = self.http().clone();
        let channel = match target {
            ReadTarget::Conversation(channel) => Some(channel),
            _ => None,
        };
        self.run_then(
            op,
            async move {
                match target {
                    ReadTarget::Conversation(channel) => {
                        http.mark_read(channel, None).await.map(|row| vec![row])
                    }
                    ReadTarget::Server(server) => http.mark_server_read(server).await,
                    ReadTarget::Category(category) => http.mark_category_read(category).await,
                    ReadTarget::Forum(forum) => http.mark_forum_read(forum).await,
                    ReadTarget::All(scope) => http.mark_all_read(scope).await,
                }
            },
            move |s, rows| {
                let notice = done(&rows);
                s.apply_read_states(rows);
                if let Some(channel) = channel.filter(|c| s.channels.contains_key(c)) {
                    s.channel_mut(channel).read_failed = false;
                }
                notice
            },
        );
    }

    /// A notice's "Rückgängig" after a mark read (GEL-225): the positions
    /// go back as they were, op key `read_restore`, whose failure is a
    /// toast. With nothing to put back it does nothing.
    pub fn restore_read(&self, positions: &[ReadPosition]) {
        for chunk in positions.chunks(READ_RESTORE_MAX) {
            let http = self.http().clone();
            let chunk = chunk.to_vec();
            self.run(
                "read_restore",
                async move { http.restore_read(&chunk).await },
                |s, rows| s.take_read_states(rows),
            );
        }
    }

    /// "Als ungelesen markieren" (GEL-225): `message` and everything after
    /// it count as unread again. Op key `unread:<channel>`, whose failure
    /// is a toast.
    pub fn mark_unread(&self, channel: Uuid, message: Uuid) {
        let http = self.http().clone();
        self.run(
            format!("unread:{channel}"),
            async move { http.mark_unread(channel, message).await },
            |s, row| s.take_read_states(vec![row]),
        );
    }

    // ------------------------------------------------------------------ DMs

    /// Opens (or creates) the DM with a user and shows it. Op key `dm`.
    pub fn start_dm(&self, user: Uuid) {
        let op = self.begin("dm");
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            if let Some(dm) = this.op(&op, http.open_dm(user)).await {
                let id = dm.id;
                this.write(|s| {
                    if s.dm(id).is_none() {
                        s.put_dm(dm);
                    }
                });
                this.open_conversation(None, id);
            }
        });
    }

    /// "Anpinnen" or "Abpinnen" (GEL-282): the answer puts the DM where the
    /// list's order has it. Op key `dm_pin:<id>` or `dm_unpin:<id>`, whose
    /// failure is a toast.
    pub fn pin_dm(&self, dm: Uuid, pinned: bool) {
        let http = self.http().clone();
        let op = if pinned { "dm_pin" } else { "dm_unpin" };
        self.run(
            format!("{op}:{dm}"),
            async move { http.pin_dm(dm, pinned).await },
            |s, dm| s.put_dm(dm),
        );
    }

    /// "Unterhaltung schließen" (GEL-282): the DM leaves the list at once.
    /// Once closed, `text` shows with "Rückgängig" ([`Self::reopen_dm`]);
    /// a failure puts it back and is a toast (op key `dm_close:<id>`).
    pub fn close_dm(&self, dm: Uuid, text: String) {
        let epoch = self.epoch();
        // A group is left, never closed (GEL-311).
        let Some(Some(closed)) = self.write_in(epoch, |s| {
            s.dm(dm).is_some().then(|| s.take_dm(dm)).flatten()
        }) else {
            return;
        };
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            let key = format!("dm_close:{dm}");
            if this.op_in(epoch, &key, http.close_dm(dm)).await.is_some() {
                if let Some(closed) = closed.as_dm() {
                    let undo = Undo::ClosedDm {
                        peer: closed.peer.id,
                    };
                    this.notify(Notice::Undoable { text, undo });
                }
            } else {
                this.write_in(epoch, |s| s.put_dm(closed));
            }
        });
    }

    /// Brings a closed DM back into the list (GEL-282): `POST /api/dms`
    /// with its peer. Op key `dm`.
    pub fn reopen_dm(&self, peer: Uuid) {
        let http = self.http().clone();
        self.run("dm", async move { http.open_dm(peer).await }, |s, dm| {
            s.put_dm(dm)
        });
    }

    /// `GET /api/users/{id}`, inside `server` with what they show there
    /// (GEL-94). Op key [`profile_op`]; one read at a time.
    /// The held profile shows until the answer. An answer from before a
    /// change ([`Self::reread_profile`]) is read again instead of shown. A
    /// profile that cannot be read goes: its owner may have limited it.
    pub fn load_profile(&self, user: Uuid, server: Option<Uuid>) {
        let (of, op) = ((user, server), profile_op(user, server));
        let epoch = self.write(|s| {
            if matches!(s.op(&op), Some(OpState::Pending)) {
                return None;
            }
            s.ops.insert(op.clone(), OpState::Pending);
            Some(s.epoch)
        });
        let Some(epoch) = epoch else { return };
        let this = self.clone();
        self.spawn(async move {
            loop {
                if this
                    .write_in(epoch, |s| s.profiles_outdated.remove(&of))
                    .is_none()
                {
                    return;
                }
                match this.http().user_profile(user, server).await {
                    Ok(profile) => {
                        let current = this.write_in(epoch, |s| {
                            if s.profiles_outdated.contains(&of) {
                                return false;
                            }
                            s.profiles.insert(of, profile);
                            s.ops.insert(op.clone(), OpState::Done);
                            true
                        });
                        if current != Some(false) {
                            return;
                        }
                    }
                    Err(error) => {
                        if this.write_in(epoch, |s| s.profiles.remove(&of)).is_some() {
                            this.fail_op(&op, error);
                        }
                        return;
                    }
                }
            }
        });
    }

    /// Reads `user`'s loaded or loading profiles again after a change to
    /// them.
    pub(crate) fn reread_profile(&self, user: Uuid) {
        let held: Vec<Option<Uuid>> = self.write(|s| {
            let held: Vec<_> = std::iter::once(None)
                .chain(s.server_details.keys().copied().map(Some))
                .filter(|server| {
                    s.profiles.contains_key(&(user, *server))
                        || matches!(s.op(&profile_op(user, *server)), Some(OpState::Pending))
                })
                .collect();
            s.profiles_outdated
                .extend(held.iter().map(|server| (user, *server)));
            held
        });
        for server in held {
            self.load_profile(user, server);
        }
    }

    // ---------------------------------------------------------- live input

    /// Composer text changed (`useTypingInput`): announces typing once and
    /// keeps it fresh every 3 s; empty text stops it.
    pub fn typing_input(&self, channel: Uuid, text: &str) {
        if text.is_empty() {
            self.stop_typing();
            return;
        }
        // Invisible (#590): nobody is to see you type.
        if self.with_state(|s| s.presence_mode_now() == PresenceMode::Invisible) {
            return;
        }
        let server = self.with_state(|s| {
            if s.is_conversation(channel) {
                Some(channel)
            } else {
                s.channel(channel).and_then(|c| c.server_id)
            }
        });
        let Some(server) = server else {
            return;
        };
        let start = {
            let mut local = self.inner.local.lock();
            if local.typing.is_some_and(|(_, c)| c == channel) {
                false
            } else {
                local.typing = Some((server, channel));
                local.typing_sent = Some(Instant::now());
                true
            }
        };
        if start {
            self.send_frame(ClientFrame::Typing {
                s: server,
                c: channel,
                on: true,
            });
        }
    }

    /// Message sent, text cleared or conversation left.
    pub fn stop_typing(&self) {
        let target = {
            let mut local = self.inner.local.lock();
            local.typing_sent = None;
            local.typing.take()
        };
        if let Some((s, c)) = target {
            self.send_frame(ClientFrame::Typing { s, c, on: false });
        }
    }

    /// Pointer or key input in the window (`useIdlePresence`): active again
    /// after idle, otherwise a presence pulse at most every 10 s.
    pub fn activity(&self) {
        let (send, front) = {
            let mut local = self.inner.local.lock();
            let st = local.presence.window_input(Instant::now());
            let frame = st.map(|st| local.presence.frame(st));
            (frame, local.focused)
        };
        if let Some(frame) = send {
            self.send_frame(frame);
        }
        self.update_front(front);
    }

    /// The window gained or lost focus/visibility. Gaining it refetches a
    /// stale server list and detail, as the web does on focus.
    pub fn set_focused(&self, focused: bool) {
        let gained = !std::mem::replace(&mut self.inner.local.lock().focused, focused) && focused;
        self.update_front(focused);
        if gained {
            let server = self.with_state(|s| s.view.server);
            self.refresh_if_stale(server);
        }
    }

    fn update_front(&self, focused: bool) {
        {
            let mut local = self.inner.local.lock();
            local.in_front = focused && !local.presence.window_idle(Instant::now());
        }
        self.sync_focus();
    }

    /// Whether the app shows system notifications for messages (its
    /// setting): while it does, the account's browser tabs leave them to it
    /// (GEL-125).
    pub fn set_notifies(&self, on: bool) {
        self.inner.local.lock().notifies = on;
        self.sync_focus();
    }

    /// The voice channel on the page whose chat is closed, if any: the page
    /// then shows no conversation (GEL-510, `useViewedConversation` on the
    /// web), so the account's other notifiers (`nf`) do not take that chat
    /// as read here.
    pub fn set_closed_voice_chat(&self, channel: Option<Uuid>) {
        self.inner.local.lock().closed_chat = channel;
        self.sync_focus();
    }

    /// What [`Self::set_closed_voice_chat`] last set.
    pub fn closed_voice_chat(&self) -> Option<Uuid> {
        self.inner.local.lock().closed_chat
    }

    /// Hands the gateway the focus claim when it changed: in front, the
    /// conversation shown, notifications on (GEL-125). A voice channel
    /// whose chat is closed shows none (GEL-510).
    fn sync_focus(&self) {
        let shown = self.with_state(|s| s.view.channel);
        let claim = {
            let mut local = self.inner.local.lock();
            let channel = shown.filter(|c| local.closed_chat != Some(*c));
            let claim = FocusClaim {
                on: local.in_front,
                channel,
                notifies: local.notifies,
            };
            if local.claimed == Some(claim) {
                return;
            }
            local.claimed = Some(claim);
            claim
        };
        if let Some(gateway) = self.gateway() {
            gateway.set_focus(claim);
        }
    }

    /// Typing expiry, typing refresh, the idle timer and old preview
    /// pictures of Lives, every 400 ms.
    pub(crate) fn start_ticker(&self) {
        let weak = self.weak();
        self.runtime().spawn(async move {
            let mut tick = tokio::time::interval(TICK);
            loop {
                tick.tick().await;
                let Some(client) = Client::from_weak(&weak) else {
                    return;
                };
                client.on_tick();
            }
        });
    }

    fn on_tick(&self) {
        let now = Instant::now();
        let expired = self.with_state(|s| {
            s.typing
                .values()
                .any(|m| m.values().any(|typist| typist.until <= now))
        });
        if expired {
            self.write(|s| s.prune_typing(now));
        }
        if self.with_state(|s| s.live_pictures_old(now)) {
            self.write(|s| s.drop_old_live_pictures(now));
        }
        self.drop_old_board_cursors(now);
        let in_call = self.with_state(State::call_keeps_online);
        let system_input = presence::system_last_input();
        let (refresh, presence, focused) = {
            let mut local = self.inner.local.lock();
            let refresh = match (local.typing, local.typing_sent) {
                (Some(target), Some(sent)) if now - sent >= TYPING_REFRESH => {
                    local.typing_sent = Some(now);
                    Some(target)
                }
                _ => None,
            };
            let back = system_input.and_then(|at| local.presence.system_input(at, now));
            let st = local.presence.tick(now, in_call).or(back);
            let presence = st.map(|st| local.presence.frame(st));
            (refresh, presence, local.focused)
        };
        if let Some((s, c)) = refresh {
            self.send_frame(ClientFrame::Typing { s, c, on: true });
        }
        if let Some(frame) = presence {
            self.send_frame(frame);
        }
        // The window leaves the front five minutes after its last input.
        self.update_front(focused);
    }
}

/// The read positions a mark read moved away from (GEL-225): each answered
/// row's position as `before` held it, or none when the account joined
/// the conversation since. A conversation `before` has no row for is left
/// out.
fn moved_from(before: &HashMap<Uuid, ReadState>, after: &[ReadState]) -> Vec<ReadPosition> {
    after
        .iter()
        .filter_map(|row| {
            let old = before.get(&row.channel_id)?;
            let read_order = old
                .read_order
                .filter(|_| old.membership_at == row.membership_at);
            (read_order != row.read_order).then_some(ReadPosition {
                channel_id: row.channel_id,
                read_order,
            })
        })
        .collect()
}
