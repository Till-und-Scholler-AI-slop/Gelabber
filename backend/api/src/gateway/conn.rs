//! One WebSocket: session already checked, then subscribe / heartbeat /
//! catch-up / presence / typing.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket};
use futures_util::{FutureExt, SinkExt, StreamExt};
use tokio::sync::mpsc;
use tracing::{debug, warn};
use uuid::Uuid;

use super::budget::{Admit, Class, FrameBudget};
use super::checks::Claim;
use super::hub::ConnId;
use super::live::Notifier;
use super::protocol::{
    CallEntry, CatchUp, ClientFrame, Event, HistoryCut, PresenceEntry, PresenceMode,
    PresenceStatus, Roster, ServerFrame, SigKind, Topic, VoiceEntry,
};
use super::whiteboard::{WhiteboardChange, WhiteboardCursor, WhiteboardFrame};
use crate::auth::session::{CurrentSession, EndReason};
use crate::auth::user::{User, whole_cards};
use crate::error::ApiError;
use crate::servers::channel;
use crate::servers::membership;
use crate::state::AppState;
use crate::typing_style;

/// Largest client message and frame. The upgrade hands it to the WebSocket
/// layer, which refuses a bigger one before buffering it and ends the socket.
pub(super) const MAX_CLIENT_BYTES: usize = 16 * 1024;

/// How long a socket without a voice seat goes without a check of its session
/// and everything it follows. Frames out and in are checked on their own, by
/// what they are about. Revocations reach it at once through
/// [`super::hub::Recheck`]; this bounds a lost notice (Redis down included).
/// A socket with a seat still checks every second: each check gates a 5 s
/// lease renewal, and renewing on a lost notice would keep a revoked user in
/// the roster for up to this backstop instead of one tick. Seat holders are
/// the few sockets in a call, so that poll stays cheap.
const SECURITY_BACKSTOP: std::time::Duration = std::time::Duration::from_secs(10);

/// A socket with a voice seat from which nothing arrived for this long, its
/// Pongs included, is gone: its seat leaves the call within seconds instead
/// of after `API_WS_DEAD_MS` (GEL-290). Never longer than that.
const SEAT_SILENCE: std::time::Duration = std::time::Duration::from_secs(10);

/// How long after a session and access check a batch of nothing but
/// whiteboard cursors (GEL-284) goes out without a new one: every person at
/// a board sends eight a second to everyone else there.
const CURSOR_TRUST: std::time::Duration = std::time::Duration::from_secs(1);

enum FrameEffect {
    /// Heartbeat: keep the socket and Redis TTL, do not reset idle.
    Liveness,
    /// User is active on this client.
    Activity,
    /// This client is going idle (explicit `st:i`).
    Idle,
    /// The page came to the front or left it, showing `channel`; `native`:
    /// the client shows system notifications itself (GEL-125).
    Focus {
        on: bool,
        channel: Option<Uuid>,
        native: bool,
    },
}

/// What a client frame answers. Its checks run in the frame's transaction,
/// under the server row lock; the answer is written only once that
/// transaction has ended, so a client that stops reading holds neither the
/// lock (a kick or ban waits for it) nor a pool connection (GEL-42). A
/// failed write ends the socket, so the client reconnects and resumes.
#[derive(Default)]
struct Reply {
    frames: Vec<ServerFrame>,
    /// One per subscribe, in their order.
    subscribes: Vec<Answer>,
}

/// `Err` holds the frame that refuses the subscribe.
type Answer = Result<Subscribed, Box<ServerFrame>>;

/// What a subscribe asks for besides its server: the channel, or the server
/// topic, and where to resume.
struct Wanted {
    channel: Option<Uuid>,
    n: Option<u64>,
    ep: Option<Uuid>,
}

/// Most subscribes answered under one check. Queued events get their turn
/// after each batch, so this also bounds how long they wait for it.
const SUBSCRIBE_BATCH: usize = 16;

/// A subscribe that passed its checks, with everything it sends read while
/// they held.
struct Subscribed {
    topic: Topic,
    current: u64,
    epoch: Uuid,
    /// Replay or gap, then `ok`.
    texts: Vec<String>,
    /// It replays events the client missed.
    replays: bool,
    snapshots: Option<Snapshots>,
}

/// Presence and voice of a server, sent after an `ok` of one of its topics.
struct Snapshots {
    server_id: Uuid,
    presence: Option<ServerFrame>,
    roster: Option<Roster>,
    /// The socket's first topic of that server, or the first since a
    /// `resync`: the client knows no roster yet, whatever [`Rosters`] says.
    first: bool,
}

/// A message read off the socket. Text is parsed as it is read, so the
/// budget can tell typing and signal frames apart.
enum Inbound {
    /// A client frame, or `None` for text that is none.
    Text(Option<ClientFrame>),
    /// Ping, pong or binary.
    Other(Message),
}

/// A frame read but not yet let through by the budget, kept across the
/// select loop's other branches. `counted`: already in the metric.
struct Held {
    inbound: Inbound,
    counted: bool,
}

impl Held {
    fn class(&self) -> Class {
        match &self.inbound {
            Inbound::Text(Some(ClientFrame::Typing { .. })) => Class::Typing,
            Inbound::Text(Some(ClientFrame::Sig { .. } | ClientFrame::VoiceStatus { .. })) => {
                Class::Signal
            }
            Inbound::Text(Some(ClientFrame::Presence { .. })) => Class::Presence,
            Inbound::Text(Some(ClientFrame::WhiteboardCursor { .. })) => Class::Cursor,
            Inbound::Text(Some(ClientFrame::Unsubscribe { .. })) => Class::Light,
            _ => Class::Frame,
        }
    }
}

enum Read {
    Frame(Inbound),
    /// Liveness only: a Pong, or a typing or cursor frame over its budget.
    /// None takes the session lock.
    Alive,
    /// Close, a read error or the end of the stream.
    End,
}

/// The next frame the socket's budget lets through. While a frame waits for
/// it, nothing more is read, so the client's sends back up in TCP. Cancel
/// safe: a waiting frame stays in `held` for the next call.
async fn next_inbound(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
    held: &mut Option<Held>,
    budget: &mut FrameBudget,
    metrics: &crate::metrics::HttpMetrics,
) -> Read {
    loop {
        let mut frame = match held.take() {
            Some(frame) => frame,
            None => {
                let inbound = match stream.next().await {
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return Read::End,
                    Some(Ok(Message::Text(text))) => {
                        Inbound::Text(serde_json::from_str(&text).ok())
                    }
                    // Answers to the seat's pings: free of the budget.
                    Some(Ok(Message::Pong(_))) => return Read::Alive,
                    Some(Ok(other)) => Inbound::Other(other),
                };
                Held {
                    inbound,
                    counted: false,
                }
            }
        };
        match budget.admit(frame.class(), Instant::now()) {
            Admit::Handle => return Read::Frame(frame.inbound),
            Admit::Drop { bucket } => {
                metrics.rate_limited(bucket);
                return Read::Alive;
            }
            Admit::Wait { wait, bucket } => {
                if !frame.counted {
                    metrics.rate_limited(bucket);
                    frame.counted = true;
                }
                *held = Some(frame);
                tokio::time::sleep(wait).await;
            }
        }
    }
}

/// Takes the subscribes of `server_id` that have already arrived behind the
/// one in `wanted`, until another frame, a topic asked for twice or the
/// budget ends the run: that frame waits in `held`, its turn unchanged. Waits
/// for nothing. The end of the stream is left to the next read, which finds
/// it again.
fn take_arrived_subscribes(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
    held: &mut Option<Held>,
    budget: &mut FrameBudget,
    server_id: Uuid,
    wanted: &mut Vec<Wanted>,
) {
    while wanted.len() < SUBSCRIBE_BATCH {
        let inbound = match stream.next().now_or_never() {
            Some(Some(Ok(Message::Text(text)))) => Inbound::Text(serde_json::from_str(&text).ok()),
            Some(Some(Ok(other @ (Message::Ping(_) | Message::Binary(_))))) => {
                Inbound::Other(other)
            }
            _ => return,
        };
        match inbound {
            Inbound::Text(Some(ClientFrame::Subscribe { s, c, n, ep }))
                if s == server_id
                    && c != Some(s)
                    && wanted.iter().all(|other| other.channel != c)
                    && budget.admit(Class::Light, Instant::now()) == Admit::Handle =>
            {
                wanted.push(Wanted { channel: c, n, ep });
            }
            inbound => {
                *held = Some(Held {
                    inbound,
                    counted: false,
                });
                return;
            }
        }
    }
}

pub async fn run(socket: WebSocket, state: AppState, session: CurrentSession) {
    let user = &session.user;
    // A bot (GEL-292) only reads its server: nobody sees it come online, it
    // is told nothing about an account of its own, and it sends no frame but
    // those `ClientFrame::open_to_bots` names.
    let person = session.bot.is_none();
    let (tx, mut rx) = mpsc::channel(super::hub::OUTBOUND_CAPACITY);
    let (conn, mut revoked) = state
        .gateway
        .attach_session(user.id, session.key(), tx)
        .await;
    let Some(recheck) = state.gateway.recheck_signal(conn).await else {
        return;
    };
    // Whom the account is blocked by (GEL-316), read once the socket is
    // attached: a later change waits in the queue as `BlockedBy`. Without
    // it the socket would show them, so it ends and the client reconnects.
    let mut blockers = match crate::blocks::blockers_of(&state.gateway_db, user.id).await {
        Ok(blockers) => blockers,
        Err(err) => {
            warn!(error = err.code(), user_id = %user.id, "blockers not read");
            return state.gateway.leave(conn, None).await;
        }
    };
    // The upgrade itself just checked the session.
    let mut checked = Instant::now();
    // Fast path for the session's end; `lock_live` enforces it as well. The
    // expiry slides (#195): activity on this socket renews it below, and
    // requests or other sockets may have renewed it when the timer fires.
    let mut expires_at = session.expires_at;
    // The upgrade request recorded today's use of the account
    // (`account::retention`); a socket that stays open records each later
    // day on its first user activity.
    let mut recorded_on = chrono::Utc::now().date_naive();
    let expired = tokio::time::sleep_until(until(expires_at));
    tokio::pin!(expired);
    debug!(user_id = %user.id, "ws connected");
    // Online on every server of the account from the start, whatever the
    // client opens (GEL-164); the manual mode is back first (#590).
    if person {
        announce_everywhere(&state, conn, user.id).await;
        // Back again: the socket it replaces no longer has a say in what the
        // others see, such as when this one reports idle.
        let back = super::hub::Recheck::Session(session.key());
        state.gateway.connections.end_waits(&back);
    }

    let mut last_client = Instant::now();
    let mut last_seat_ping = Instant::now();
    let seat_silence = SEAT_SILENCE.min(state.ws_dead);
    // Pinged a few times within that (GEL-290). Every client's WebSocket
    // answers a Ping on its own, so this needs nothing from the app.
    let seat_ping = seat_silence * 2 / 5;
    let mut last_activity = Instant::now();
    let mut idle = false;
    let mut focused = false;
    // This socket's part in announcing the account's messages (GEL-125).
    let mut notifier = Notifier::default();
    let mut rosters = Rosters::new();
    // A focus claim outlives a few missed heartbeats, not a dead socket.
    let focus_ttl = state.ws_dead * 2;
    let mut beat = tokio::time::interval(state.ws_heartbeat);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first tick fires immediately; skip it so we do not heartbeat
    // before the client has had a chance to subscribe.
    beat.tick().await;
    // A per-socket phase spreads the checks over the second, so sockets that
    // reconnect together do not ask the pool on the same millisecond. Ticks
    // without a seat only check once `SECURITY_BACKSTOP` has passed.
    let phase = std::time::Duration::from_millis((conn.redis_id().as_u128() % 1000) as u64);
    let mut security = tokio::time::interval_at(
        tokio::time::Instant::now() + phase,
        std::time::Duration::from_secs(1),
    );
    security.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let (mut sink, mut stream) = socket.split();
    let mut shutdown = state.gateway.shutdown_signal();
    let mut close = None;
    let mut budget = FrameBudget::new(&state.limits, Instant::now());
    let mut held = None;
    // Waiting client frames and queued events take turns (GEL-848): a client
    // that subscribes to hundreds of topics at once gets events meanwhile.
    // A heartbeat hands the turn to the events and waits while it is theirs,
    // also for a held `resync`: with slow checks one is always due, and would
    // keep both from their turn.
    let mut events_turn = false;
    // A `resync` off the queue, held with all events behind it until no
    // client frame waits. The client answers it with a new subscribe per
    // topic: for one whose first answer it does not have yet that names no
    // position, so events queued behind the second answer would be lost.
    let mut resync = false;
    // Typing stops held for the message they come with, and until when.
    let mut stops: Vec<(ServerFrame, String)> = Vec::new();
    let mut stops_until = tokio::time::Instant::now();
    if person && greet(&state, user.id, &mut sink).await.is_err() {
        return state.gateway.leave(conn, None).await;
    }

    loop {
        tokio::select! {
            biased;
            _ = revoked.changed() => {
                let closing = *revoked.borrow();
                if let Some(super::hub::Closing::Session(reason)) = closing {
                    close = Some(session_ended(reason));
                }
                break;
            }
            _ = async { drop(shutdown.wait_for(|on| *on).await) } => {
                // 1012 Service Restart: the client reconnects to the next process.
                close = Some(CloseFrame { code: 1012, reason: Utf8Bytes::from_static("restart") });
                break;
            }
            _ = &mut expired => {
                match current_expiry(&state, &session).await {
                    Ok(Some(at)) if at > chrono::Utc::now() => {
                        expires_at = at;
                        expired.as_mut().reset(until(at));
                    }
                    // A row past its end, or gone: the session ended.
                    Ok(_) => {
                        close = Some(ended(&state, &session).await);
                        break;
                    }
                    Err(()) => break,
                }
            }
            _ = recheck.notified() => {
                match security_tick(&state, &session, conn, &mut checked, true).await {
                    Check::Passed => {}
                    Check::Ended => { close = Some(ended(&state, &session).await); break; }
                    Check::Failed => break,
                }
            }
            _ = security.tick() => {
                match security_tick(&state, &session, conn, &mut checked, false).await {
                    Check::Passed => {}
                    Check::Ended => { close = Some(ended(&state, &session).await); break; }
                    Check::Failed => break,
                }
                // A voice seat holds the session past its end (GEL-83).
                if let Some(at) = hold_for_seat(&state, &session, conn, expires_at).await {
                    expires_at = at;
                    expired.as_mut().reset(until(at));
                }
                // A client that died in a call leaves it within seconds
                // (GEL-290), not at the next heartbeat's silent death.
                if state.gateway.holds_seat(conn).await {
                    if last_client.elapsed() >= seat_silence && held.is_none() {
                        debug!(user_id = %user.id, "ws silent death in a call");
                        break;
                    }
                    if last_seat_ping.elapsed() >= seat_ping {
                        last_seat_ping = Instant::now();
                        if !matches!(tokio::time::timeout(std::time::Duration::from_secs(1), sink.send(Message::Ping(Default::default()))).await, Ok(Ok(()))) {
                            break;
                        }
                    }
                }
            }
            // No message came with them.
            _ = tokio::time::sleep_until(stops_until), if !stops.is_empty() => {
                let held = std::mem::take(&mut stops);
                match deliver(&state, &session, user.id, conn, &mut sink, held, &mut rosters).await {
                    Ok(true) => checked = Instant::now(),
                    Ok(false) => {}
                    Err(ApiError::Unauthenticated) => {
                        close = Some(ended(&state, &session).await);
                        break;
                    }
                    Err(_) => break,
                }
            }
            // The budget comes before the session lock: a frame over it
            // costs no database or Redis work.
            read = next_inbound(&mut stream, &mut held, &mut budget, &state.metrics), if !events_turn || resync || rx.is_empty() => {
                events_turn = true;
                let incoming = match read {
                    Read::Frame(incoming) => incoming,
                    Read::Alive => {
                        last_client = Instant::now();
                        continue;
                    }
                    Read::End => break,
                };
                // Where someone points comes several times a second and is
                // relayed without a session check: opening the board made
                // one, and a revocation closes the socket or the board.
                if let Inbound::Text(Some(ClientFrame::WhiteboardCursor { s, at })) = incoming {
                    last_client = Instant::now();
                    last_activity = Instant::now();
                    if let Err(err) = state.gateway.move_cursor(conn, s, at).await {
                        debug!(error = err.code(), "whiteboard cursor not relayed");
                    }
                    continue;
                }
                // A heartbeat reads and changes nothing the session or access
                // guards. It must leave `checked` alone: moving it would put
                // off the backstop for as long as the client sends them.
                if let Inbound::Text(Some(ClientFrame::Heartbeat)) = incoming {
                    last_client = Instant::now();
                    let _ = state.gateway.touch_presence(conn).await;
                    continue;
                }
                // Giving a topic up reads nothing and lets nobody see more. It
                // leaves `checked` alone, as a heartbeat does. An idle
                // client's goes on below, where it ends the idling.
                if let Inbound::Text(Some(ClientFrame::Unsubscribe { s, c })) = &incoming
                    && !idle
                {
                    last_client = Instant::now();
                    last_activity = Instant::now();
                    state.gateway.unsubscribe(conn, Topic::of(*s, *c)).await;
                    continue;
                }
                let mut active = false;
                let mut reply = Reply::default();
                let mut pong = None;
                let mut session_guard = match session.lock_live_within(&state.gateway_db, SESSION_LOCK_WAIT).await {
                    Ok(Some(guard)) => guard,
                    Ok(None) => { close = Some(ended(&state, &session).await); break; }
                    Err(_) => break,
                };
                if state.gateway.reconcile_access(conn, &mut session_guard).await.is_err() { break; }
                checked = Instant::now();
                match incoming {
                    Inbound::Text(frame) => {
                        last_client = Instant::now();
                        let viewer = (&session, &blockers);
                        let handled = match frame {
                            Some(ClientFrame::Subscribe { s, c, n, ep }) => {
                                let mut wanted = vec![Wanted { channel: c, n, ep }];
                                if c != Some(s) {
                                    take_arrived_subscribes(&mut stream, &mut held, &mut budget, s, &mut wanted);
                                }
                                reply.subscribes = subscribe(&state, &mut session_guard, viewer, conn, s, &wanted).await;
                                // The first has paid for a frame already.
                                let replays = |answer: &&Answer| matches!(answer, Ok(sub) if sub.replays);
                                budget.charge_replays(reply.subscribes.iter().skip(1).filter(replays).count());
                                Ok(FrameEffect::Activity)
                            }
                            frame => handle_text(&state, &mut session_guard, viewer, conn, frame, &mut reply).await,
                        };
                        match handled {
                            Ok(FrameEffect::Liveness) => {
                                let _ = state.gateway.touch_presence(conn).await;
                            }
                            Ok(FrameEffect::Activity) => {
                                active = true;
                                last_activity = Instant::now();
                                if idle {
                                    idle = false;
                                    let _ = state.gateway.set_conn_status(conn, PresenceStatus::Online).await;
                                }
                            }
                            Ok(FrameEffect::Idle) => {
                                idle = true;
                                let _ = state.gateway.set_conn_status(conn, PresenceStatus::Idle).await;
                            }
                            Ok(FrameEffect::Focus { on, channel, native }) => {
                                focused = on;
                                if on {
                                    active = true;
                                    last_activity = Instant::now();
                                }
                                if let Err(err) = state.gateway.set_focus(user.id, conn, on, focus_ttl).await {
                                    debug!(error = err.code(), "focus not stored");
                                }
                                let next = Notifier { front: on, channel, native };
                                if next != notifier {
                                    let told = notifier.says_anything() || next.says_anything();
                                    notifier = next;
                                    match state.gateway.set_notifier(user.id, conn, notifier, focus_ttl).await {
                                        Err(err) => debug!(error = err.code(), "notifier not stored"),
                                        Ok(()) if told => {
                                            let _ = state.gateway.publish_notifiers(user.id).await;
                                        }
                                        Ok(()) => {}
                                    }
                                }
                            }
                            Err(err) => {
                                warn!(error = err.code(), user_id = %user.id, "ws frame failed");
                                reply.frames.push(ServerFrame::error("internal", None, None));
                            }
                        }
                    }
                    Inbound::Other(Message::Ping(payload)) => {
                        last_client = Instant::now();
                        pong = Some(payload);
                    }
                    // Pong or binary.
                    Inbound::Other(_) => {
                        last_client = Instant::now();
                    }
                }
                // Return the only pool connection before the renewal below
                // acquires one, and release the row locks before writing.
                if session_guard.commit().await.is_err() { break; }
                if let Some(payload) = pong
                    && !matches!(tokio::time::timeout(std::time::Duration::from_secs(1), sink.send(Message::Pong(payload))).await, Ok(Ok(())))
                {
                    break;
                }
                if write_reply(&state, conn, &mut sink, reply, &mut rosters).await.is_err() { break; }
                if active && let Some(at) = renew(&state, &session, expires_at).await {
                    expires_at = at;
                    expired.as_mut().reset(until(at));
                }
                if person && active && chrono::Utc::now().date_naive() != recorded_on {
                    recorded_on = chrono::Utc::now().date_naive();
                    crate::auth::session::used(&state.db, session.user.id).await;
                }
            }
            _ = beat.tick(), if !events_turn || (rx.is_empty() && !resync) => {
                events_turn = true;
                let mut session_guard = match session.lock_live_within(&state.gateway_db, SESSION_LOCK_WAIT).await {
                    Ok(Some(guard)) => guard,
                    Ok(None) => { close = Some(ended(&state, &session).await); break; }
                    Err(_) => break,
                };
                if state.gateway.reconcile_access(conn, &mut session_guard).await.is_err() { break; }
                checked = Instant::now();
                // Nothing below needs the transaction: return the connection
                // before the Redis writes and the socket write.
                if session_guard.rollback().await.is_err() { break; }
                // A frame waiting for the budget shows the client is there.
                if last_client.elapsed() >= state.ws_dead && held.is_none() {
                    debug!(user_id = %user.id, "ws silent death");
                    break;
                }
                if person {
                    let listening = state.gateway.listening(conn).await;
                    if idle_timer(&mut last_activity, idle, listening, state.ws_idle) {
                        idle = true;
                        let _ = state.gateway.set_conn_status(conn, PresenceStatus::Idle).await;
                    }
                } else {
                    crate::bots::used(&state.db, &session.hash).await;
                }
                if focused {
                    let _ = state.gateway.set_focus(user.id, conn, true, focus_ttl).await;
                }
                if notifier.says_anything() {
                    let _ = state.gateway.set_notifier(user.id, conn, notifier, focus_ttl).await;
                }
                if send(&mut sink, ServerFrame::Heartbeat).await.is_err() {
                    break;
                }
            }
            // Last in order, so a held `resync` goes out only once no client
            // frame is ready.
            frame = next_event(&mut rx, resync) => {
                events_turn = false;
                let Some(frame) = frame else { break };
                if matches!(frame, ServerFrame::Resync) && !resync {
                    resync = true;
                    continue;
                }
                resync = false;
                let Ok(mut batch) = take_batch(frame, &mut rx, user.id, &mut blockers, &mut resync) else { break };
                // Redis lost its state (GEL-164) or notices were lost: read
                // whom the account is blocked by again, since a lost `bb`
                // frame is one of those notices (GEL-709), and announce the
                // socket on every server again before the client reads
                // `resync`. Without the blockers the socket ends, as at
                // connect.
                if batch.iter().any(|(frame, _)| matches!(frame, ServerFrame::Resync)) {
                    state.gateway.connections.release_all_presence(conn).await;
                    blockers = match crate::blocks::blockers_of(&state.gateway_db, user.id).await {
                        Ok(blockers) => blockers,
                        Err(err) => {
                            warn!(error = err.code(), user_id = %user.id, "blockers not read again");
                            break;
                        }
                    };
                    if person {
                        announce_everywhere(&state, conn, user.id).await;
                    }
                }
                if !person {
                    batch.retain(|(frame, _)| frame.open_to_bots());
                }
                if checked.elapsed() < CURSOR_TRUST && only_cursors(&batch) {
                    if send_cursors(&state, conn, &mut sink, batch).await.is_err() {
                        break;
                    }
                    continue;
                }
                // "Stopped typing" comes right before the message. Alone it
                // waits a moment, so that both leave under one check and the
                // message does not wait for the stop's (GEL-1079).
                if only_stops(&batch) && stops.len() < BATCH_FRAMES {
                    if stops.is_empty() {
                        stops_until = tokio::time::Instant::now() + state.ws_stop_wait;
                    }
                    stops.append(&mut batch);
                    continue;
                }
                // In their order: the held ones came first.
                stops.append(&mut batch);
                let batch = std::mem::take(&mut stops);
                match deliver(&state, &session, user.id, conn, &mut sink, batch, &mut rosters).await {
                    Ok(true) => checked = Instant::now(),
                    Ok(false) => {}
                    Err(ApiError::Unauthenticated) => {
                        close = Some(ended(&state, &session).await);
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
    }

    // Whoever just lost the connection is mostly back in a moment. Not so
    // after a close with a reason: the session ended, or the process does.
    // Nobody sees a bot come or go.
    let place = if person && close.is_none() {
        state.gateway.wait_to_leave(conn, user.id, session.key())
    } else {
        None
    };
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        sink.send(Message::Close(close)),
    )
    .await;
    if focused {
        let _ = state
            .gateway
            .set_focus(user.id, conn, false, focus_ttl)
            .await;
    }
    if notifier.says_anything() {
        let gone = Notifier::default();
        if state
            .gateway
            .set_notifier(user.id, conn, gone, focus_ttl)
            .await
            .is_ok()
        {
            let _ = state.gateway.publish_notifiers(user.id).await;
        }
    }
    if person {
        let wait = place.map(|place| (place, state.ws_offline_wait));
        state.gateway.leave(conn, wait).await;
    } else {
        state.gateway.detach(conn).await;
    }
    debug!(user_id = %user.id, "ws disconnected");
}

/// What the account's own sockets learn as they connect.
async fn greet(
    state: &AppState,
    user_id: Uuid,
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
) -> Result<(), ApiError> {
    // Who announces the account's messages, if anyone says so yet: later
    // changes come as `nf` to every socket of the account.
    if let Ok(view) = state.gateway.notifiers(user_id).await
        && !view.is_empty()
    {
        let frame = ServerFrame::Notifiers {
            front: view.front,
            native: view.native,
        };
        send(sink, frame).await?;
    }
    // How many requests to join wait where the account answers them
    // (GEL-146). Read once the socket is attached: a later change waits in
    // the queue as `jq`.
    match crate::directory::requests::open_counts(&state.gateway_db, user_id).await {
        Ok(counts) => {
            for (s, n) in counts {
                send(sink, ServerFrame::JoinRequests { s, n, w: None }).await?;
            }
        }
        Err(err) => warn!(error = err.code(), "join request counts not sent"),
    }
    Ok(())
}

/// Announces the socket on every server its account is a member of
/// (GEL-164), blocked ones included: nobody can open those, and after an
/// unblock the members are there already. Best effort, like the subscribe's
/// announce: a failure leaves the socket standing.
async fn announce_everywhere(state: &AppState, conn: ConnId, user_id: Uuid) {
    // Redis lost the manual mode (a restart): put the record's back before
    // anyone is shown a status (#590).
    crate::presence::restore(state, None, user_id).await;
    if let Err(err) = announce_on_servers(state, conn, user_id).await {
        warn!(error = err.code(), "presence announce on connect failed");
    }
}

/// The memberships are read `FOR SHARE` and held until Redis is written: a
/// removal deletes the row, clears the presence and then commits, so it
/// either waits for this announce or removed the row before the read (the
/// rule the subscribe keeps with the server row). The account row comes
/// first: a deletion holds it before it deletes the memberships.
async fn announce_on_servers(
    state: &AppState,
    conn: ConnId,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let mut tx = state.gateway_db.begin().await?;
    if !crate::servers::account_alive(&mut tx, user_id).await? {
        return Ok(());
    }
    let servers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT server_id FROM server_members WHERE user_id = $1 ORDER BY server_id FOR SHARE",
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    state.gateway.announce_servers(conn, &servers).await?;
    tx.commit().await?;
    Ok(())
}

/// The socket's own idle timer, each heartbeat: `true` when it goes idle
/// now. A seat the user can hear in counts as activity (#566), so the timer
/// starts when they leave or deafen. An explicit `st:i` still counts.
fn idle_timer(
    last_activity: &mut Instant,
    idle: bool,
    listening: bool,
    limit: std::time::Duration,
) -> bool {
    if listening {
        *last_activity = Instant::now();
        return false;
    }
    !idle && last_activity.elapsed() >= limit
}

fn until(at: chrono::DateTime<chrono::Utc>) -> tokio::time::Instant {
    tokio::time::Instant::now() + (at - chrono::Utc::now()).to_std().unwrap_or_default()
}

/// The session row's expiry now, `Ok(None)` once it is gone, `Err` when
/// unreadable.
async fn current_expiry(
    state: &AppState,
    session: &CurrentSession,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, ()> {
    let read = async {
        if session.bot.is_some() {
            return crate::bots::current_expiry(&state.db, &session.hash).await;
        }
        sqlx::query_scalar("SELECT expires_at FROM sessions WHERE token_hash = $1 AND user_id = $2")
            .bind(&session.hash)
            .bind(session.user.id)
            .fetch_optional(&state.db)
            .await
    };
    match tokio::time::timeout(std::time::Duration::from_secs(1), read).await {
        Ok(Ok(at)) => Ok(at),
        _ => Err(()),
    }
}

/// The close code that tells a client its session ended (GEL-83); the
/// close frame's reason says why (`EndReason::as_str`). Documented in
/// `docs/native/protocol-gateway.md` §1.5.
pub(crate) const SESSION_ENDED: u16 = 4401;

fn session_ended(reason: EndReason) -> CloseFrame {
    CloseFrame {
        code: SESSION_ENDED,
        reason: Utf8Bytes::from_static(reason.as_str()),
    }
}

/// The close code of an upgrade over the account's socket limit (GEL-541),
/// with the reason `too_many_connections`. Sent right after the upgrade,
/// before any frame.
/// Documented in `docs/native/protocol-gateway.md` §1.5.
pub(super) const TOO_MANY_CONNECTIONS: u16 = 4429;

/// Closes a socket over the account's limit: it holds no slot and never
/// attaches. The client's close reply is awaited briefly, so it sees a clean
/// close rather than a dropped connection.
pub(super) async fn refuse_over_limit(mut socket: WebSocket) {
    let close = CloseFrame {
        code: TOO_MANY_CONNECTIONS,
        reason: Utf8Bytes::from_static("too_many_connections"),
    };
    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), async {
        if socket.send(Message::Close(Some(close))).await.is_ok() {
            while let Some(Ok(_)) = socket.recv().await {}
        }
    })
    .await;
}

/// The close frame of a socket whose check found its session gone.
async fn ended(state: &AppState, session: &CurrentSession) -> CloseFrame {
    let reason = crate::auth::session::end_reason(state, &session.hash, session.user.id).await;
    debug!(user_id = %session.user.id, reason = reason.as_str(), "ws session ended");
    session_ended(reason)
}

/// While this socket holds a voice seat, keeps its session from ending
/// (`session::hold_for_seat`). Writes only within the last half of
/// `SEAT_HOLD`; `Some` with the row's new expiry when it moved. A failure
/// is retried on the next tick, well before the end.
async fn hold_for_seat(
    state: &AppState,
    session: &CurrentSession,
    conn: ConnId,
    expires_at: chrono::DateTime<chrono::Utc>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let half = chrono::Duration::from_std(crate::auth::session::SEAT_HOLD / 2).ok()?;
    if expires_at - chrono::Utc::now() > half || !state.gateway.holds_seat(conn).await {
        return None;
    }
    tokio::time::timeout(
        std::time::Duration::from_secs(1),
        crate::auth::session::hold_for_seat(&state.db, &session.hash),
    )
    .await
    .ok()?
    .ok()?
}

/// What a socket's check found.
enum Check {
    Passed,
    /// The session is gone (revoked, expired, account disabled).
    Ended,
    /// The check could not run or the access update failed: the socket
    /// ends and the client reconnects.
    Failed,
}

/// User activity on the socket counts as a use of the session, heartbeats
/// do not: a forgotten tab still ends after the idle timeout. Runs after the
/// frame's transaction committed, because the `UPDATE` would wait for the
/// `FOR SHARE` lock other sockets of this session hold. Throttled like HTTP
/// renewals, so most frames never reach the database. A failure only skips
/// the renewal; `None` keeps the current expiry.
async fn renew(
    state: &AppState,
    session: &CurrentSession,
    expires_at: chrono::DateTime<chrono::Utc>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    // A bot's token has no end to move.
    if session.bot.is_some() {
        return None;
    }
    if !crate::auth::session::needs_renewal(
        session.created_at,
        expires_at,
        state.session_idle,
        state.session_ttl,
    ) {
        return None;
    }
    tokio::time::timeout(
        std::time::Duration::from_secs(1),
        crate::auth::session::touch(state, &session.hash, session.created_at, expires_at, None),
    )
    .await
    .ok()?
    .ok()?
}

/// Recheck the session and every subscription, then renew voice leases.
/// `false` ends the socket. A socket with a seat checks on every tick, since
/// a renewal follows only a passed check; one without a seat only when
/// `forced` (a [`super::hub::Recheck`] notice) or after `SECURITY_BACKSTOP`
/// without this check, which every frame in but heartbeats, whiteboard
/// cursors and unsubscribes runs too. The transaction is read-only and ends
/// before the renewal, which does Redis I/O and waits on the process-wide
/// `voice_ops` mutex.
async fn security_tick(
    state: &AppState,
    session: &CurrentSession,
    conn: ConnId,
    checked: &mut Instant,
    forced: bool,
) -> Check {
    if !forced && checked.elapsed() < SECURITY_BACKSTOP && !state.gateway.holds_seat(conn).await {
        return Check::Passed;
    }
    let mut session_guard = match session
        .lock_live_within(&state.gateway_db, SESSION_LOCK_WAIT)
        .await
    {
        Ok(Some(guard)) => guard,
        Ok(None) => return Check::Ended,
        Err(_) => return Check::Failed,
    };
    if state
        .gateway
        .reconcile_access(conn, &mut session_guard)
        .await
        .is_err()
    {
        return Check::Failed;
    }
    if session_guard.rollback().await.is_err() {
        return Check::Failed;
    }
    *checked = Instant::now();
    match tokio::time::timeout(
        std::time::Duration::from_secs(1),
        state.gateway.refresh_voice(conn),
    )
    .await
    {
        Ok(Ok(())) => Check::Passed,
        _ => Check::Failed,
    }
}

/// The socket's session and whom its account is blocked by.
type Viewer<'a> = (&'a CurrentSession, &'a HashSet<Uuid>);

async fn handle_text(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    viewer: Viewer<'_>,
    conn: ConnId,
    frame: Option<ClientFrame>,
    reply: &mut Reply,
) -> Result<FrameEffect, ApiError> {
    let user = &viewer.0.user;
    let frame = match frame {
        Some(frame) => frame,
        None => {
            reply
                .frames
                .push(ServerFrame::error("bad_request", None, None));
            return Ok(FrameEffect::Liveness);
        }
    };
    if viewer.0.bot.is_some() && !frame.open_to_bots() {
        reply
            .frames
            .push(ServerFrame::error("forbidden", None, None));
        return Ok(FrameEffect::Liveness);
    }

    match frame {
        ClientFrame::Heartbeat => {
            // `run` handles it before the session check. Echoing would
            // ping-pong with the browser client, which replies to every
            // server `h`.
            Ok(FrameEffect::Liveness)
        }
        // `run` answers it, with those that arrived behind it.
        ClientFrame::Subscribe { .. } => Ok(FrameEffect::Activity),
        ClientFrame::Unsubscribe { s, c } => {
            state.gateway.unsubscribe(conn, Topic::of(s, c)).await;
            Ok(FrameEffect::Activity)
        }
        ClientFrame::Sig { .. } => {
            super::signal::handle(state, db, user, conn, frame, &mut reply.frames).await?;
            // Clients also signal on their own: one joins the AFK channel
            // after the move (GEL-198), still idle.
            Ok(FrameEffect::Liveness)
        }
        ClientFrame::Focus { on, c, n } => Ok(FrameEffect::Focus {
            on,
            channel: c,
            native: n,
        }),
        ClientFrame::Presence { st, a } => {
            if a == Some(true)
                && let Err(err) = state.gateway.note_voice_activity(user.id).await
            {
                debug!(error = err.code(), "voice activity not noted");
            }
            Ok(if st == Some(PresenceStatus::Idle) {
                FrameEffect::Idle
            } else {
                FrameEffect::Activity
            })
        }
        ClientFrame::Typing { s, c, on } => {
            typing(state, db, user, conn, (s, c), on, &mut reply.frames).await?;
            Ok(FrameEffect::Activity)
        }
        ClientFrame::Whiteboard { s, on: true } => {
            let opened = state.gateway.open_whiteboard(conn, db, s, user.id).await;
            reply.frames.push(match opened {
                Ok(n) => ServerFrame::Whiteboard(WhiteboardFrame {
                    s,
                    n,
                    change: WhiteboardChange::On(true),
                }),
                Err(err @ (ApiError::NotFound | ApiError::ServerBlocked)) => {
                    ServerFrame::whiteboard_refused(err.code(), s)
                }
                Err(err) => return Err(err),
            });
            Ok(FrameEffect::Activity)
        }
        ClientFrame::Whiteboard { s, on: false } => {
            state.gateway.close_whiteboard(conn, s).await;
            Ok(FrameEffect::Activity)
        }
        // `run` relays it before the session check.
        ClientFrame::WhiteboardCursor { .. } => Ok(FrameEffect::Liveness),
        ClientFrame::VoiceStatus { s, c, text } => {
            super::signal::set_status(state, db, user, (s, c), text, &mut reply.frames).await?;
            Ok(FrameEffect::Activity)
        }
    }
}

/// The answers to subscribes of one server, one each and in their order. A
/// database error refuses them all, and fails the frame's commit, which ends
/// the socket.
async fn subscribe(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    viewer: Viewer<'_>,
    conn: ConnId,
    server_id: Uuid,
    wanted: &[Wanted],
) -> Vec<Answer> {
    match subscribe_checked(state, db, viewer, conn, server_id, wanted).await {
        Ok(answers) => answers,
        Err(err) => {
            let mut answers = Vec::with_capacity(wanted.len());
            for want in wanted {
                let failed = failed(state, viewer.0.user.id, conn, server_id, want.channel, &err);
                answers.push(Err(failed.await));
            }
            answers
        }
    }
}

/// Drops the topic again. The scope in the answer tells the client which
/// subscribe to retry.
async fn failed(
    state: &AppState,
    user_id: Uuid,
    conn: ConnId,
    server_id: Uuid,
    channel: Option<Uuid>,
    err: &ApiError,
) -> Box<ServerFrame> {
    warn!(error = err.code(), %user_id, "ws subscribe failed");
    let topic = Topic::of(server_id, channel);
    state.gateway.unsubscribe(conn, topic).await;
    Box::new(ServerFrame::error("internal", Some(server_id), channel))
}

/// Check and register the subscribes and read everything they send, under one
/// server row lock: whoever is let in here was so at one moment, and a
/// removal comes before or after all of them. Nothing is written here:
/// [`write_reply`] does that once the frame's transaction has ended.
async fn subscribe_checked(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    (session, blockers): Viewer<'_>,
    conn: ConnId,
    server_id: Uuid,
    wanted: &[Wanted],
) -> Result<Vec<Answer>, ApiError> {
    let user = &session.user;
    let refused = |code, channel| {
        let refusal = ServerFrame::error(code, Some(server_id), channel);
        Answer::Err(Box::new(refusal))
    };
    // A DM comes alone, and the authorization below verifies participants.
    let in_server = wanted.iter().all(|want| want.channel != Some(server_id));
    if in_server {
        match membership::lock_server_conn(db, server_id, false).await {
            Ok(()) => {}
            Err(ApiError::NotFound) => {
                return Ok(wanted
                    .iter()
                    .map(|want| refused("not_found", want.channel))
                    .collect());
            }
            Err(err) => return Err(err),
        }
    }
    let channels: Vec<Option<Uuid>> = wanted.iter().map(|want| want.channel).collect();
    let access = authorize_all(&mut *db, user.id, server_id, &channels).await?;
    let admitted: Vec<&Wanted> = (wanted.iter().zip(&access))
        .filter(|(_, access)| access.is_ok())
        .map(|(want, _)| want)
        .collect();
    let mut subscribed = Vec::new();
    if !admitted.is_empty() {
        if in_server {
            state
                .gateway
                .bind_server(conn, &mut *db, server_id, user.id)
                .await?;
        } else if let Some(joined_at) = group_joined_at(&mut *db, server_id, user.id).await? {
            state.gateway.mark_group(conn, server_id, joined_at).await;
        } else {
            state.gateway.mark_dm(conn, server_id).await;
        }
        subscribed = catch_up(state, db, (session, blockers), conn, server_id, &admitted).await?;
        if session.bot.is_none() {
            // They follow the first `ok`, and hold for every topic after it.
            if let Some(first) = subscribed.iter_mut().find_map(|sub| sub.as_mut().ok()) {
                first.snapshots = Some(
                    snapshots(state, db, (session, blockers), conn, server_id, in_server).await?,
                );
            }
        }
    }
    let mut subscribed = subscribed.into_iter();
    Ok(wanted
        .iter()
        .zip(access)
        .map(|(want, access)| match access {
            Ok(()) => subscribed.next().expect("one per admitted topic"),
            Err(why) => refused(why.code(), want.channel),
        })
        .collect())
}

/// Registers topics of one server that passed their check and reads what each
/// missed. Live events wait in the socket's catch-up queue from here on. A
/// topic whose log cannot be read fails alone.
async fn catch_up(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    viewer: Viewer<'_>,
    conn: ConnId,
    server_id: Uuid,
    wanted: &[&Wanted],
) -> Result<Vec<Answer>, ApiError> {
    for want in wanted {
        let topic = Topic::of(server_id, want.channel);
        state.gateway.watch_topic(conn, server_id, topic).await;
        state.gateway.begin_catch_up(conn, topic).await;
    }
    let logs = futures_util::future::join_all(wanted.iter().map(|want| {
        let topic = Topic::of(server_id, want.channel);
        state.gateway.events.catch_up_epoch(topic, want.n, want.ep)
    }))
    .await;
    let mut subscribed = Vec::with_capacity(wanted.len());
    let mut missed = Vec::new();
    for (index, (want, log)) in wanted.iter().zip(logs).enumerate() {
        let (current, epoch, plan) = match log {
            Ok(log) => log,
            Err(err) => {
                let user_id = viewer.0.user.id;
                let failed = failed(state, user_id, conn, server_id, want.channel, &err);
                subscribed.push(Err(failed.await));
                continue;
            }
        };
        let mut texts = Vec::new();
        let replays = matches!(plan, CatchUp::Replay(_));
        match plan {
            CatchUp::None => {}
            CatchUp::Replay(events) => {
                missed.extend(events.into_iter().map(|event| (index, event)));
            }
            CatchUp::Gap => {
                let gap = ServerFrame::gap(server_id, want.channel).with_epoch(epoch);
                texts.push(to_json(&gap)?);
            }
        }
        subscribed.push(Ok(Subscribed {
            topic: Topic::of(server_id, want.channel),
            current,
            epoch,
            texts,
            replays,
            snapshots: None,
        }));
    }
    if !missed.is_empty() {
        for (index, json) in replay(state, db, viewer, conn, server_id, missed).await? {
            if let Ok(sub) = &mut subscribed[index] {
                sub.texts.push(json);
            }
        }
    }
    for (want, sub) in wanted.iter().zip(&mut subscribed) {
        let Ok(sub) = sub else { continue };
        let ok = ServerFrame::subscribed(server_id, want.channel, sub.current);
        sub.texts.push(to_json(&ok.with_epoch(sub.epoch))?);
    }
    Ok(subscribed)
}

/// Missed events of topics of one server as this account reads them, each
/// with the index it came with, without those not for it.
async fn replay(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    (session, blockers): Viewer<'_>,
    conn: ConnId,
    server_id: Uuid,
    events: Vec<(usize, Event)>,
) -> Result<Vec<(usize, String)>, ApiError> {
    let user = &session.user;
    let from = state.gateway.history_from(conn, server_id).await;
    let mut frames: Vec<(usize, ServerFrame)> = events
        .into_iter()
        .filter_map(|(index, event)| {
            let frame = ServerFrame::event(event).for_user(user.id, blockers)?;
            Some((index, frame))
        })
        .collect();
    let owners: Vec<Uuid> = (frames.iter())
        .filter_map(|(_, frame)| frame.card_owner())
        .collect();
    let whole = whole_cards(&mut *db, user.id, &owners).await?;
    for (_, frame) in &mut frames {
        if frame.card_owner().is_some_and(|id| !whole.contains(&id)) {
            frame.reduce_card();
        }
    }
    // A replayed poll carries the choice of whoever voted last; what
    // this account chose meanwhile on another device is read anew.
    let polls: Vec<Uuid> = (frames.iter())
        .filter_map(|(_, frame)| frame.poll())
        .collect();
    if !polls.is_empty() {
        let votes = crate::messages::polls::own_votes(&mut *db, &polls, user.id).await?;
        for (_, frame) in &mut frames {
            if let Some(id) = frame.poll() {
                frame.set_votes(votes.get(&id).map_or(&[], Vec::as_slice));
            }
        }
    }
    let forwards: Vec<Uuid> = (frames.iter())
        .filter_map(|(_, frame)| frame.forward())
        .collect();
    if !forwards.is_empty() {
        let origins = crate::messages::forwards::origins(&mut *db, &forwards, user.id).await?;
        for (_, frame) in &mut frames {
            if let Some(origin) = frame.forward().and_then(|id| origins.get(&id)) {
                frame.set_origin(origin);
            }
        }
    }
    let mut texts = Vec::with_capacity(frames.len());
    for (index, frame) in frames {
        if session.bot.is_some() && !frame.open_to_bots() {
            continue;
        }
        let json = to_json(&frame)?;
        if let Some((_, json)) = read_from(frame, json, from)? {
            texts.push((index, json));
        }
    }
    Ok(texts)
}

/// Who is on the server and in its voice channels, as this account sees them.
async fn snapshots(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    (session, blockers): Viewer<'_>,
    conn: ConnId,
    server_id: Uuid,
    in_server: bool,
) -> Result<Snapshots, ApiError> {
    let user = &session.user;
    // Read for every subscribe: the topic may be a channel the user sees only
    // now, whose seats the last roster left out. [`write_reply`] drops it
    // when the socket already has that list.
    let roster = match state.gateway.voice_roster(server_id).await {
        Ok(roster) => Some(if in_server {
            roster_seen_by(&mut *db, user.id, roster).await?
        } else {
            roster
        }),
        Err(err) => {
            warn!(error = err.code(), "voice snapshot on subscribe failed");
            None
        }
    };
    // The announce and the snapshot come once per server and socket: the
    // presence frames since keep both current.
    let connections = &state.gateway.connections;
    let first = connections.claim_presence(conn, server_id).await;
    let presence = if first {
        let (announced, snap) = first_presence(state, db, user.id, conn, server_id).await;
        if !announced || snap.is_none() {
            connections.release_presence(conn, server_id).await;
        }
        snap.and_then(|snap| {
            ServerFrame::presence_snap(server_id, snap).for_user(user.id, blockers)
        })
    } else {
        None
    };
    Ok(Snapshots {
        server_id,
        presence,
        roster,
        first,
    })
}

/// Announce the socket on `server_id` and read who is there: whether the
/// announce worked, and the snapshot unless it failed. After a failure the
/// chat subscription stands all the same, and the next subscribe of that
/// server tries again.
///
/// Presence is ephemeral: its snapshot goes out after the sequenced `ok`, so
/// it never looks like catch-up and never bumps `n`. The announce stays under
/// the server row lock: once a kick has cleared this user's presence on the
/// server, it must not put it back.
async fn first_presence(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    conn: ConnId,
    server_id: Uuid,
) -> (bool, Option<Vec<PresenceEntry>>) {
    // After a Redis restart the sockets only subscribe again (`resync`):
    // the manual mode has to be back before this one announces (#590).
    crate::presence::restore(state, Some(db), user_id).await;
    // A DM's presence set is keyed by the DM and only filled here.
    let announced = state.gateway.announce_servers(conn, &[server_id]).await;
    if let Err(err) = &announced {
        warn!(error = err.code(), "presence announce on subscribe failed");
    }
    let snap = state.gateway.presence_snapshot(server_id).await;
    if let Err(err) = &snap {
        warn!(error = err.code(), "presence snapshot on subscribe failed");
    }
    (announced.is_ok(), snap.ok())
}

/// Write a client frame's [`Reply`] once its transaction has ended. `Err`
/// ends the socket.
async fn write_reply(
    state: &AppState,
    conn: ConnId,
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    reply: Reply,
    rosters: &mut Rosters,
) -> Result<(), ApiError> {
    for frame in reply.frames {
        send(sink, frame).await?;
    }
    for answer in reply.subscribes {
        match answer {
            Ok(subscribed) => write_subscribed(state, conn, sink, subscribed, rosters).await?,
            Err(refusal) => send(sink, *refusal).await?,
        }
    }
    Ok(())
}

async fn write_subscribed(
    state: &AppState,
    conn: ConnId,
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    sub: Subscribed,
    rosters: &mut Rosters,
) -> Result<(), ApiError> {
    let written = async {
        // The whole replay shares one deadline rather than one per frame.
        send_texts_within(sink, sub.texts, state.ws_replay_deadline).await?;
        // Live Pub/Sub frames that arrived since the log was read sit in the
        // per-socket queue. Flush them now (drop dups by `n`). A removal
        // since the check has dropped the topic and its queue already.
        state
            .gateway
            .connections
            .finish_catch_up_epoch(conn, sub.topic, sub.current, Some(sub.epoch))
            .await;
        let Some(snapshots) = sub.snapshots else {
            return Ok(());
        };
        if let Some(frame) = snapshots.presence {
            send(sink, frame).await?;
        }
        let server_id = snapshots.server_id;
        if let Some(roster) = snapshots.roster
            && (snapshots.first || rosters.get(&server_id) != Some(&roster))
        {
            send(sink, ServerFrame::voice_snap(server_id, roster.clone())).await?;
            rosters.insert(server_id, roster);
        }
        Ok::<_, ApiError>(())
    }
    .await;
    if let Err(err) = written {
        state.gateway.unsubscribe(conn, sub.topic).await;
        debug!(error = err.code(), "ws subscribe write failed");
        return Err(err);
    }
    Ok(())
}

/// Those of `rooms` that `user_id` cannot see, open ones included without
/// `view_channels` (GEL-103). Their seats and calls leave the voice roster,
/// so nobody learns who sits or is live there.
async fn hidden_rooms(
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    rooms: HashSet<Uuid>,
) -> Result<HashSet<Uuid>, ApiError> {
    if rooms.is_empty() {
        return Ok(HashSet::new());
    }
    let rooms: Vec<Uuid> = rooms.into_iter().collect();
    Ok(membership::channel_access(db, user_id, &rooms)
        .await?
        .into_iter()
        .filter(|room| !room.sees)
        .map(|room| room.id)
        .collect())
}

fn snapshot_rooms(frame: &ServerFrame) -> Vec<Uuid> {
    match frame {
        ServerFrame::Sig {
            t: SigKind::R,
            snap: Some(seats),
            calls,
            ..
        } => rooms_of(seats, calls.as_deref().unwrap_or_default()).collect(),
        _ => Vec::new(),
    }
}

fn rooms_of(seats: &[VoiceEntry], calls: &[CallEntry]) -> impl Iterator<Item = Uuid> {
    let seats = seats.iter().map(|seat| seat.c);
    seats.chain(calls.iter().map(|call| call.c))
}

/// `roster` without the rooms `user_id` cannot see ([`hidden_rooms`]).
pub(crate) async fn roster_seen_by(
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    roster: Roster,
) -> Result<Roster, ApiError> {
    let rooms = rooms_of(&roster.seats, &roster.calls).collect();
    let hidden = hidden_rooms(db, user_id, rooms).await?;
    Ok(visible(roster, &hidden))
}

fn visible(mut roster: Roster, hidden: &HashSet<Uuid>) -> Roster {
    roster.seats.retain(|seat| !hidden.contains(&seat.c));
    roster.calls.retain(|call| !hidden.contains(&call.c));
    roster
}

async fn typing(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    user: &User,
    conn: ConnId,
    scope: (Uuid, Uuid),
    on: bool,
    out: &mut Vec<ServerFrame>,
) -> Result<(), ApiError> {
    let (server_id, channel_id) = scope;
    if channel_id != server_id {
        match membership::lock_server_conn(db, server_id, false).await {
            Ok(()) => {}
            Err(ApiError::NotFound) => {
                out.push(ServerFrame::error(
                    "not_found",
                    Some(server_id),
                    Some(channel_id),
                ));
                return Ok(());
            }
            Err(err) => return Err(err),
        }
    }
    match authorize(&mut *db, user.id, server_id, Some(channel_id)).await {
        Ok(_) => {}
        Err(err @ (ApiError::NotFound | ApiError::ServerBlocked)) => {
            out.push(ServerFrame::error(
                err.code(),
                Some(server_id),
                Some(channel_id),
            ));
            return Ok(());
        }
        Err(other) => return Err(other),
    }
    // Invisible (#590): nobody sees this account type. A stop still goes
    // out, for a start sent before the switch.
    if on
        && state
            .gateway
            .presence_mode(user.id)
            .await
            .unwrap_or_default()
            == PresenceMode::Invisible
    {
        return Ok(());
    }
    // A DM closed by a block carries no typing either way (#565); stopping
    // still goes through so nothing is left on.
    if on
        && channel_id == server_id
        && crate::blocks::in_dm(&mut *db, channel_id, user.id).await? != crate::blocks::Block::None
    {
        return Ok(());
    }
    let typing = if on {
        typing_style::load(&mut *db, user.id).await?
    } else {
        None
    };
    state
        .gateway
        .set_typing(conn, server_id, channel_id, user.id, typing)
        .await
}

/// When `user_id` joined group `channel_id` (GEL-311), whose events they
/// read from then on; `None` for a DM.
async fn group_joined_at(
    db: &mut sqlx::PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT cm.joined_at FROM channel_members cm \
         JOIN channels c ON c.id = cm.channel_id AND c.kind = 'group' \
         WHERE cm.channel_id = $1 AND cm.user_id = $2",
    )
    .bind(channel_id)
    .bind(user_id)
    .fetch_optional(db)
    .await?)
}

/// Membership + (optional) channel belongs to that server and is visible to
/// the caller — or the caller is a member of a DM or a group. For those the
/// protocol `s` is the channel id. Same 404 semantics as the REST API:
/// unknown, foreign and hidden are indistinguishable.
async fn authorize(
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    server_id: Uuid,
    channel_id: Option<Uuid>,
) -> Result<(), ApiError> {
    let mut access = authorize_all(db, user_id, server_id, &[channel_id]).await?;
    Ok(access.pop().expect("one answer per scope")?)
}

/// Why a scope stays closed to the caller.
#[derive(Clone, Copy)]
enum Refused {
    NotFound,
    ServerBlocked,
}

impl Refused {
    fn code(self) -> &'static str {
        ApiError::from(self).code()
    }
}

impl From<Refused> for ApiError {
    fn from(why: Refused) -> Self {
        match why {
            Refused::NotFound => Self::NotFound,
            Refused::ServerBlocked => Self::ServerBlocked,
        }
    }
}

/// [`authorize`] for several scopes of one server, one answer each and in
/// their order. The caller's membership and the channels are read once.
async fn authorize_all(
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    server_id: Uuid,
    channel_ids: &[Option<Uuid>],
) -> Result<Vec<Result<(), Refused>>, ApiError> {
    let asked: Vec<Uuid> = channel_ids.iter().flatten().copied().collect();
    let channels = if asked.is_empty() {
        HashMap::new()
    } else {
        channel::by_ids(&mut *db, &asked).await?
    };
    let mut member = None;
    if channel_ids.iter().any(|id| *id != Some(server_id)) {
        member = Some(match membership::load(&mut *db, server_id, user_id).await {
            Ok(member) => Ok(member),
            Err(ApiError::NotFound) => Err(Refused::NotFound),
            Err(ApiError::ServerBlocked) => Err(Refused::ServerBlocked),
            Err(err) => return Err(err),
        });
    }
    let mut access = Vec::with_capacity(channel_ids.len());
    for channel_id in channel_ids {
        let channel = channel_id.map(|id| channels.get(&id));
        access.push(match (channel, &member) {
            (Some(Some(channel)), _) if channel.kind.is_conversation() => {
                if channel.id == server_id && participates(&mut *db, channel.id, user_id).await? {
                    Ok(())
                } else {
                    Err(Refused::NotFound)
                }
            }
            (Some(Some(channel)), Some(member)) if channel.server_id == Some(server_id) => {
                match member {
                    Ok(member) if member.sees(channel) => Ok(()),
                    Ok(_) => Err(Refused::NotFound),
                    Err(why) => Err(*why),
                }
            }
            (None, Some(member)) => member.as_ref().map(|_| ()).map_err(|why| *why),
            _ => Err(Refused::NotFound),
        });
    }
    Ok(access)
}

async fn participates(
    db: &mut sqlx::PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM channel_members WHERE channel_id = $1 AND user_id = $2)",
    )
    .bind(channel_id)
    .bind(user_id)
    .fetch_one(db)
    .await?)
}

/// Frames already queued behind `first` share its dequeue check: one session
/// lock, one authorization per scope, one write. Bounded so a batch takes no
/// longer to write than one large frame did before. The byte bound is checked
/// before taking the next frame, so a batch holds at most `BATCH_BYTES` plus
/// one frame of any size.
const BATCH_FRAMES: usize = 64;

/// How long a socket's check waits for its session row lock, after it has a
/// pool connection ([`CurrentSession::lock_live_within`]).
const SESSION_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
const BATCH_BYTES: usize = 16 * 1024;

pub(super) type Scope = (Uuid, Option<Uuid>);

/// The voice roster this socket last received per server, as filtered for
/// its user. A roster pass that changes only a hidden room filters to the
/// same list and is dropped, so the frame itself does not tell that
/// something happened there.
type Rosters = HashMap<Uuid, Roster>;

/// The next queued frame, or at once the `resync` the socket holds.
async fn next_event(rx: &mut mpsc::Receiver<ServerFrame>, resync: bool) -> Option<ServerFrame> {
    if resync {
        return Some(ServerFrame::Resync);
    }
    rx.recv().await
}

/// Frames queued for the socket of `user`, whom `blockers` block, each as
/// they may read it, without those not for them ([`ServerFrame::for_user`]):
/// possibly none. A block change updates `blockers` where it stands in the
/// queue and adds the frames it brings. A `resync` is a batch of its own, so
/// that the frames after it pass the blockers the caller reads again: one
/// behind `first` ends the batch and is left to the caller in `resync`.
fn take_batch(
    first: ServerFrame,
    rx: &mut mpsc::Receiver<ServerFrame>,
    user: Uuid,
    blockers: &mut HashSet<Uuid>,
    resync: &mut bool,
) -> Result<Vec<(ServerFrame, String)>, ApiError> {
    let mut batch = Vec::new();
    let mut bytes = 0;
    let mut next = Some(first);
    while let Some(frame) = next {
        let alone = matches!(frame, ServerFrame::Resync);
        let frames = match frame {
            ServerFrame::BlockedBy(change) => change.apply(blockers),
            frame => vec![frame],
        };
        for frame in frames {
            if let Some(frame) = frame.for_user(user, blockers) {
                let json = to_json(&frame)?;
                bytes += json.len();
                batch.push((frame, json));
            }
        }
        if alone || batch.len() >= BATCH_FRAMES || bytes >= BATCH_BYTES {
            break;
        }
        next = rx.try_recv().ok();
        if matches!(next, Some(ServerFrame::Resync)) {
            *resync = true;
            break;
        }
    }
    Ok(batch)
}

/// The voice room of a frame that says what one person in it does: joins,
/// leaves, has a track more or less, is muted or deaf. It is the same for
/// everyone who sees the room. `None` for a roster, which each reader gets
/// without the rooms hidden from them, and for any other kind.
fn voice_change(frame: &ServerFrame) -> Option<(Uuid, Uuid)> {
    use SigKind::{D, J, L, M, P, U};
    match frame {
        ServerFrame::Sig {
            t: J | L | P | U | M | D,
            s,
            c: Some(c),
            ..
        } => Some((*s, *c)),
        _ => None,
    }
}

/// The server and the channels of a run that a shared check covers
/// ([`super::checks`]): message events, typing, presence, voice and whiteboard
/// changes of one server. `None` for a run with any other frame, and for one
/// of which the reader gets a part of their own, which takes more reads.
/// Nothing but cursors is none either: the check of their own lets those of
/// the next second pass ([`CURSOR_TRUST`]), which a shared one does not.
fn plain_run(run: &[(ServerFrame, String)]) -> Option<(Uuid, Vec<Uuid>)> {
    if only_cursors(run) {
        return None;
    }
    let mut server = None;
    let mut channels = Vec::new();
    for (frame, _) in run {
        let (s, c) = match frame {
            ServerFrame::Event { s, c, .. }
                if frame.card_owner().is_none() && frame.forward().is_none() =>
            {
                (*s, *c)
            }
            ServerFrame::Typing { s, c, .. } => (*s, Some(*c)),
            ServerFrame::Presence { s, .. }
            | ServerFrame::Whiteboard(WhiteboardFrame { s, .. })
            | ServerFrame::WhiteboardCursor(WhiteboardCursor { s, .. }) => (*s, None),
            _ if let Some((s, c)) = voice_change(frame) => (s, Some(c)),
            _ => return None,
        };
        server = Some(s);
        if let Some(c) = c
            && !channels.contains(&c)
        {
            channels.push(c);
        }
    }
    Some((server?, channels))
}

/// Whether the socket may write `run` by a check it shares with the others
/// that wait for the same server. `false` also for what such a check does not
/// cover. It reads only what the run needs, so it is no check of the whole
/// socket and leaves [`SECURITY_BACKSTOP`] running.
async fn passes_shared_check(
    state: &AppState,
    session: &CurrentSession,
    conn: ConnId,
    run: &[(ServerFrame, String)],
) -> bool {
    if !state.ws_shared_checks || session.bot.is_some() {
        return false;
    }
    let Some((server_id, channels)) = plain_run(run) else {
        return false;
    };
    // Who sits in a call loses a seat they may no longer hold by the first
    // voice frame that reaches them, and only a check of their own does that.
    if run.iter().any(|(frame, _)| voice_change(frame).is_some())
        && state.gateway.holds_seat(conn).await
    {
        return false;
    }
    // A conversation has none.
    let Some(revision) = state.gateway.held_revision(conn, server_id).await else {
        return false;
    };
    let claim = Claim::new(session, revision, channels);
    let checks = &state.gateway.checks;
    checks.holds(&state.gateway_db, server_id, claim).await
}

/// The frames of a checked [`plain_run`] the socket still listens to, as the
/// start of its history leaves them.
async fn plain_texts(
    state: &AppState,
    conn: ConnId,
    run: Vec<(ServerFrame, String)>,
) -> Result<Vec<String>, ApiError> {
    let mut texts = Vec::with_capacity(run.len());
    for (frame, json) in run {
        if !state.gateway.wants_frame(conn, &frame).await {
            continue;
        }
        let from = match &frame {
            ServerFrame::Event { s, c: Some(_), .. } => state.gateway.history_from(conn, *s).await,
            _ => None,
        };
        texts.extend(read_from(frame, json, from)?.map(|(_, json)| json));
    }
    Ok(texts)
}

/// Write a batch as consecutive runs of frames for one server. A run of
/// events, typing, presence, voice and whiteboard changes passes by a check
/// shared with the other sockets that wait for that server
/// ([`super::checks`]). Any other
/// run, and one that did not pass, is checked in its own live-session
/// transaction: one `reconcile_access`, one authorization per scope, then end
/// it and write. No transaction holds more than one server row, and none is
/// open while the socket is written to: a client that stops reading must not
/// hold off a kick or ban (GEL-42). Every frame of a run was queued before its
/// check, so a removal that commits after the check only sees frames from
/// before it go out; later frames are checked again. Unscoped frames join the
/// current run; queue order is kept.
/// `true` once a run passed a check of its own, which covers the whole socket.
async fn deliver(
    state: &AppState,
    session: &CurrentSession,
    user_id: Uuid,
    conn: ConnId,
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    batch: Vec<(ServerFrame, String)>,
    rosters: &mut Rosters,
) -> Result<bool, ApiError> {
    let mut checked = false;
    let dms = state.gateway.socket_dms(conn).await;
    for run in server_runs(batch) {
        if passes_shared_check(state, session, conn, &run).await {
            send_texts(sink, plain_texts(state, conn, run).await?).await?;
            continue;
        }
        let mut db = session
            .lock_live_within(&state.gateway_db, SESSION_LOCK_WAIT)
            .await?
            .ok_or(ApiError::Unauthenticated)?;
        state.gateway.reconcile_access(conn, &mut db).await?;
        checked = true;
        let mut allowed = HashMap::new();
        let rooms = run.iter().flat_map(|(frame, _)| snapshot_rooms(frame));
        let hidden = hidden_rooms(&mut db, user_id, rooms.collect()).await?;
        let owners: Vec<Uuid> = run
            .iter()
            .filter_map(|(frame, _)| frame.card_owner())
            .collect();
        let whole = whole_cards(&mut db, user_id, &owners).await?;
        let mut out = Vec::with_capacity(run.len());
        for (frame, json) in run {
            if !state.gateway.wants_frame(conn, &frame).await {
                continue;
            }
            let ok = match dequeue_scope(&frame, &dms) {
                None => true,
                Some(scope) => match allowed.get(&scope) {
                    Some(&ok) => ok,
                    // An error aborts the transaction: the caller ends the
                    // socket and the client resyncs.
                    None => *allowed
                        .entry(scope)
                        .or_insert(scope_allowed(&mut db, user_id, scope).await?),
                },
            };
            if !ok {
                continue;
            }
            let from = match &frame {
                ServerFrame::Event { s, c: Some(_), .. } => {
                    state.gateway.history_from(conn, *s).await
                }
                _ => None,
            };
            let Some((mut frame, mut json)) = read_from(frame, json, from)? else {
                continue;
            };
            if frame.card_owner().is_some_and(|id| !whole.contains(&id)) {
                frame.reduce_card();
                json = to_json(&frame)?;
            }
            if let Some(id) = frame.forward()
                && let Some(origin) = crate::messages::forwards::origins(&mut *db, &[id], user_id)
                    .await?
                    .get(&id)
            {
                frame.set_origin(origin);
                json = to_json(&frame)?;
            }
            // A roster is server-wide: re-serialize it without hidden rooms,
            // and drop it when this socket already has that list.
            match frame {
                ServerFrame::Sig {
                    t: SigKind::R,
                    s,
                    snap: Some(seats),
                    calls,
                    ..
                } => {
                    let roster = Roster {
                        seats,
                        calls: calls.unwrap_or_default(),
                    };
                    let (roster, json) = if hidden.is_empty() {
                        (roster, json)
                    } else {
                        let roster = visible(roster, &hidden);
                        let json = to_json(&ServerFrame::voice_snap(s, roster.clone()))?;
                        (roster, json)
                    };
                    if rosters.get(&s) != Some(&roster) {
                        rosters.insert(s, roster);
                        out.push(json);
                    }
                }
                _ => out.push(json),
            }
        }
        // Read-only: end it before the write, which may wait on the client.
        db.rollback().await?;
        send_texts(sink, out).await?;
    }
    Ok(checked)
}

fn only_cursors(batch: &[(ServerFrame, String)]) -> bool {
    batch
        .iter()
        .all(|(frame, _)| matches!(frame, ServerFrame::WhiteboardCursor(_)))
}

fn only_stops(batch: &[(ServerFrame, String)]) -> bool {
    batch
        .iter()
        .all(|(frame, _)| matches!(frame, ServerFrame::Typing { on: false, .. }))
}

async fn send_cursors(
    state: &AppState,
    conn: ConnId,
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    batch: Vec<(ServerFrame, String)>,
) -> Result<(), ApiError> {
    let mut out = Vec::with_capacity(batch.len());
    for (frame, json) in batch {
        if state.gateway.wants_frame(conn, &frame).await {
            out.push(json);
        }
    }
    send_texts(sink, out).await
}

/// `frame`, serialized as `json`, as someone reads it whose history starts
/// at `from` ([`ServerFrame::read_from`]): `None` when nothing is left.
fn read_from(
    frame: ServerFrame,
    json: String,
    from: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Option<(ServerFrame, String)>, ApiError> {
    let Some(from) = from else {
        return Ok(Some((frame, json)));
    };
    Ok(match frame.read_from(from) {
        HistoryCut::Whole => Some((frame, json)),
        HistoryCut::Hidden => None,
        HistoryCut::Quoted(frame) => {
            let json = to_json(&frame)?;
            Some((*frame, json))
        }
    })
}

/// Split a batch where the server of a scoped frame changes.
fn server_runs(batch: Vec<(ServerFrame, String)>) -> Vec<Vec<(ServerFrame, String)>> {
    let mut runs: Vec<Vec<(ServerFrame, String)>> = Vec::new();
    let mut current = None;
    for item in batch {
        let server = frame_scope(&item.0).map(|(sid, _)| sid);
        let split = match (current, server) {
            (Some(run), Some(sid)) => run != sid,
            _ => runs.is_empty(),
        };
        if server.is_some() {
            current = server;
        }
        match runs.last_mut() {
            Some(run) if !split => run.push(item),
            _ => runs.push(vec![item]),
        }
    }
    runs
}

fn frame_scope(frame: &ServerFrame) -> Option<Scope> {
    match frame {
        ServerFrame::Dm { c } | ServerFrame::Group { c } => Some((*c, Some(*c))),
        ServerFrame::Event { s, c, .. }
        | ServerFrame::Gap { s, c, .. }
        | ServerFrame::Sig { s, c, .. } => Some((*s, *c)),
        ServerFrame::Presence { s, .. }
        | ServerFrame::Whiteboard(WhiteboardFrame { s, .. })
        | ServerFrame::WhiteboardCursor(WhiteboardCursor { s, .. }) => Some((*s, None)),
        ServerFrame::Typing { s, c, .. }
        | ServerFrame::Pin { s, c, .. }
        | ServerFrame::Post { s, c, .. }
        | ServerFrame::VoiceStatus { s, c, .. }
        | ServerFrame::LivePreview { s, c, .. } => Some((*s, Some(*c))),
        _ => None,
    }
}

/// [`frame_scope`] for the dequeue check. Presence on a DM and the roster of
/// its call (GEL-322) carry only the DM id, which is no server row: they are
/// checked as the DM it is. A DM or group discovery notice carries only the channel id and is only ever
/// queued for that conversation's own members; it passes unchecked, so the
/// notice that a deleted account's DM is gone (`account::deletion`) reaches
/// the peer, and the one that someone left a group reaches them.
fn dequeue_scope(frame: &ServerFrame, dms: &HashSet<Uuid>) -> Option<Scope> {
    if matches!(frame, ServerFrame::Dm { .. } | ServerFrame::Group { .. }) {
        return None;
    }
    match frame_scope(frame) {
        Some((sid, None))
            if matches!(
                frame,
                ServerFrame::Presence { .. } | ServerFrame::Sig { .. }
            ) && dms.contains(&sid) =>
        {
            Some((sid, Some(sid)))
        }
        scope => scope,
    }
}

/// Check at dequeue time too: already queued events cannot leak after removal.
/// The server row lock stays held in `db`'s transaction until the run's
/// check is done, so no removal commits in the middle of it.
pub(super) async fn scope_allowed(
    db: &mut sqlx::PgConnection,
    user_id: Uuid,
    (sid, cid): Scope,
) -> Result<bool, ApiError> {
    if cid != Some(sid) {
        match membership::lock_server_conn(db, sid, false).await {
            Ok(()) => {}
            Err(ApiError::NotFound) => return Ok(false),
            Err(err) => return Err(err),
        }
    }
    match authorize(db, user_id, sid, cid).await {
        Ok(_) => Ok(true),
        Err(ApiError::NotFound | ApiError::ServerBlocked) => Ok(false),
        Err(err) => Err(err),
    }
}

fn to_json(frame: &ServerFrame) -> Result<String, ApiError> {
    frame
        .to_json()
        .map_err(|err| ApiError::Internal(format!("serialize ws frame: {err}")))
}

async fn send_texts(
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    texts: Vec<String>,
) -> Result<(), ApiError> {
    send_texts_within(sink, texts, std::time::Duration::from_secs(1)).await
}

async fn send_texts_within(
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    texts: Vec<String>,
    deadline: std::time::Duration,
) -> Result<(), ApiError> {
    if texts.is_empty() {
        return Ok(());
    }
    tokio::time::timeout(deadline, async {
        for text in texts {
            sink.feed(Message::Text(Utf8Bytes::from(text))).await?;
        }
        sink.flush().await
    })
    .await
    .map_err(|_| ApiError::Internal("ws send timed out".into()))?
    .map_err(|err| ApiError::Internal(format!("ws send: {err}")))
}

pub(super) async fn send(
    sink: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    frame: ServerFrame,
) -> Result<(), ApiError> {
    let json = frame
        .to_json()
        .map_err(|err| ApiError::Internal(format!("serialize ws frame: {err}")))?;
    tokio::time::timeout(
        std::time::Duration::from_secs(1),
        sink.send(Message::Text(Utf8Bytes::from(json))),
    )
    .await
    .map_err(|_| ApiError::Internal("ws send timed out".into()))?
    .map_err(|err| ApiError::Internal(format!("ws send: {err}")))
}

#[cfg(test)]
mod tests {
    use super::super::protocol::SigEvent;
    use super::*;
    use crate::typing_style::TypingStyle;

    fn item(frame: ServerFrame) -> (ServerFrame, String) {
        let json = to_json(&frame).unwrap();
        (frame, json)
    }

    #[test]
    fn runs_split_only_where_the_server_changes() {
        let (a, b, c, u) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let batch = vec![
            item(ServerFrame::Heartbeat),
            item(ServerFrame::presence(a, u, PresenceStatus::Online)),
            item(ServerFrame::typing(a, c, u, Some(TypingStyle::Pulse))),
            item(ServerFrame::Heartbeat),
            item(ServerFrame::presence(b, u, PresenceStatus::Online)),
            item(ServerFrame::presence(a, u, PresenceStatus::Idle)),
        ];
        let expected: Vec<Vec<String>> = vec![
            batch[..4].iter().map(|(_, json)| json.clone()).collect(),
            vec![batch[4].1.clone()],
            vec![batch[5].1.clone()],
        ];
        let runs: Vec<Vec<String>> = server_runs(batch)
            .into_iter()
            .map(|run| run.into_iter().map(|(_, json)| json).collect())
            .collect();
        assert_eq!(runs, expected);
    }

    /// What one person in a call does may pass by a shared check. A roster
    /// may not, nor what nobody showed to be the same for every reader.
    #[test]
    fn a_shared_check_covers_what_one_person_does_in_a_call() {
        use SigKind::{D, J, L, M, P, Q, R, Sd, Seat, Sm, U, W};
        let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
        let covered = |t: SigKind| {
            let mut event = SigEvent::join_state(s, c, Uuid::new_v4(), false, false);
            event.t = t;
            plain_run(&[item(ServerFrame::sig(event))])
        };
        for t in [J, L, P, U, M, D] {
            assert_eq!(covered(t), Some((s, vec![c])), "{t:?}");
        }
        for t in [R, W, Sm, Sd, Seat, Q] {
            assert_eq!(covered(t), None, "{t:?}");
        }
        let roster = ServerFrame::voice_snap(s, Roster::default());
        assert_eq!(plain_run(&[item(roster)]), None);
    }

    /// After a `resync` the socket reads again whom it is blocked by: a block
    /// whose notice was lost must count for every frame queued behind it.
    #[test]
    fn frames_behind_a_resync_pass_the_blockers_read_after_it() {
        let (server, blocker, user) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let shown = || ServerFrame::presence(server, blocker, PresenceStatus::Online);
        let (tx, mut rx) = mpsc::channel(8);
        for frame in [ServerFrame::Resync, shown()] {
            tx.try_send(frame).unwrap();
        }
        let mut blockers = HashSet::new();
        let mut resync = false;
        let take = |first, rx: &mut _, blockers: &mut _, resync: &mut _| {
            let batch = take_batch(first, rx, user, blockers, resync).unwrap();
            batch.into_iter().map(|(_, json)| json).collect::<Vec<_>>()
        };
        let online = to_json(&shown()).unwrap();
        let hidden = ServerFrame::presence(server, blocker, PresenceStatus::Offline);

        let before = take(shown(), &mut rx, &mut blockers, &mut resync);
        assert_eq!(before, [online]);
        assert!(resync, "it is left to the caller");
        resync = false;
        let alone = take(ServerFrame::Resync, &mut rx, &mut blockers, &mut resync);
        assert_eq!(alone, [to_json(&ServerFrame::Resync).unwrap()]);
        blockers.insert(blocker);
        let behind = rx.try_recv().unwrap();
        let behind = take(behind, &mut rx, &mut blockers, &mut resync);
        assert_eq!(behind, [to_json(&hidden).unwrap()]);
    }

    /// The server's own idle timer leaves a socket in a call alone and
    /// starts counting when the call ends (#566).
    #[test]
    fn idle_timer_waits_while_listening_in_voice() {
        use std::time::Duration;
        let limit = Duration::from_secs(300);
        let long_ago = Instant::now() - Duration::from_secs(3600);

        let mut last = long_ago;
        assert!(idle_timer(&mut last, false, false, limit), "no call: idle");
        let mut last = long_ago;
        assert!(!idle_timer(&mut last, true, false, limit), "already idle");

        let mut last = long_ago;
        assert!(!idle_timer(&mut last, false, true, limit), "in a call");
        assert!(last > long_ago, "the call counts as activity");
        assert!(
            !idle_timer(&mut last, false, false, limit),
            "left: the five minutes start now"
        );
    }

    /// Socket activity renews a session that is due, through the frame's
    /// stale copy of the expiry, and leaves a fresh one alone.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn activity_renews_a_due_session_only(pool: sqlx::PgPool) {
        use std::time::Duration;
        let config = crate::Config::from_source(|key| match key {
            "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
            "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".into()),
            "REDIS_URL" => Some(std::env::var("REDIS_URL").unwrap()),
            "API_SESSION_TTL_HOURS" => Some("4".to_owned()),
            "API_SESSION_IDLE_HOURS" => Some("1".to_owned()),
            _ => None,
        })
        .unwrap();
        let state = AppState::with_pool(&config, pool.clone()).unwrap();
        let session =
            crate::auth::session::signed_in(&pool, "renew", Duration::from_secs(120)).await;
        let expires_at = session.expires_at;

        let renewed = renew(&state, &session, expires_at).await.expect("renewed");
        assert!(
            renewed - expires_at > chrono::Duration::minutes(55),
            "{renewed}"
        );
        let stored: chrono::DateTime<chrono::Utc> =
            sqlx::query_scalar("SELECT expires_at FROM sessions WHERE token_hash = $1")
                .bind(&session.hash)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored, renewed);
        assert_eq!(
            renew(&state, &session, renewed).await,
            None,
            "fresh: no write"
        );

        sqlx::query("DELETE FROM sessions")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            renew(&state, &session, expires_at).await,
            None,
            "gone: no revival"
        );
    }

    /// The tick waits on `voice_ops` while another voice operation holds it.
    /// On a one-connection pool, that wait must not keep the only connection.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn security_tick_returns_the_pool_connection_before_voice_renewal(pool: sqlx::PgPool) {
        use std::time::Duration;
        let config = crate::Config::from_source(|key| match key {
            "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
            "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".into()),
            "REDIS_URL" => Some(std::env::var("REDIS_URL").unwrap()),
            _ => None,
        })
        .unwrap();
        let small = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(2))
            .connect_with(pool.connect_options().as_ref().clone())
            .await
            .unwrap();
        let state = AppState::with_pool(&config, small.clone()).unwrap();
        let session =
            crate::auth::session::signed_in(&pool, "tick", Duration::from_secs(600)).await;
        let server: Uuid = sqlx::query_scalar(
            "INSERT INTO servers (name, owner_id) VALUES ('Tick', $1) RETURNING id",
        )
        .bind(session.user.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1, $2)")
            .bind(server)
            .bind(session.user.id)
            .execute(&pool)
            .await
            .unwrap();
        let voice: Uuid = sqlx::query_scalar(
            "INSERT INTO channels (server_id, name, kind) VALUES ($1, 'Voice', 'voice') RETURNING id",
        )
        .bind(server)
        .fetch_one(&pool)
        .await
        .unwrap();
        state
            .gateway
            .wait_ready(Duration::from_secs(2))
            .await
            .unwrap();
        let (tx, _rx) = mpsc::channel(super::super::hub::OUTBOUND_CAPACITY);
        let (conn, _revoked) = state
            .gateway
            .attach_session(session.user.id, session.key(), tx)
            .await;
        // A seat the owner may keep, so reconcile_access leaves it and the
        // renewal has to take voice_ops.
        state
            .gateway
            .join_voice(conn, session.user.id, server, voice)
            .await
            .unwrap();

        // The tick stops in reconcile_access, on the pool's only connection,
        // until this lock on `channels` goes.
        let mut held = pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE channels IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *held)
            .await
            .unwrap();
        let busy = state.gateway.connections.inner.voice_ops.lock().await;
        let tick = tokio::spawn({
            let (state, session) = (state.clone(), session.clone());
            async move {
                let mut checked = Instant::now();
                security_tick(&state, &session, conn, &mut checked, false).await
            }
        });
        // The tick reaches reconcile_access. No deadline: a loaded host
        // only takes longer to get there (GEL-488).
        loop {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            if waiting > 0 {
                break;
            }
            assert!(
                !tick.is_finished(),
                "the tick ended without reaching reconcile_access"
            );
            // A poll interval, not a deadline.
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        held.commit().await.unwrap();
        // Asked for while the tick holds the connection, so this gets it
        // when the tick gives it back. A tick that kept it while waiting on
        // voice_ops would leave it to the pool's acquire timeout.
        let free = small.acquire().await;
        assert!(
            free.is_ok(),
            "the tick kept the only pool connection while waiting on voice_ops"
        );
        assert!(!tick.is_finished(), "the tick waits on voice_ops");
        drop(free);
        drop(busy);
        assert!(
            matches!(tick.await.unwrap(), Check::Passed),
            "the tick renews once voice_ops is free"
        );
        assert!(state.gateway.in_voice(conn, server, voice).await);
        state.gateway.detach(conn).await;
    }

    /// #612: a socket's check waits for a busy pool (bounded by the pool's
    /// acquire timeout) instead of ending the socket after a second, but a
    /// session row held by a logout still ends it after `SESSION_LOCK_WAIT`.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn socket_check_waits_for_the_pool_but_not_for_a_held_session(pool: sqlx::PgPool) {
        use std::time::Duration;
        let small = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(pool.connect_options().as_ref().clone())
            .await
            .unwrap();
        let session =
            crate::auth::session::signed_in(&pool, "wait", Duration::from_secs(600)).await;

        // The only connection is busy for longer than the row lock may wait.
        let busy = small.acquire().await.unwrap();
        let release = tokio::spawn(async move {
            tokio::time::sleep(SESSION_LOCK_WAIT + Duration::from_millis(500)).await;
            drop(busy);
        });
        let started = std::time::Instant::now();
        let tx = session
            .lock_live_within(&small, SESSION_LOCK_WAIT)
            .await
            .expect("waits for the pool")
            .expect("session is live");
        assert!(started.elapsed() > SESSION_LOCK_WAIT);
        tx.rollback().await.unwrap();
        release.await.unwrap();

        // A logout holding the row ends the check after the lock wait.
        let mut logout = pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM sessions WHERE token_hash = $1 FOR UPDATE")
            .bind(&session.hash)
            .execute(&mut *logout)
            .await
            .unwrap();
        let started = std::time::Instant::now();
        assert!(
            session
                .lock_live_within(&small, SESSION_LOCK_WAIT)
                .await
                .is_err()
        );
        assert!(started.elapsed() < SESSION_LOCK_WAIT + Duration::from_secs(1));
        logout.rollback().await.unwrap();
    }
}
