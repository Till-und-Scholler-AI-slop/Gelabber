use super::AccountChoice;
use crate::Client;
use crate::gateway::{FocusClaim, Gateway, GatewayConfig, GatewayEvent, GatewayStatus};
use crate::models::{
    EventKind, ModeState, Notifiers, ServerFrame, SigKind, Topic, TypingStyle, VOICE_SEAT,
    VOICE_STATUS, WHITEBOARD,
};
use crate::store::{CallAnswers, Notice, SessionEnd, State};
use futures_util::future::join_all;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Recovery after a reconnect waits up to this long so clients spread out.
const READY_SPREAD: Duration = Duration::from_millis(1_000);
/// A failed recovery round is tried again after this, doubling up to the
/// max, while the socket is wanted: missed events stay missing until then.
const RECOVERY_RETRY: Duration = Duration::from_secs(1);
const RECOVERY_RETRY_MAX: Duration = Duration::from_secs(30);
/// Failed rounds retried in a row before waiting for the next event.
const RECOVERY_RETRIES: u32 = 5;
/// Unread counts are refetched this long after the last event (web 750 ms,
/// at most 5 s while events keep coming).
const UNREAD_DEBOUNCE: Duration = Duration::from_millis(750);
const UNREAD_MAX_WAIT: Duration = Duration::from_secs(5);

impl Client {
    pub(super) fn ensure_gateway(&self) {
        let mut slot = self.inner.gateway.lock();
        if slot.is_some() {
            return;
        }
        let generation = self.inner.gateway_generation.fetch_add(1, Ordering::AcqRel) + 1;
        let weak = self.weak();
        // A stopped socket may still hand over a frame or its last status;
        // after a sign-out that belongs to nobody.
        let handler = Arc::new(move |event: GatewayEvent| {
            if let Some(client) = Client::from_weak(&weak)
                && client.inner.gateway_generation.load(Ordering::Acquire) == generation
            {
                client.on_gateway(event);
            }
        });
        *slot = Some(Gateway::start(
            self.runtime().handle(),
            self.http().clone(),
            GatewayConfig::default(),
            handler,
        ));
        // A focus claim made before the socket existed.
        let claim = {
            let mut local = self.inner.local.lock();
            local.claimed = None;
            FocusClaim {
                on: local.in_front,
                channel: None,
                notifies: local.notifies,
            }
        };
        if claim.says_anything()
            && let Some(gateway) = slot.as_ref()
        {
            gateway.set_focus(claim);
        }
    }

    /// Another connection to the server turned out dead: the gateway's may be
    /// too.
    pub fn check_gateway(&self) {
        if let Some(gateway) = self.gateway() {
            gateway.check();
        }
    }

    pub(super) fn stop_gateway(&self) {
        let mut slot = self.inner.gateway.lock();
        self.inner.gateway_generation.fetch_add(1, Ordering::AcqRel);
        if let Some(gateway) = slot.take() {
            gateway.stop();
        }
    }

    pub(crate) fn on_gateway(&self, event: GatewayEvent) {
        match event {
            GatewayEvent::Status(status) => {
                if status != GatewayStatus::Open {
                    *self.inner.voice_unseated.lock() = true;
                    self.inner.local.lock().presence.set_connected(false);
                }
                let since = (status == GatewayStatus::Open).then(std::time::Instant::now);
                self.write(|s| {
                    s.gateway = status;
                    s.gateway_open_since = since;
                });
            }
            GatewayEvent::Ready => {
                // A new socket hears who announces from the server again.
                self.write(|s| {
                    s.notifiers = Notifiers::default();
                    s.session_end_said = None;
                    s.live_previews_missed();
                });
                self.reopen_whiteboards();
                let this = self.clone();
                self.spawn(async move {
                    tokio::join!(
                        this.reload_presence_mode(),
                        this.reload_account(),
                        this.reload_display_settings(),
                    );
                });
                // Before the call is joined again (GEL-198).
                let presence = self.inner.local.lock().presence.set_connected(true);
                self.send_frame(presence);
                if self.with_state(|s| s.voice_self.channel.is_some()) {
                    self.voice_hook(&GatewayEvent::Ready);
                    let mut unseated = self.inner.voice_unseated.lock();
                    self.send_join_frames(false, false);
                    *unseated = false;
                } else {
                    *self.inner.voice_unseated.lock() = false;
                }
                self.schedule_recovery(true);
                // Connected again: what waited for it goes now.
                self.flush_outbox();
            }
            GatewayEvent::PathDoubt => self.voice_hook(&GatewayEvent::PathDoubt),
            GatewayEvent::Event(event) => {
                let (removed, created, closed, reread_dms, quiet) = self.write(|s| {
                    // An open post the account does not follow: only a
                    // mention in it is said (`mp`).
                    let quiet = event.c.is_some_and(|c| s.unfollowed(c));
                    let reread_dms = s.patch_dm_list(&event);
                    // The channel on screen was deleted (GEL-278); one the
                    // user lost access to is not.
                    let closed = event.deleted_channel().filter(|c| {
                        let open = s.view.channel.map(|open| s.listed_channel(open));
                        s.view.server == Some(event.s) && open == Some(*c)
                    });
                    let removed = s.apply_event(&event);
                    let me = s.me().map(|u| u.id);
                    // Server-topic `c` events are member joins and leaves,
                    // not messages. An edit that mentions me for the first
                    // time pops up as a new mention (GEL-217).
                    let created = me
                        .and_then(|me| event.announced(me))
                        // Someone blocked raises nothing, not even a
                        // mention (#565), nor does a line of the server's.
                        .filter(|m| !quiet && !s.blocks_user(m.author.id) && m.system.is_none())
                        .filter(|m| s.announces(m));
                    (removed, created, closed, reread_dms, quiet)
                });
                if reread_dms {
                    self.run(
                        "dms_last_message",
                        {
                            let this = self.clone();
                            async move { this.read_dms().await }
                        },
                        |s, (read, list)| s.show_dms(read, list),
                    );
                }
                if let Some((server, banned)) = removed {
                    self.removed_from(server, banned);
                } else if event.is_access_change() {
                    self.schedule_detail_refresh(event.s);
                }
                // The page leaves it for the server's first channel, as it
                // leaves any channel the detail no longer has; this says why.
                if closed.is_some() {
                    self.notify(Notice::Info(
                        gelabber_i18n::servers::channel_deleted().into(),
                    ));
                }
                if event.c.is_none()
                    && event.t == EventKind::E
                    && event.kind() == Some("m")
                    && let Some(profile) = event.profile()
                {
                    self.reread_profile(profile.user_id);
                }
                // Ownership moved (`k: "o"`): the caller's role and rights
                // may have too.
                if event.c.is_none() && event.t == EventKind::E && event.kind() == Some("o") {
                    let this = self.clone();
                    let server = event.s;
                    self.spawn(async move {
                        this.reload_servers().await;
                        let _ = this.reload_server(server).await;
                    });
                }
                if let Some(message) = created {
                    self.notify(Notice::Message {
                        server: event.s,
                        message: Box::new(message),
                        personal: event.personal,
                    });
                }
                // An edit or a delete of a message the pin list shows.
                if event.t != EventKind::C
                    && let (Some(channel), Some(message)) = (event.c, event.i)
                    && self.with_state(|s| {
                        s.view.channel == Some(channel)
                            && s.pins.get(&channel).is_some_and(|p| p.holds(message))
                    })
                {
                    self.load_pins(channel);
                }
                self.shared_event(&event);
                self.events_event(&event);
                self.schedule_unread_refresh();
                if !quiet {
                    self.tap(&event);
                }
            }
            GatewayEvent::Gap(topic) => {
                // Before the events after it.
                if topic.c.is_some() {
                    self.write(|s| s.events_missed(topic.c));
                }
                self.schedule_recovery(false);
            }
            GatewayEvent::Resync => {
                self.rejoin_after_resync();
                self.write(|s| s.events_missed(None));
                self.reopen_whiteboards();
                self.schedule_recovery(false);
            }
            GatewayEvent::Refused(refusal) => self.write(|s| s.gateway_refused = refusal),
            GatewayEvent::SessionEnded(reason) => {
                self.write(|s| s.session_end_said = Some(SessionEnd::parse(&reason)));
            }
            GatewayEvent::Frame(frame) => {
                let voice = match &frame {
                    // A refused channel status, room seat or whiteboard
                    // leaves the call alone.
                    ServerFrame::Err { r, .. } => {
                        !matches!(r.as_deref(), Some(VOICE_STATUS | VOICE_SEAT | WHITEBOARD))
                    }
                    ServerFrame::Sig(_)
                    | ServerFrame::VoiceMoved { .. }
                    | ServerFrame::VoiceRemoved { .. } => true,
                    _ => false,
                };
                let event = voice.then(|| GatewayEvent::Frame(frame.clone()));
                self.on_frame(frame);
                if let Some(event) = event {
                    self.voice_hook(&event);
                }
            }
        }
    }

    fn on_frame(&self, frame: ServerFrame) {
        match frame {
            ServerFrame::Sig(sig) => {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as i64);
                let at = self.http().server_now();
                self.join_confirmed(&sig);
                let joined = self.write(|s| {
                    s.live_event(&sig, now_ms, at);
                    s.apply_sig(&sig);
                    if sig.t == SigKind::R {
                        let calls = sig.calls.as_deref().unwrap_or_default();
                        s.apply_calls(sig.s, calls, at - chrono::Utc::now());
                    }
                    s.settle_rings()
                });
                for channel in joined {
                    self.answer_ring(channel);
                }
            }
            ServerFrame::VoiceStatus { s, c, text } => {
                self.write(|st| st.apply_voice_status(s, c, text));
            }
            ServerFrame::LivePreview { s, c, u, n } => {
                self.write(|st| st.apply_live_preview((s, c, u), n));
            }
            ServerFrame::Err { e, r, .. } if r.as_deref() == Some(VOICE_STATUS) => {
                use gelabber_i18n::voice;
                self.notify(Notice::Info(
                    if e == "rate_limited" {
                        voice::call_status_limited()
                    } else {
                        voice::call_status_refused()
                    }
                    .into(),
                ));
            }
            ServerFrame::Err { e, r, .. } if r.as_deref() == Some(VOICE_SEAT) => {
                use gelabber_i18n::voice;
                match e.as_str() {
                    // Someone else was faster, and is seen sitting there.
                    "conflict" => {}
                    "rate_limited" => self.notify(Notice::Info(voice::room_seat_limited().into())),
                    _ => self.notify(Notice::Info(voice::room_seat_refused().into())),
                }
            }
            ServerFrame::Err {
                r, s: Some(server), ..
            } if r.as_deref() == Some(WHITEBOARD) => self.whiteboard_refused(server),
            frame @ ServerFrame::Whiteboard { .. } => self.whiteboard_frame(frame),
            ServerFrame::WhiteboardCursor { s, u, x, y } => {
                let now = Instant::now();
                self.write(|st| st.apply_board_cursor(s, u, x.zip(y), now));
            }
            ServerFrame::Presence { s, u, st, snap } => {
                self.write(|state| state.apply_presence(s, u, st, snap.as_deref()));
            }
            ServerFrame::Typing { c, u, on, st, .. } => {
                let now = Instant::now();
                let typing = on.then(|| TypingStyle::from_wire(st));
                self.write(|s| s.apply_typing(c, u, typing, now));
            }
            ServerFrame::Pin { c, .. } => {
                if self.with_state(|s| s.view.channel == Some(c)) {
                    self.load_pins(c);
                }
            }
            ServerFrame::Err { e, s, c, .. } => {
                // A frame the server failed on comes back without its channel.
                if e == "internal" && s.is_none() {
                    self.join_lost();
                }
                self.write(|st| st.gateway_error = Some((e.clone(), s, c)));
                match (e.as_str(), s, c) {
                    ("kicked", Some(server), _) => self.removed_from(server, false),
                    ("banned", Some(server), _) => self.removed_from(server, true),
                    ("server_blocked", Some(server), _) => self.server_blocked(server),
                    ("not_found", Some(server), Some(channel)) => {
                        if let Some(gateway) = self.gateway() {
                            gateway.forget_topic(Topic::channel(server, channel));
                        }
                    }
                    ("not_found", Some(_), None) => self.schedule_recovery(false),
                    _ => {}
                }
            }
            ServerFrame::NotificationSettings => {
                let this = self.clone();
                self.spawn(async move { this.reload_notification_settings().await });
            }
            ServerFrame::DisplaySettings => {
                let this = self.clone();
                self.spawn(async move { this.reload_display_settings().await });
            }
            ServerFrame::Read { d } => {
                let recount = self.write(|s| s.apply_read_sync(&d));
                if recount {
                    self.refresh_unread();
                }
            }
            ServerFrame::Dm { .. } => self.schedule_recovery(false),
            ServerFrame::Group { c } => self.group_changed(c),
            ServerFrame::Locale { l } => self.write(|s| AccountChoice::Locale.record(s, l)),
            ServerFrame::TimeFormat { f } => {
                self.write(|s| AccountChoice::TimeFormat.record(s, f));
            }
            ServerFrame::PresenceMode { m, u } => self.write(|s| {
                s.presence_mode = ModeState { mode: m, until: u };
            }),
            ServerFrame::Joined { s } => {
                let this = self.clone();
                self.spawn(async move { this.joined(s).await });
            }
            ServerFrame::RulesAccepted { s } => {
                self.write(|st| super::servers::rules_accepted(st, s));
            }
            ServerFrame::ContentAcknowledged { s, c } => {
                self.write(|st| super::servers::content_acknowledged(st, s, c));
                self.refresh_unread();
            }
            ServerFrame::JoinDeclined { s, n, i, u } => self.write(|st| {
                st.joins_declined.push(crate::JoinDecline {
                    server: s,
                    name: n,
                    icon_url: i,
                    retry_at: u,
                });
            }),
            ServerFrame::JoinRequests { s, n, w } => self.write(|st| {
                st.set_join_requests(s, n);
                if let Some(notice) = w {
                    st.join_requests_arrived.push((s, notice));
                }
            }),
            ServerFrame::Flags { s, n } => self.write(|st| st.set_flags(s, n)),
            ServerFrame::ReportHandled { n } => self.report_handled(n),
            ServerFrame::Friends { n } => self.friends_changed(n),
            ServerFrame::MessageRequests { n } => self.dm_requests_changed(n),
            ServerFrame::Blocks => self.blocks_changed(),
            ServerFrame::Nicknames => self.load_nicknames(),
            ServerFrame::Privacy => self.load_privacy(),
            ServerFrame::Themes { n } => self.themes_announced(n),
            ServerFrame::Rail => self.refresh_servers(),
            ServerFrame::Scheduled => self.load_scheduled(),
            ServerFrame::Bookmarks { n } => {
                if let Some(notice) = n {
                    self.write(|s| s.reminders_arrived.push(notice));
                }
                self.load_bookmarks();
            }
            ServerFrame::Notifiers { front, native } => {
                self.write(|s| s.notifiers = Notifiers { front, native });
            }
            ServerFrame::Profile { p, u } => {
                // Only the account's own profile has an end of the status.
                if u.is_some() {
                    self.load_server_tags();
                }
                self.write(|s| {
                    s.apply_profile(&p);
                    if let Some(until) = u {
                        s.apply_own_status(&p, until);
                    }
                });
                self.reread_profile(p.user_id);
            }
            ServerFrame::OperatorNotice => self.load_notice(),
            ServerFrame::OperatorMessages { m } => self.operator_messages_changed(m),
            ServerFrame::OperatorCounts => self.write(|s| s.operator_changes += 1),
            ServerFrame::Reaction(notice) => self.write(|s| s.reactions_arrived.push(notice)),
            ServerFrame::Ring { s, c, n: Some(n) } => {
                self.write(|st| st.ring_arrived(s, c, n, Instant::now()));
                self.load_server_names(s, false);
            }
            ServerFrame::Ring { c, n: None, .. } | ServerFrame::Call { c, n: None } => {
                self.write(|s| s.ring_over(c));
            }
            ServerFrame::Call { c, n: Some(n) } => {
                let listed = self.write(|s| {
                    s.ring_arrived(c, c, n, Instant::now());
                    s.is_conversation(c)
                });
                // A DM the user closed, or one from before this start.
                if !listed {
                    self.schedule_recovery(false);
                }
            }
            ServerFrame::CallAnswers { c, left, people } => self.write(|s| {
                s.call_answers = Some(CallAnswers {
                    conversation: c,
                    until: Instant::now() + Duration::from_millis(left),
                    people,
                });
            }),
            ServerFrame::EventNews { n } => self.write(|s| s.event_notices.push(n)),
            ServerFrame::Post { c, p, x, .. } => self.post_changed(c, p, x),
            ServerFrame::FollowedPosts => self.followed_posts_changed(),
            ServerFrame::PostMention { s, c, t, d, p } => self.post_mention(s, c, t, d, p),
            ServerFrame::VoiceMoved { .. } => self.voice_moved(),
            ServerFrame::VoiceRemoved { s, c, to, r } => self.voice_removed(s, c, to, r),
            _ => {}
        }
    }

    /// Kicked or banned (`useRealtime.ts`): leave voice there, toast with
    /// the server's name as listed before it goes, drop the server.
    fn removed_from(&self, server: Uuid, banned: bool) {
        let (in_voice, name) = self.with_state(|s| {
            (
                s.voice_self.server == Some(server),
                s.server(server)
                    .or_else(|| s.detail(server).map(|d| &d.server))
                    .map(|v| v.name.clone()),
            )
        });
        if in_voice {
            self.voice_leave();
        }
        self.write(|s| s.forget_server(server));
        self.sync_topics();
        use gelabber_i18n::shell;
        self.notify(if banned {
            Notice::Banned {
                server,
                text: name.map_or_else(
                    || shell::removed_banned().into(),
                    |name| shell::removed_banned_from(&name),
                ),
            }
        } else {
            Notice::Kicked {
                server,
                text: name.map_or_else(
                    || shell::removed_kicked().into(),
                    |name| shell::removed_kicked_from(&name),
                ),
            }
        });
    }

    /// An operator blocked the server (`applyServerBlocked` in
    /// useRealtime.ts): leave voice there; the first time, mark it in the
    /// list, drop the rest of it and toast. Later subscribes meet the same
    /// error and only drop voice again.
    fn server_blocked(&self, server: Uuid) {
        let in_voice = self.with_state(|s| s.voice_self.server == Some(server));
        if in_voice {
            self.voice_leave();
        }
        if !self.write(|s| s.mark_server_blocked(server)) {
            return;
        }
        self.sync_topics();
        self.notify(Notice::Blocked {
            server,
            text: gelabber_i18n::auth::error_server_blocked().into(),
        });
    }

    /// `jn` (`applyDirectoryFrame`): the server list is read again, then a
    /// toast names the new server. Nothing when the list does not hold it
    /// or the account changed meanwhile.
    async fn joined(&self, server: Uuid) {
        let epoch = self.epoch();
        self.reload_servers().await;
        let name = self.with_state(|s| {
            (s.epoch() == epoch)
                .then(|| s.server(server).map(|v| v.name.clone()))
                .flatten()
        });
        if let Some(name) = name {
            self.notify(Notice::Joined {
                server,
                text: gelabber_i18n::discovery::toasts_joined(&name),
            });
        }
    }

    /// Coalesces gap/ready/resync/dm into REST rounds (`useRealtime.ts`):
    /// lists, details and the visible history again; other histories are
    /// marked stale and refetch when opened.
    pub(super) fn schedule_recovery(&self, spread: bool) {
        {
            let mut r = self.inner.recovery.lock();
            if r.running {
                r.rerun = true;
                return;
            }
            r.running = true;
            // A retry still waiting is replaced by this round.
            r.retry += 1;
        }
        self.recovery_rounds(spread, 0);
    }

    /// Runs rounds until one succeeds or nothing asks for another. A failed
    /// one is retried after a wait that neither counts as `busy` nor keeps
    /// the client alive, at most [`RECOVERY_RETRIES`] times in a row.
    fn recovery_rounds(&self, spread: bool, failures: u32) {
        let this = self.clone();
        self.spawn(async move {
            if spread {
                tokio::time::sleep(READY_SPREAD.mul_f64(crate::gateway::jitter())).await;
            }
            let mut failures = failures;
            let token = loop {
                let gaps = this
                    .gateway()
                    .map(|g| g.gap_recoveries())
                    .unwrap_or_default();
                let ok = this.recover().await;
                if ok && let Some(gateway) = this.gateway() {
                    for gap in gaps {
                        gateway.complete_gap(gap);
                    }
                }
                let mut r = this.inner.recovery.lock();
                if r.rerun {
                    r.rerun = false;
                    failures = 0;
                    continue;
                }
                r.running = false;
                // Something that keeps failing (one server's detail) is not
                // fetched with everything else for the whole session.
                if ok || this.gateway().is_none() || failures >= RECOVERY_RETRIES {
                    return;
                }
                r.retry += 1;
                break r.retry;
            };
            let wait = RECOVERY_RETRY
                .saturating_mul(1 << failures.min(5))
                .min(RECOVERY_RETRY_MAX);
            let weak = this.weak();
            let timer = this.timer();
            this.runtime().spawn(async move {
                let _timer = timer;
                tokio::time::sleep(wait).await;
                let Some(client) = Client::from_weak(&weak) else {
                    return;
                };
                {
                    let mut r = client.inner.recovery.lock();
                    // A round started meanwhile, or the retry was replaced.
                    if r.running || r.retry != token {
                        return;
                    }
                    r.running = true;
                }
                client.recovery_rounds(false, failures + 1);
            });
        });
    }

    /// Every round refetches the server and DM lists, so a resync's
    /// rediscovery needs nothing extra.
    pub(super) async fn recover(&self) -> bool {
        if self.with_state(|s| s.me().is_none()) {
            return true;
        }
        // A notice published or removed while the socket was down sent
        // its `nt` to nobody here.
        self.load_notice();
        // And an official message's `om` (GEL-191).
        self.load_operator_messages();
        // Likewise a count's `oc`.
        self.write(|s| s.operator_changes += 1);
        // So were handled reports and new flags.
        self.load_report_notices();
        // Likewise `sc`: scheduled messages went out or failed (GEL-96).
        self.load_scheduled();
        // And `bm`: a bookmark changed or a reminder came due (GEL-120).
        self.load_bookmarks();
        // And `{"k":"ev"}` on a server's topic (GEL-280).
        if let Some(server) = self.with_state(State::overview_shown) {
            self.load_events(server);
        }
        // And `th`: another device changed the themes (GEL-220).
        self.themes_may_have_changed();
        self.reload_flag_counts();
        let http = self.http().clone();
        let epoch = self.epoch();
        let (servers, dms, unread) =
            tokio::join!(self.read_servers(), self.read_dms(), http.unread());
        let mut ok = servers.is_ok() && dms.is_ok() && unread.is_ok();
        let current = self.write_in(epoch, |s| {
            if let Ok((read, list)) = servers {
                s.show_servers(read, list);
            }
            if let Ok((read, list)) = dms {
                s.show_dms(read, list);
            }
            if let Ok(rows) = unread {
                s.retitle_posts(&rows);
                s.replace_read_states(rows);
            }
        });
        if current.is_none() {
            return true;
        }
        let loaded: Vec<Uuid> = self.with_state(|s| s.server_details.keys().copied().collect());
        let results = join_all(loaded.into_iter().map(|id| self.reload_server(id))).await;
        ok &= results.iter().all(|r| {
            r.as_ref()
                .map_or_else(|e| e.is_gone() || e.code() == "server_blocked", |_| true)
        });
        let (visible, forum, post) = self.with_state(|s| {
            let forum = s.view.channel.filter(|c| s.forum(*c).is_some());
            let post = s.view.channel.filter(|c| s.posts.contains_key(c));
            (s.view.channel.filter(|_| forum.is_none()), forum, post)
        });
        // Nobody repeats a `po` that was missed.
        if let Some(forum) = forum {
            self.reload_posts(forum);
        }
        if let Some(post) = post {
            self.load_post(post);
        }
        if let Some(channel) = visible {
            // A pin's frame has no number to miss: read them again.
            self.load_pins(channel);
            self.refresh_shared(channel);
        }
        self.write(|s| {
            for (id, history) in s.channels.iter_mut() {
                if Some(*id) != visible && history.loaded {
                    history.stale = true;
                }
            }
        });
        if let Some(channel) = visible
            && self.with_state(|s| s.channels.get(&channel).is_some_and(|h| h.loaded))
        {
            match self.read_again(channel, epoch).await {
                Ok(()) => {}
                Err(e) if e.is_gone() => {}
                Err(_) => {
                    // Opening it fetches once more, then shows the error row.
                    self.write_in(epoch, |s| s.channel_mut(channel).stale = true);
                    ok = false;
                }
            }
        }
        self.sync_topics();
        ok
    }

    /// Unread counts follow events after a short debounce.
    fn schedule_unread_refresh(&self) {
        let generation = self
            .inner
            .unread_generation
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
            + 1;
        let first = {
            let mut local = self.inner.local.lock();
            *local.unread_since.get_or_insert(Instant::now())
        };
        let weak = self.weak();
        let timer = self.timer();
        self.runtime().spawn(async move {
            let _timer = timer;
            let wait = UNREAD_DEBOUNCE.min(UNREAD_MAX_WAIT.saturating_sub(first.elapsed()));
            tokio::time::sleep(wait).await;
            let Some(client) = Client::from_weak(&weak) else {
                return;
            };
            let fire = {
                let mut local = client.inner.local.lock();
                let latest = client.inner.unread_generation.load(Ordering::Acquire);
                // Past the max wait only the round's first waker fetches;
                // the others of that burst would repeat the same request.
                let overdue =
                    first.elapsed() >= UNREAD_MAX_WAIT && local.unread_since == Some(first);
                let fire = latest == generation || overdue;
                if fire {
                    local.unread_since = None;
                }
                fire
            };
            if fire {
                client.reload_unread().await;
            }
        });
    }
}
