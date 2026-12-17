use crate::gateway::FocusClaim;
use crate::models::{ClientFrame, PresenceMode, ReadTarget};
use crate::store::Notice;
use crate::{Client, presence};
use std::time::{Duration, Instant};
use uuid::Uuid;

const TYPING_REFRESH: Duration = Duration::from_millis(3_000);
const TICK: Duration = Duration::from_millis(400);

impl Client {
    /// Marks a conversation read up to its newest message.
    pub fn mark_read(&self, channel: Uuid) {
        let this = self.clone();
        self.spawn(async move { this.mark_read_now(channel).await });
    }

    async fn mark_read_now(&self, channel: Uuid) {
        // A voice channel has a chat to read too (GEL-211).
        let known = self.with_state(|s| s.dm(channel).is_some() || s.channel(channel).is_some());
        if !known {
            return;
        }
        let epoch = self.epoch();
        let result = self.http().mark_read(channel, None).await;
        self.write_in(epoch, |s| {
            let failed = result.is_err();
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

    /// "Als gelesen markieren" on a server.
    pub fn mark_server_read(&self, server: Uuid) {
        self.mark_target_read(format!("read:{server}"), ReadTarget::Server(server));
    }

    /// A row menu's "Als gelesen markieren" (GEL-195): op key `read:<id>`,
    /// or `read_all` for every conversation, whose failure is a toast;
    /// `done` shows once it went through.
    pub fn mark_read_from_menu(&self, target: ReadTarget, done: Option<Notice>) {
        let op = match target {
            ReadTarget::Conversation(id) | ReadTarget::Server(id) => format!("read:{id}"),
            ReadTarget::All(_) => "read_all".to_owned(),
        };
        self.mark_target_read_then(op, target, done);
    }

    /// Marks `target` read under the op key `op`: the notification dialog
    /// uses one without a toast and shows the failure itself.
    pub fn mark_target_read(&self, op: impl Into<String>, target: ReadTarget) {
        self.mark_target_read_then(op.into(), target, None);
    }

    fn mark_target_read_then(&self, op: String, target: ReadTarget, done: Option<Notice>) {
        let http = self.http().clone();
        match target {
            ReadTarget::Conversation(channel) => self.run_then(
                op,
                async move { http.mark_read(channel, None).await },
                move |s, row| {
                    s.apply_read_states(vec![row]);
                    if s.channels.contains_key(&channel) {
                        s.channel_mut(channel).read_failed = false;
                    }
                },
                done,
            ),
            ReadTarget::Server(server) => self.run_then(
                op,
                async move { http.mark_server_read(server).await },
                |s, rows| s.apply_read_states(rows),
                done,
            ),
            ReadTarget::All(scope) => self.run_then(
                op,
                async move { http.mark_all_read(scope).await },
                |s, rows| s.apply_read_states(rows),
                done,
            ),
        }
    }

    // ------------------------------------------------------------------ DMs

    /// Opens (or creates) the DM with a user and shows it. Op key `dm`.
    pub fn start_dm(&self, user: Uuid) {
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            if let Some(dm) = this.op("dm", http.open_dm(user)).await {
                let id = dm.id;
                this.write(|s| {
                    if s.dm(id).is_none() {
                        s.dms.insert(0, dm);
                    }
                });
                this.open_conversation(None, id);
            }
        });
    }

    pub fn load_profile(&self, user: Uuid) {
        let http = self.http().clone();
        self.run(
            format!("profile:{user}"),
            async move { http.user_profile(user).await },
            move |s, p| {
                s.profiles.insert(user, p);
            },
        );
    }

    // ---------------------------------------------------------- live input

    /// Composer text changed (`useTypingInput`): announces typing once and
    /// keeps it fresh every 3 s; empty text stops it. No state lock.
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
            if s.dm(channel).is_some() {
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
            (local.presence.window_input(Instant::now()), local.focused)
        };
        if let Some(st) = send {
            self.send_frame(ClientFrame::Presence { st: Some(st) });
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

    /// Typing expiry, typing refresh and the idle timer, every 400 ms.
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
                .any(|m| m.values().any(|until| *until <= now))
        });
        if expired {
            self.write(|s| s.prune_typing(now));
        }
        // In a voice channel and able to hear it: never away (#566).
        let in_call = self.with_state(|s| s.voice_self.channel.is_some() && !s.voice_self.deafened);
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
            let presence = local.presence.tick(now, in_call).or(back);
            (refresh, presence, local.focused)
        };
        if let Some((s, c)) = refresh {
            self.send_frame(ClientFrame::Typing { s, c, on: true });
        }
        if let Some(st) = presence {
            self.send_frame(ClientFrame::Presence { st: Some(st) });
        }
        // The window leaves the front five minutes after its last input.
        self.update_front(focused);
    }

    // --------------------------------------------------------------- voice
}
