use crate::Client;
use std::time::Duration;

use crate::gateway::{GatewayEvent, GatewayStatus};
use crate::models::{
    ClientFrame, LiveLimit, RemovalReason, ServerFrame, SigFrame, SigKind, TrackKind,
};
use crate::store::{Notice, VoiceSelf};
use uuid::Uuid;

/// The joins that got lost with the server's Redis go again over this time.
const REJOIN_SPREAD: Duration = Duration::from_secs(1);

/// The op of [`Client::answer_call`].
pub fn call_answer_op(conversation: Uuid) -> String {
    format!("call_answer:{conversation}")
}

impl Client {
    /// Takes a seat in a voice channel on the gateway (presence only; the
    /// media connection is separate). Leaves another seat first.
    pub fn voice_join(&self, server: Uuid, channel: Uuid) {
        self.voice_join_flags(server, channel, None, false, false);
    }

    /// [`Self::voice_join`] with the flags to take into the channel: the
    /// mute choice (which undeafening returns to) and deafen; `None` keeps
    /// the current ones. `take_over` ("Auf dieses Gerät wechseln", GEL-304) has the
    /// gateway drop the seats of the account's other devices; only this
    /// join frame says so, not the ones a new socket sends again. The same
    /// goes for `ring` ("Anrufen", GEL-322), which rings the others of a
    /// conversation.
    pub fn voice_join_flags(
        &self,
        server: Uuid,
        channel: Uuid,
        flags: Option<(bool, bool)>,
        take_over: bool,
        ring: bool,
    ) {
        self.voice_queue(move |this| {
            let mut current = this.with_state(|s| s.voice_self);
            if let Some((muted, deafened)) = flags {
                current.muted = muted || deafened;
                current.deafened = deafened;
                this.inner.local.lock().muted_before_deafen = muted;
            }
            if let (Some(s), Some(c)) = (current.server, current.channel)
                && (s, c) != (server, channel)
            {
                this.send_frame(ClientFrame::Sig {
                    t: SigKind::L,
                    s,
                    c,
                    k: None,
                    on: None,
                    o: None,
                    x: false,
                    ring: false,
                    seat: None,
                    r: None,
                });
            }
            let me = this.with_state(|s| s.me().map(|u| u.id));
            let announced = this.announced_mute(&current);
            this.write(|s| {
                s.call_answers = None;
                s.voice_self = VoiceSelf {
                    server: Some(server),
                    channel: Some(channel),
                    ..current
                };
                if let Some(me) = me {
                    // A moderator's mute and deafen hold in the whole
                    // server (GEL-145): the gateway's echo says them again.
                    let held = s.voice.get(&server).and_then(|r| r.get(&me)).copied();
                    s.apply_sig(&SigFrame {
                        c: Some(channel),
                        u: Some(me),
                        m: Some(announced),
                        d: Some(current.deafened),
                        sm: held.is_some_and(|o| o.moderator_muted),
                        sd: held.is_some_and(|o| o.moderator_deafened),
                        ..SigFrame::new(SigKind::J, server)
                    });
                }
            });
            this.sync_topics();
            this.send_join_frames(take_over, ring);
        });
    }

    /// The account took its call to another device (`vm`, GEL-304): the
    /// gateway dropped this socket's seat already, so it goes here without
    /// a leave, and a notice says why. The roster follows
    /// the gateway's frames: the account may still sit in that channel.
    pub(super) fn voice_moved(&self) {
        self.voice_queue(move |this| {
            let seated = this.write(|s| {
                s.voice_moved = true;
                let seated = s.voice_self.channel.is_some();
                s.voice_self = VoiceSelf {
                    muted: s.voice_self.muted,
                    deafened: s.voice_self.deafened,
                    ..VoiceSelf::default()
                };
                seated
            });
            if seated {
                this.sync_topics();
                this.notify(Notice::Info(gelabber_i18n::voice::call_moved_away().into()));
            }
        });
    }

    /// "Beitreten" or "Später" on a ring into `channel` (GEL-202): its
    /// notice goes here and, through the server, on the account's other
    /// devices. The caller is not told. Should the request fail, the notice
    /// there goes by itself after two minutes.
    pub fn answer_ring(&self, channel: Uuid) {
        self.write(|s| s.ring_over(channel));
        let this = self.clone();
        self.spawn(async move {
            let _ = this.http().answer_ring(channel).await;
        });
    }

    /// "Annehmen" or "Ablehnen" on a call in `conversation` (GEL-322): it
    /// rings no longer, here and on the account's other devices. The op is
    /// `call_answer:{id}`; a call taken is joined once the server says that
    /// it still rang.
    pub fn answer_call(&self, conversation: Uuid, accept: bool) {
        self.write(|s| s.ring_over(conversation));
        let this = self.clone();
        self.run(
            call_answer_op(conversation),
            async move { this.http().answer_call(conversation, accept).await },
            |_, ()| (),
        );
    }

    /// A moderator took this socket's seat in `channel` (`vr`, GEL-145):
    /// the gateway dropped it already, so it goes here without a leave,
    /// and a notice says so; with `to` the call joins there next. A frame
    /// for a seat this device no longer holds changes nothing.
    /// Moved as idle to the AFK channel (GEL-198), the user is away at once.
    pub(super) fn voice_removed(
        &self,
        server: Uuid,
        channel: Uuid,
        to: Option<Uuid>,
        reason: Option<RemovalReason>,
    ) {
        self.voice_queue(move |this| {
            let named = this.write(|s| {
                if (s.voice_self.server, s.voice_self.channel) != (Some(server), Some(channel)) {
                    return None;
                }
                s.voice_self = VoiceSelf {
                    muted: s.voice_self.muted,
                    deafened: s.voice_self.deafened,
                    ..VoiceSelf::default()
                };
                let name = s
                    .channel(to.unwrap_or(channel))
                    .map(|c| c.name().to_owned())
                    .unwrap_or_else(|| gelabber_i18n::voice::call_voice_channel().to_owned());
                Some(name)
            });
            let Some(name) = named else { return };
            this.sync_topics();
            if reason == Some(RemovalReason::CallClosed) {
                this.notify(Notice::Info(gelabber_i18n::voice::call_closed().into()));
                return;
            }
            let idle = reason == Some(RemovalReason::Afk);
            if idle {
                let away = this.inner.local.lock().presence.moved_idle();
                this.send_frame(away);
            }
            use gelabber_i18n::voice;
            this.notify(Notice::Info(match to {
                Some(_) if idle => voice::call_moved_idle(&name),
                Some(_) => voice::moderator_moved_you(&name),
                None => voice::moderator_disconnected_you(&name),
            }));
        });
    }

    /// Sets the status of a voice channel (GEL-162), or clears it with a
    /// blank one. The server tells everyone, or refuses it (a notice).
    pub fn set_voice_status(&self, server: Uuid, channel: Uuid, text: &str) {
        if self.with_state(|s| s.gateway) != GatewayStatus::Open {
            self.notify(Notice::Info(
                gelabber_i18n::voice::call_status_refused().into(),
            ));
            return;
        }
        let text = text.trim();
        self.send_frame(ClientFrame::VoiceStatus {
            s: server,
            c: channel,
            text: (!text.is_empty()).then(|| text.to_owned()),
        });
    }

    /// Moves to a free seat of the room view (GEL-205). The server tells
    /// everyone in the channel, or refuses it.
    pub fn take_seat(&self, server: Uuid, channel: Uuid, seat: u8) {
        if self.with_state(|s| s.gateway) != GatewayStatus::Open {
            self.notify(Notice::Info(
                gelabber_i18n::voice::room_seat_refused().into(),
            ));
            return;
        }
        self.send_frame(ClientFrame::Sig {
            t: SigKind::Seat,
            s: server,
            c: channel,
            k: None,
            on: None,
            o: None,
            x: false,
            ring: false,
            seat: Some(seat),
            r: None,
        });
    }

    /// The join frame has no mute fields: `m`/`d` follow when set.
    pub(super) fn send_join_frames(&self, take_over: bool, ring: bool) {
        let me = self.with_state(|s| s.voice_self);
        let (Some(s), Some(c)) = (me.server, me.channel) else {
            return;
        };
        {
            let mut join = self.inner.pending_join.lock();
            join.turn += 1;
            join.waiting = true;
            join.lost = false;
        }
        let sig = |t, on| ClientFrame::Sig {
            t,
            s,
            c,
            k: None,
            on,
            o: None,
            x: take_over && t == SigKind::J,
            ring: ring && t == SigKind::J,
            seat: None,
            r: None,
        };
        self.send_frame(sig(SigKind::J, None));
        if self.announced_mute(&me) {
            self.send_frame(sig(SigKind::M, Some(true)));
        }
        if me.deafened {
            self.send_frame(sig(SigKind::D, Some(true)));
        }
    }

    /// The server confirmed the own seat.
    pub(super) fn join_confirmed(&self, sig: &SigFrame) {
        let mine = sig.t == SigKind::J
            && self.with_state(|s| {
                let seat = (s.voice_self.server, s.voice_self.channel);
                sig.u.is_some() && sig.u == s.me().map(|me| me.id) && seat == (Some(sig.s), sig.c)
            });
        if mine {
            let mut join = self.inner.pending_join.lock();
            join.waiting = false;
            join.lost = false;
        }
    }

    /// The server failed on a frame it does not name: a join still
    /// unconfirmed may have been it.
    pub(super) fn join_lost(&self) {
        let mut join = self.inner.pending_join.lock();
        join.lost = join.waiting;
    }

    /// The join again, when it got lost and this device still has its call.
    fn repeat_lost_join(&self) {
        if std::mem::take(&mut self.inner.pending_join.lock().lost) {
            self.send_join_frames(false, false);
        }
    }

    /// The server lost its Redis, with every seat in it, and has it back. A
    /// join sent meanwhile went nowhere: it goes again within
    /// [`REJOIN_SPREAD`], not every call's at the same moment.
    pub(super) fn rejoin_after_resync(&self) {
        let turn = {
            let mut join = self.inner.pending_join.lock();
            if !join.waiting {
                return;
            }
            join.lost = true;
            join.turn
        };
        let before = self.seated_elsewhere();
        let (weak, timer) = (self.weak(), self.timer());
        self.runtime().spawn(async move {
            tokio::time::sleep(REJOIN_SPREAD.mul_f64(crate::gateway::jitter())).await;
            if let Some(this) = Client::from_weak(&weak) {
                this.voice_queue(move |this| {
                    let pending = {
                        let join = this.inner.pending_join.lock();
                        join.turn == turn && join.waiting
                    };
                    let seat = this.with_state(|s| s.voice_self);
                    let (true, Some(s), Some(c)) = (pending, seat.server, seat.channel) else {
                        return;
                    };
                    if !before && this.seated_elsewhere() {
                        // Joined on another device meanwhile, which only the
                        // roster tells: as if the gateway had said so.
                        this.on_gateway(GatewayEvent::Frame(ServerFrame::VoiceMoved { s, c }));
                    } else {
                        this.repeat_lost_join();
                    }
                });
            }
            drop(timer);
        });
    }

    fn seated_elsewhere(&self) -> bool {
        self.with_state(|s| {
            let here = s.voice_self.server.zip(s.voice_self.channel);
            s.seat_elsewhere(here).is_some()
        })
    }

    pub fn voice_leave(&self) {
        self.voice_queue(move |this| {
            let current = this.with_state(|s| s.voice_self);
            let (Some(s), Some(c)) = (current.server, current.channel) else {
                return;
            };
            this.send_frame(ClientFrame::Sig {
                t: SigKind::L,
                s,
                c,
                k: None,
                on: None,
                o: None,
                x: false,
                ring: false,
                seat: None,
                r: None,
            });
            let me = this.with_state(|st| st.me().map(|u| u.id));
            this.write(|st| {
                st.voice_self = VoiceSelf {
                    muted: current.muted,
                    deafened: current.deafened,
                    ..VoiceSelf::default()
                };
                if let Some(me) = me {
                    st.apply_sig(&SigFrame {
                        c: Some(c),
                        u: Some(me),
                        ..SigFrame::new(SigKind::L, s)
                    });
                }
            });
            this.sync_topics();
        });
    }

    /// Mute; unmuting while deafened also undeafens (`session.ts`), muting
    /// while deafened keeps the microphone closed after undeafening (a
    /// server that takes `speak` away, GEL-84).
    pub fn set_voice_muted(&self, muted: bool) {
        self.voice_queue(move |this| {
            let current = this.with_state(|s| s.voice_self);
            let deafened = current.deafened && muted;
            if deafened {
                this.inner.local.lock().muted_before_deafen = true;
            }
            this.write(|s| {
                s.voice_self.muted = muted;
                s.voice_self.deafened = deafened;
            });
            this.send_flags(&current);
        });
    }

    /// The user speaks in the call, or stopped (GEL-198).
    pub fn set_voice_speaking(&self, on: bool) {
        self.inner.local.lock().presence.set_speaking(on);
    }

    /// Deafen implies mute; undeafen restores the mute from before.
    pub fn set_voice_deafened(&self, deafened: bool) {
        self.voice_queue(move |this| {
            let current = this.with_state(|s| s.voice_self);
            if current.deafened == deafened {
                return;
            }
            let muted = {
                let mut local = this.inner.local.lock();
                if deafened {
                    local.muted_before_deafen = current.muted;
                    true
                } else {
                    local.muted_before_deafen
                }
            };
            this.write(|s| {
                s.voice_self.deafened = deafened;
                s.voice_self.muted = muted;
            });
            this.send_flags(&current);
        });
    }

    /// The microphone test holds my seat muted for the others, or lets it
    /// go (GEL-170). My own choice stays as it is, and holds again after.
    pub fn set_voice_test_muted(&self, on: bool) {
        self.voice_queue(move |this| {
            let seat = this.with_state(|s| s.voice_self);
            let before = this.announced_mute(&seat);
            this.inner.local.lock().test_muted = on;
            let after = this.announced_mute(&seat);
            if before != after {
                this.send_flag(&seat, SigKind::M, after);
            }
        });
    }

    /// The mute the others are told: my choice, or the microphone test's.
    fn announced_mute(&self, seat: &VoiceSelf) -> bool {
        seat.muted || self.inner.local.lock().test_muted
    }

    /// Tells the gateway which of my seat's flags changed since `before`.
    fn send_flags(&self, before: &VoiceSelf) {
        let now = self.with_state(|s| s.voice_self);
        let muted = self.announced_mute(&now);
        if self.announced_mute(before) != muted {
            self.send_flag(&now, SigKind::M, muted);
        }
        if before.deafened != now.deafened {
            self.send_flag(&now, SigKind::D, now.deafened);
        }
    }

    /// Nothing without a seat.
    fn send_flag(&self, seat: &VoiceSelf, t: SigKind, on: bool) {
        let (Some(s), Some(c)) = (seat.server, seat.channel) else {
            return;
        };
        self.repeat_lost_join();
        self.send_frame(ClientFrame::Sig {
            t,
            s,
            c,
            k: None,
            on: Some(on),
            o: None,
            x: false,
            ring: false,
            seat: None,
            r: None,
        });
    }

    /// Announces (`on`) or retracts a published track of my seat.
    pub fn voice_publish(&self, kind: TrackKind, on: bool) {
        self.voice_queue(move |this| {
            let me = this.with_state(|s| s.voice_self);
            let (Some(s), Some(c)) = (me.server, me.channel) else {
                return;
            };
            this.repeat_lost_join();
            this.send_frame(ClientFrame::Sig {
                t: if on { SigKind::P } else { SigKind::U },
                s,
                c,
                k: Some(kind),
                on: None,
                o: None,
                x: false,
                ring: false,
                seat: None,
                r: None,
            });
        });
    }

    /// Announces (`on`) or retracts watching `owner`'s Live from my seat;
    /// the gateway tells the room who watches (`sig t:"w"`).
    pub fn voice_watch(&self, owner: Uuid, on: bool) {
        self.send_from_seat(move |s, c| ClientFrame::Sig {
            t: SigKind::W,
            s,
            c,
            k: Some(TrackKind::S),
            on: Some(on),
            o: Some(owner),
            x: false,
            ring: false,
            seat: None,
            r: None,
        });
    }

    /// Tells the call what limits my Live there, or that nothing does any
    /// more (GEL-226).
    pub fn voice_live_limit(&self, limit: Option<LiveLimit>) {
        self.send_from_seat(move |s, c| ClientFrame::Sig {
            t: SigKind::Q,
            s,
            c,
            k: None,
            on: None,
            o: None,
            x: false,
            ring: false,
            seat: None,
            r: limit,
        });
    }

    /// Nothing between a dropped socket and the next one's join.
    fn send_from_seat(&self, frame: impl FnOnce(Uuid, Uuid) -> ClientFrame + Send + 'static) {
        self.voice_queue(move |this| {
            // Held while sending, so a new socket's `J` goes first.
            let unseated = this.inner.voice_unseated.lock();
            if *unseated {
                return;
            }
            let me = this.with_state(|s| s.voice_self);
            let (Some(s), Some(c)) = (me.server, me.channel) else {
                return;
            };
            this.repeat_lost_join();
            this.send_frame(frame(s, c));
        });
    }
}
